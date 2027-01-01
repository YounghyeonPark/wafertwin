"""The public API on the engine, against the frozen reference (ADR 0005, stage 8c).

The Python implementations are gone (tag ``python-reference-final``); their
results live on in the Rust parity fixtures, ``crates/*/tests/fixtures/``.
These tests run the same cases through the public Python functions, so the
JSON round trip between pydantic and the engine is checked too.
"""

import hashlib
import importlib
import json
from collections import Counter
from pathlib import Path

import pytest
from pydantic import ValidationError

from wafertwin import amhs, analytics, capacity, equipment, ingest, layout, sensors, sim
from wafertwin.core import (
    AmhsEdge,
    AmhsGraph,
    Apc,
    BayBuffer,
    ConditionMonitoring,
    EquipmentType,
    EventLog,
    Layout,
    Maintenance,
    MajorFailure,
    ProcessDrift,
    QueueTimeLimit,
    RailBlocking,
    ReleaseControl,
    Scenario,
    SensorFault,
    SetupChange,
    ToolGroup,
    ToolModel,
    engine,
    registry,
)
from wafertwin.viewer import WebViewer

ROOT = Path(__file__).parents[1]
SPEC = ROOT / "examples" / "minifab" / "fabspec.json"


def fixture(crate: str) -> dict:
    return json.loads((ROOT / "crates" / crate / "tests" / "fixtures" / "python.json").read_text(encoding="utf-8"))


@pytest.fixture(scope="module")
def fab():
    return ingest.load(SPEC)


def test_capacity_plans_match_the_reference(fab):
    for case in fixture("wafertwin-capacity"):
        groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=case["target"])
        assert groups == [ToolGroup.model_validate(g) for g in case["groups"]], case["target"]


def test_amhs_matches_the_reference():
    fx = fixture("wafertwin-amhs")
    graph = AmhsGraph.model_validate(fx["graph"])
    assert amhs.build_loop(Layout.model_validate(fx["layout"])) == graph
    for src, dst, want in fx["travel"]:
        assert amhs.travel_time_min(graph, src, dst) == want


def test_vehicles_speed_up_and_slow_down_on_every_trip():
    graph = AmhsGraph.model_validate(fixture("wafertwin-amhs")["graph"])
    src, dst, want = next(t for t in fixture("wafertwin-amhs")["travel"] if t[0] != t[1])
    # 3 m/s, 1 m/s² up and 1.5 m/s² down: 3 s + 2 s of ramps over 4.5 + 3 m (2.5 s at full speed)
    ramps = graph.model_copy(update={"vehicle_accel_m_s2": 1.0, "vehicle_decel_m_s2": 1.5})
    assert amhs.travel_time_min(ramps, src, dst) == pytest.approx(want + 2.5 / 60, abs=1e-12)
    with pytest.raises(ValueError, match="needs vehicle_accel"):
        AmhsGraph.model_validate({**graph.model_dump(), "vehicle_decel_m_s2": 1.0})


def test_simulations_match_the_reference(fab):
    """The reference's event counts and kinds exactly; the bytes against the engine's golden hashes.

    Since libm (ADR 0005) some times differ from Python's in the last bit: see crates/wafertwin-sim/tests/parity.rs.
    """
    fx = fixture("wafertwin-sim")
    golden = json.loads((ROOT / "crates/wafertwin-sim/tests/fixtures/golden.json").read_text(encoding="utf-8"))
    groups = [ToolGroup.model_validate(g) for g in fx["groups"]]
    empty = Layout(id="empty", site_id="s", bays=[], placements=[])
    rails = AmhsGraph.model_validate(fx["amhs"])
    for case in fx["runs"]:
        line = Layout.model_validate(fx["layout"]) if case["layout"] == "minifab" else empty
        rule = case["dispatch_rule"]
        tgs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups] if rule else groups
        events = sim.run(
            fab.products, fab.routes, tgs, line, Scenario(**case["scenario"]), rails if case["amhs"] else None,
            fab.equipment,
        )  # fmt: skip
        assert (len(events), dict(Counter(e.kind for e in events))) == (case["events"], case["kinds"]), case["name"]
        text = "".join(e.model_dump_json(exclude_none=True) + "\n" for e in events)
        assert hashlib.sha256(text.encode()).hexdigest() == golden[case["name"]], case["name"]


@pytest.fixture(scope="module")
def run2(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    rails = amhs.build_loop(line)
    events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=48), rails, fab.equipment)
    return groups, line, rails, events


def test_layout_has_no_overlapping_rows(run2):
    _, line, _, _ = run2
    furnace = [p for p in line.placements if p.tool_group == "FURNACE"]
    assert len({p.x_m for p in furnace}) == 1 and len({p.y_m for p in furnace}) == 2 and not line.issues


def test_readings_and_csv_agree(fab, run2, tmp_path):
    groups, line, _, events = run2
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
    window = {"period_min": 1.0, "seed": 2, "ctx": ctx, "start_min": 600.0, "end_min": 900.0}
    found = []
    readings = list(sensors.iter_readings(events, tools, alarms=found, **window))
    n, alarms = sensors.write_csv(events, tools, tmp_path / "s.csv", **window)
    assert (len(readings), found) == (n, alarms)
    lines = (tmp_path / "s.csv").read_text(encoding="utf-8").splitlines()
    assert lines[0].split(",") == sensors.CSV_FIELDS and len(lines) == n + 1
    first = readings[0]
    assert lines[1].startswith(f"{first.t},{first.tool_id},{first.sensor_id},{first.value!r},")


def test_templates_and_sensors_for():
    assert set(sensors.TEMPLATES) >= {"etch", "furnace", "litho"}
    eq = EquipmentType(id="X", name="x", footprint_m=(1, 1), sensor_template="etch")
    assert sensors.sensors_for(eq) == sensors.TEMPLATES["etch"]


def test_errors_keep_their_types(fab, run2, tmp_path):
    groups, line, _, events = run2
    with pytest.raises(ValueError, match="target_utilization"):
        capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0)
    with pytest.raises(ValueError, match="period_min"):
        sensors.write_csv([], {}, tmp_path / "s.csv", period_min=0)
    with pytest.raises(KeyError):
        analytics.compute(events, {"nobody": "X"})
    with pytest.raises(KeyError):
        sim.run(fab.products, {}, groups, line, Scenario(id="t", horizon_h=1))
    with pytest.raises(KeyError, match="no dispatchers plugin named 'nobody'"):
        sim.run(fab.products, fab.routes, [groups[0].model_copy(update={"dispatch_rule": "nobody"})], line,
                Scenario(id="t", horizon_h=1))  # fmt: skip


class _First:
    """FIFO through the first protocol: unpacks (lot_id, arrival_t)."""

    def pick(self, queue, now):
        arrivals = [t for _, t in queue]
        return arrivals.index(min(arrivals))


class _Earliest:
    """EDD: earliest due date, the first of equals (the engine's ``edd``)."""

    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].due_t)


class _NextWork:
    """WINQ: least work per tool at the next group (the engine's ``winq``)."""

    needs_next_work = True

    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].next_work_min)


def test_python_dispatchers_run_in_the_engine(fab, run2):
    groups, line, rails, _ = run2

    def events(rule, cls=None):
        if cls:
            registry.register("dispatchers", rule, cls)
        tgs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups]
        return sim.run(fab.products, fab.routes, tgs, line, Scenario(id="t", horizon_h=72), rails, fab.equipment)

    # the same decisions as the built-in rules: the same events
    assert events("py-fifo", _First) == events("fifo")
    assert events("py-edd", _Earliest) == events("edd")
    assert events("py-winq", _NextWork) == events("winq")
    assert events("py-edd") != events("fifo")


class _MostLots:
    """Least setup, most lots (the engine's ``lsm``), from ``QueueEntry.setup``."""

    def pick(self, queue, now):
        i = min(range(len(queue)), key=lambda k: queue[k].setup_min)
        if queue[i].setup_min <= 0:
            return i
        count = Counter(q.setup for q in queue)
        first = {}
        for k, q in enumerate(queue):
            first.setdefault(q.setup, k)
        return min(first.values(), key=lambda k: (-count[queue[k].setup], queue[k].setup_min, k))


def test_python_dispatchers_see_setup_states(fab, run2):
    groups, line, rails, _ = run2
    routes = {}
    for rid, route in fab.routes.items():
        steps, n = [], 0
        for s in route.steps:
            if s.tool_group == "LITHO":
                s = s.model_copy(update={"setup": "ABC"[n % 3], "setup_min": 30.0})
                n += 1
            steps.append(s)
        routes[rid] = route.model_copy(update={"steps": steps})

    def events(rule):
        tgs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups]
        return sim.run(fab.products, routes, tgs, line, Scenario(id="t", horizon_h=72), rails, fab.equipment)

    registry.register("dispatchers", "py-lsm", _MostLots)
    assert events("py-lsm") == events("lsm")


def test_a_failing_python_dispatcher_stops_the_run(fab, run2):
    groups, line, rails, _ = run2
    seen = []

    class Broken:
        def pick(self, queue, now):
            seen.append(now)
            if len(queue) > 1:
                raise ZeroDivisionError("my bug")
            return 0

    class OutOfRange:
        def pick(self, queue, now):
            return len(queue)

    for name, cls, cause in (("broken", Broken, ZeroDivisionError), ("far", OutOfRange, IndexError)):
        registry.register("dispatchers", name, cls)
        tgs = [g.model_copy(update={"dispatch_rule": name}) for g in groups]
        with pytest.raises(RuntimeError, match=f'dispatcher {name!r}|dispatcher "{name}" failed') as e:
            sim.run(fab.products, fab.routes, tgs, line, Scenario(id="t", horizon_h=24 * 14), rails)
        assert isinstance(e.value.__cause__, cause)
    # the run stopped at the first error, not at the horizon
    assert max(seen) < 24 * 14 * 60


def test_every_built_in_dispatcher_runs(fab, run2):
    groups, line, rails, _ = run2
    shipped = {}
    for d in sim.BUILT_IN_DISPATCHERS:
        tgs = [g.model_copy(update={"dispatch_rule": d.name}) for g in groups]
        events = sim.run(fab.products, fab.routes, tgs, line, Scenario(id="t", horizon_h=48), rails, fab.equipment)
        shipped[d.name] = sum(e.kind == "lot_ship" for e in events)
    assert set(shipped) == {"fifo", "lifo", "spt", "edd", "cr", "ls", "lsm", "cqt", "winq"}
    assert min(shipped.values()) > 0, shipped
    with pytest.raises(NotImplementedError, match="engine"):
        registry.get("dispatchers", "edd").pick([("L1", 0.0)], 0.0)


def test_delivery_kpis_from_due_allowances(fab, run2):
    groups, line, rails, _ = run2
    tight = [p.model_copy(update={"due_flow_factor": 1.2}) for p in fab.products]
    allowance = sim.due_allowances(tight, fab.routes)
    raw = sum(s.process_time_min for s in fab.routes[tight[0].route_id].steps)
    assert allowance[tight[0].id] == pytest.approx(1.2 * raw)
    events = sim.run(tight, fab.routes, groups, line, Scenario(id="t", horizon_h=96), rails, fab.equipment)
    plain = analytics.compute(events)
    assert plain.delivery is None and "delivery" not in plain.model_dump_json()
    d = analytics.compute(events, due_allowance_min=allowance).delivery
    assert d.lots_due == d.lots_on_time + d.lots_late and d.lots_late > 0
    assert d.on_time_share == round(d.lots_on_time / d.lots_due, 3) and d.max_lateness_h > 0


def test_pm_and_sampling_shape_the_run(fab, run2):
    groups, line, rails, _ = run2
    with pytest.raises(ValueError, match="exactly one"):
        Maintenance(name="x", duration_h=1.0)
    with pytest.raises(ValueError, match="every_h"):
        Maintenance(name="x", every_h=1.0, duration_h=2.0)
    pm = Maintenance(name="daily", every_h=24.0, duration_h=2.0, first_h=6.0)
    eq = {k: (e.model_copy(update={"pm": [pm]}) if k == "LITHO" else e) for k, e in fab.equipment.items()}
    route = fab.routes[fab.products[0].route_id]
    steps = [
        s.model_copy(update={"sampling_probability": 0.5}) if s.id == route.steps[-1].id else s for s in route.steps
    ]
    routes = {**fab.routes, route.id: route.model_copy(update={"steps": steps})}
    events = sim.run(fab.products, routes, groups, line, Scenario(id="t", horizon_h=48), rails, eq)
    pms = [e for e in events if e.kind == "tool_state" and e.state == "PM"]
    assert pms and {e.tool_id.rsplit("-", 1)[0] for e in pms} == {"LITHO"} and min(e.t for e in pms) >= 360
    last = [e for e in events if e.kind == "track_in" and e.step_id == steps[-1].id]
    before = [e for e in events if e.kind == "track_in" and e.step_id == steps[-2].id]
    assert 0.3 < len(last) / len(before) < 0.7
    kpis = analytics.compute(events)
    assert next(g for g in kpis.groups if g.tool_group == "LITHO").availability < 1.0
    assert (
        sim.due_allowances(fab.products, routes)[fab.products[0].id]
        < sim.due_allowances(fab.products, fab.routes)[fab.products[0].id]
    )


def test_hot_lots_go_first_and_report_per_product(fab, run2):
    groups, line, rails, _ = run2
    base = fab.products[0]
    hot = base.model_copy(
        update={"id": "HOT", "priority": 5, "wafer_starts_per_month": base.wafer_starts_per_month / 10}
    )
    products = [base, hot]
    events = sim.run(products, fab.routes, groups, line, Scenario(id="t", horizon_h=48), rails, fab.equipment)
    kpis = analytics.compute(events, due_allowance_min=sim.due_allowances(products, fab.routes))
    by = {p.product: p for p in kpis.delivery.products}
    assert set(by) == {base.id, "HOT"}
    assert by["HOT"].mean_cycle_time_h < by[base.id].mean_cycle_time_h
    assert sum(p.lots_due for p in by.values()) == kpis.delivery.lots_due
    assert '"products"' in kpis.model_dump_json()


def test_setups_cost_tool_time_and_ls_avoids_them(fab, run2):
    groups, line, rails, _ = run2
    step_type = type(fab.routes[fab.products[0].route_id].steps[0])
    with pytest.raises(ValueError, match="setup state"):
        step_type.model_validate({"id": "s", "name": "s", "tool_group": "L", "process_time_min": 1.0, "setup_min": 5.0})
    # LITHO steps alternate between two reticles, 30 min per change, 10 min from X to Y
    route = fab.routes[fab.products[0].route_id]
    litho = [s for s in route.steps if s.tool_group == "LITHO"]
    states = {s.id: "XY"[i % 2] for i, s in enumerate(litho)}
    steps = [
        s.model_copy(update={"setup": states[s.id], "setup_min": 30.0}) if s.id in states else s for s in route.steps
    ]
    routes = {**fab.routes, route.id: route.model_copy(update={"steps": steps})}
    change = SetupChange.model_validate({"from": "X", "to": "Y", "setup_min": 10.0})
    assert change.from_ == "X" and '"from":"X"' in engine.js(change)
    eq = {
        k: (e.model_copy(update={"setup_changes": [change]}) if k == "LITHO" else e) for k, e in fab.equipment.items()
    }

    def setups(rule: str, eq: dict = eq) -> tuple[int, float | None]:
        tgs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups]
        events = sim.run(fab.products, routes, tgs, line, Scenario(id="t", horizon_h=48), rails, eq)
        n = sum(1 for e in events if e.kind == "tool_state" and e.state == "SETUP")
        share = next(g for g in analytics.compute(events).groups if g.tool_group == "LITHO").setup_share
        return n, share

    (fifo, fifo_share), (ls, ls_share) = setups("fifo"), setups("ls")
    assert 0 < ls < fifo and fifo_share > ls_share > 0
    # setup campaigns: three jobs per change while lots of the state wait
    with pytest.raises(ValueError, match="min_runs"):
        SetupChange(to="X", setup_min=1.0, min_runs=0)
    runs = [SetupChange(to=x, setup_min=30.0, min_runs=3) for x in "XY"]
    camp = {k: (e.model_copy(update={"setup_changes": runs}) if k == "LITHO" else e) for k, e in fab.equipment.items()}
    single = {
        k: (
            e.model_copy(update={"setup_changes": [r.model_copy(update={"min_runs": 1}) for r in runs]})
            if k == "LITHO"
            else e
        )
        for k, e in fab.equipment.items()
    }
    assert setups("fifo", camp)[0] < setups("fifo", single)[0]
    plain = analytics.compute(sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=48), rails))
    assert all(g.setup_share is None for g in plain.groups) and "setup_share" not in plain.model_dump_json()


def test_rework_and_critical_queue_times(fab, run2):
    groups, line, rails, _ = run2
    route = fab.routes[fab.products[0].route_id]
    s = route.steps
    with pytest.raises(ValueError, match="earlier one"):
        bad = [{**s[0].model_dump(), "rework_to": s[1].id}, s[1].model_dump()]
        type(route).model_validate({"id": "r", "steps": bad})
    with pytest.raises(ValueError, match="needs rework_to"):
        type(s[0]).model_validate({**s[0].model_dump(), "rework_probability": 0.1})
    # step 3 sends 30 % of lots back to step 1; steps 0 to 2 must take at most 1 min
    steps = [
        s[0].model_copy(update={"queue_time_limit": QueueTimeLimit(to_step=s[2].id, max_min=1.0)}),
        *s[1:3],
        s[3].model_copy(update={"rework_probability": 0.3, "rework_to": s[1].id}),
        *s[4:],
    ]
    reworked = type(route).model_validate({**route.model_dump(), "steps": [x.model_dump() for x in steps]})
    assert reworked.visits()[:5] == [1.0, 1 / 0.7, 1 / 0.7, 1 / 0.7, 1.0]
    routes = {**fab.routes, route.id: reworked}
    events = sim.run(fab.products, routes, groups, line, Scenario(id="t", horizon_h=48), rails, fab.equipment)
    kinds = [e.kind for e in events]
    kpis = analytics.compute(events)
    assert kpis.reworks == kinds.count("rework") > 0
    assert kpis.queue_time_violations == kinds.count("queue_time_violation") > 0
    assert all(e.value >= 0 for e in events if e.kind == "queue_time_violation")
    assert '"reworks"' in kpis.model_dump_json()
    plain = analytics.compute(sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=48), rails))
    assert plain.reworks is None and "reworks" not in plain.model_dump_json()


def test_process_drift_and_apc_rework(fab, run2):
    groups, line, rails, _ = run2
    with pytest.raises(ValidationError):
        ProcessDrift(rework_per_day=0.1, max_rework=1.0)
    with pytest.raises(ValidationError):
        ProcessDrift(rework_per_day=0.1, apc=1.5)
    route = fab.routes[fab.products[0].route_id]
    s = route.steps
    # step 3 checks steps 1 to 3 and sends the lot back only through drift
    steps = [*s[:3], s[3].model_copy(update={"rework_to": s[1].id}), *s[4:]]
    looped = type(route).model_validate({**route.model_dump(), "steps": [x.model_dump() for x in steps]})
    routes = {**fab.routes, route.id: looped}

    def reworks(apc, pm=()):
        drift = ProcessDrift(rework_per_day=0.2, apc=apc)
        eq = {k: e.model_copy(update={"drift": drift, "pm": list(pm)}) for k, e in fab.equipment.items()}
        scenario = Scenario(id="t", horizon_h=24 * 5, failures=False)
        events = sim.run(fab.products, routes, groups, line, scenario, rails, eq)
        return [e for e in events if e.kind == "rework"]

    free, half, full = reworks(0.0), reworks(0.5), reworks(1.0)
    assert len(free) > len(half) > 0 and not full
    assert all(0 < e.value <= 0.5 for e in free)
    # a PM when the drift reaches 5 %: every ~6 h of process time
    clean = Maintenance(name="clean", at_drift=0.05, duration_h=0.5)
    cleaned = reworks(0.0, [clean])
    assert 0 < len(cleaned) < len(half) and all(e.value < 0.06 for e in cleaned)
    with pytest.raises(ValidationError, match="needs the type's drift"):
        EquipmentType.model_validate({**fab.equipment["ETCH"].model_dump(), "pm": [clean.model_dump()]})
    with pytest.raises(ValidationError, match="exactly one"):
        Maintenance(name="c", at_drift=0.05, every_h=10.0, duration_h=0.5)
    plain = sim.run(fab.products, routes, groups, line, Scenario(id="t", horizon_h=24 * 5, failures=False), rails)
    assert not [e for e in plain if e.kind == "rework"]


def test_a_renewing_pm_prevents_wear_out_failures(fab, run2):
    groups, line, rails, _ = run2
    wearing = [k for k, e in fab.equipment.items() if e.failure_dist == "weibull" and e.weibull_shape > 1]
    assert wearing

    def failures(agn, restoration=None):
        pm = [Maintenance(name="pm", every_h=24.0, duration_h=1.0, as_good_as_new=agn, restoration=restoration)]
        eq = {k: e.model_copy(update={"pm": pm}) if k in wearing else e for k, e in fab.equipment.items()}
        events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 30), rails, eq)
        tools = {p.tool_id for p in line.placements if p.tool_group in wearing}
        return sum(1 for e in events if e.kind == "failure" and e.tool_id in tools)

    assert failures(True) < failures(False, 0.5) < failures(False)
    with pytest.raises(ValidationError, match="not both"):
        Maintenance(name="pm", every_h=24.0, duration_h=1.0, as_good_as_new=True, restoration=0.5)


def test_failure_models_are_fitted_from_events(fab, run2):
    groups, line, rails, _ = run2
    wearing = [k for k, e in fab.equipment.items() if e.failure_dist == "weibull" and e.weibull_shape > 1]
    pm = [Maintenance(name="pm", every_h=48.0, duration_h=1.0, restoration=0.5)]
    eq = {k: e.model_copy(update={"pm": pm}) if k in wearing else e for k, e in fab.equipment.items()}
    events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 120), rails, eq)
    group_of = {p.tool_id: p.tool_group for p in line.placements}
    fits = {f.key: f for f in analytics.fit_failures(events, group_of)}
    assert sorted(fits) == sorted({g.id for g in groups})
    for k in wearing:
        f = fits[k]
        assert f.pms > 0 and f.failures >= 2, f
        lo, hi = f.restoration_ci95
        assert 0.0 <= lo <= f.restoration <= hi <= 1.0, f
        assert f.shape_ci95[0] <= f.shape <= f.shape_ci95[1], f
        assert 0.0 <= f.ageing_p <= 1.0 and (f.ageing_p < 0.5) == (f.shape > 1.0), f
    with pytest.raises(KeyError):
        analytics.fit_failures(events, {next(iter(group_of)): "X"})
    # PMs that restore nothing age the tool: their hours go on the clock
    plain = [Maintenance(name="pm", every_h=48.0, duration_h=8.0)]
    eq = {k: e.model_copy(update={"pm": plain}) if k in wearing else e for k, e in fab.equipment.items()}
    events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 120), rails, eq)
    stops = {f.key: f for f in analytics.fit_failures(events, group_of)}
    runs = {f.key: f for f in analytics.fit_failures(events, group_of, pm_clock="runs")}
    for k in wearing:
        assert runs[k].exposure_h > stops[k].exposure_h and runs[k].failures == stops[k].failures
    with pytest.raises(ValueError, match="pm_clock"):
        analytics.fit_failures(events, group_of, pm_clock="ticks")
    # a known restoration: fixed, no interval of its own
    known = {f.key: f for f in analytics.fit_failures(events, group_of, pm_clock="runs", restoration=0.0)}
    for k in wearing:
        assert known[k].restoration == 0.0 and known[k].restoration_ci95 is None
    with pytest.raises(ValueError, match="restoration"):
        analytics.fit_failures(events, group_of, restoration=1.5)
    # PM plans from the fits: a long repair against a short PM pays for ageing tools
    for k in wearing:
        plan = analytics.plan_pm(fits[k], mttr_h=24.0, pm_h=0.5, cycles=2000)
        assert plan.restoration == fits[k].restoration and plan.curve, plan
        if plan.advice == "pm":
            assert plan.every_h > 0 and plan.availability > plan.availability_without, plan
    random = [k for k, f in fits.items() if f.ageing_p is not None and f.ageing_p >= 0.05]
    for k in random:
        assert analytics.plan_pm(fits[k], 2.0, 1.0).advice == "no_ageing"
    with pytest.raises(ValueError, match="stops or runs"):
        analytics.plan_pm(fits[wearing[0]], 2.0, 1.0, pm_clock="ticks")
    # the repair and PM hours seen, for the plans
    down = {d.key: d for d in analytics.down_times(events, group_of)}
    assert sorted(down) == sorted(fits)
    for k in wearing:
        assert down[k].pms > 0 and down[k].pm_h == pytest.approx(8.0), down[k]
        assert down[k].repairs > 0 and down[k].mttr_h > 0, down[k]
        # the same PM planned for the group's work: what a group is, and its wait
        d = down[k]
        assert 0 < d.load < 1 and d.job_h > 0 and d.logs == 1, d
        group = analytics.PmGroup(tools=d.tools, load=d.load, job_h=d.job_h, variation=d.variation or 1.0)
        plan = analytics.plan_pm(fits[k], mttr_h=24.0, pm_h=0.5, cycles=2000, group=group)
        assert plan.group == group and plan.wait_curve, plan
        if plan.wait_h is not None and plan.wait_h_without is not None:
            assert plan.wait_h <= plan.wait_h_without, plan
    with pytest.raises(ValueError, match="at least 1"):
        analytics.plan_pm(fits[wearing[0]], 2.0, 1.0, group=analytics.PmGroup(tools=0, load=0.5, job_h=1.0))
    with pytest.raises(KeyError):
        analytics.down_times(events, {next(iter(group_of)): "X"})
    # PMs that come together, per group; the tools of two logs never meet
    seen = {o.key: o for o in analytics.pm_overlaps(events, group_of)}
    twice = {o.key: o for o in analytics.pm_overlaps(events, group_of, more_logs=[events])}
    assert seen and set(seen) == set(twice) <= set(down)
    for k, o in seen.items():
        assert o.pms >= down[k].pms and 1 <= o.most <= o.tools == down[k].tools, o
        assert o.clustered == (o.p is not None and o.p < 0.01), o
        assert (twice[k].most, twice[k].tools) == (o.most, 2 * o.tools)
        assert twice[k].together == pytest.approx(o.together, abs=1e-3)
    assert any(o.clustered for o in seen.values()), seen
    with pytest.raises(KeyError):
        analytics.pm_overlaps(events, {next(iter(group_of)): "X"})
    # the PM reading per group by AIC: these PMs restore nothing
    chosen = {s.fit.key: s for s in analytics.select_failure_models(events, group_of)}
    assert sorted(chosen) == sorted(fits)
    for k in wearing:
        s = chosen[k]
        assert len(s.candidates) == 4 and s.chosen in s.candidates, s
        if s.fit.failures_in_pm:
            assert s.chosen.pm_clock == "runs", s
    # by BIC: the same candidates, the least BIC chosen
    by_bic = {s.fit.key: s for s in analytics.select_failure_models(events, group_of, criterion="bic")}
    for k, s in by_bic.items():
        assert s.criterion == "bic" and s.candidates == chosen[k].candidates
        scores = [c.bic for c in s.candidates if c.bic is not None]
        if scores:
            assert s.chosen.bic == min(scores), s
    with pytest.raises(ValueError, match="aic or bic"):
        analytics.select_failure_models(events, group_of, criterion="hqc")
    # a known restoration per key: fixed in the fit, two clocks to choose from
    k = wearing[0]
    known = analytics.fit_failures(events, group_of, restorations={k: 0.3})
    assert next(f for f in known if f.key == k).restoration in (None, 0.3)
    at = {s.fit.key: s for s in analytics.select_failure_models(events, group_of, restorations={k: 0.3})}
    assert [(c.pm_clock, c.fixed_restoration) for c in at[k].candidates] == [("stops", 0.3), ("runs", 0.3)]
    assert all(at[j] == chosen[j] for j in chosen if j != k)
    with pytest.raises(ValueError, match="not in"):
        analytics.select_failure_models(events, group_of, restorations={k: 1.5})
    with pytest.raises(KeyError):
        analytics.fit_failures(events, group_of, restorations={"nowhere": 0.5})


def test_a_drift_sensor_ages_with_the_drift_and_calibrates_apc(fab, run2):
    groups, line, rails, _ = run2
    with pytest.raises(ValidationError, match="sensor_change"):
        ProcessDrift(rework_per_day=0.01, sensor="stage_temp")
    litho = fab.equipment["LITHO"]
    stage = next(s for s in sensors.sensors_for(litho) if s.id == "stage_temp")
    with pytest.raises(ValidationError, match="aging_per_day"):
        litho.model_validate({**litho.model_dump(), "sensors": [{**stage.model_dump(), "aging_per_day": 0.1}],
            "drift": {"rework_per_day": 0.01, "sensor": "stage_temp", "sensor_change": 2.0}})  # fmt: skip
    drift = ProcessDrift(rework_per_day=0.01, sensor="stage_temp", sensor_change=2.0)
    controlled = stage.model_copy(update={"apc": Apc(weight=0.1)})
    eq = {**fab.equipment, "LITHO": litho.model_copy(update={"drift": drift, "sensors": [controlled]})}
    linked = next(s for s in sensors.sensors_for(eq["LITHO"]) if s.id == "stage_temp")
    assert linked.aging_per_day == pytest.approx(0.02)
    events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 20), rails, eq)
    tools = sensors.tool_equipment(line, groups, eq)
    (share,) = sensors.drift_apc_shares(events, tools)
    assert (share.equipment_type, share.sensor) == ("LITHO", "stage_temp")
    assert share.jobs > 100 and 0.5 < share.share < 1.0 and share.lag_days > 0, share
    with pytest.raises(ValidationError, match="apc_lag_days"):
        ProcessDrift(rework_per_day=0.01, apc=0.5, apc_lag_days=share.lag_days)
    lagged = drift.model_copy(update={"apc_lag_days": share.lag_days})
    eq["LITHO"] = eq["LITHO"].model_copy(update={"drift": lagged})
    again = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 20), rails, eq)
    assert sum(e.kind == "rework" for e in again) <= sum(e.kind == "rework" for e in events)
    missing = {t: e.model_copy(update={"drift": drift.model_copy(update={"sensor": "nope"})}) for t, e in tools.items()}
    with pytest.raises(ValueError, match="nope"):
        sensors.drift_apc_shares(events, missing)


def test_queue_time_start_control(fab, run2):
    groups, line, rails, _ = run2
    route = fab.routes[fab.products[0].route_id]
    s = route.steps
    with pytest.raises(ValueError, match="max_lots"):
        QueueTimeLimit(to_step=s[2].id, max_min=60.0, max_lots=0)
    limit = QueueTimeLimit(to_step=s[2].id, max_min=60.0, max_lots=1)
    steps = [s[0].model_copy(update={"queue_time_limit": limit}), *s[1:]]
    gated = type(route).model_validate({**route.model_dump(), "steps": [x.model_dump() for x in steps]})
    routes = {**fab.routes, route.id: gated}
    events = sim.run(fab.products, routes, groups, line, Scenario(id="t", horizon_h=48), rails, fab.equipment)
    # at most one lot of the product between track-in at step 0 and at step 2
    inside = 0
    for e in events:
        if e.kind == "track_in" and e.lot_id.startswith(f"{fab.products[0].id}-L"):
            inside += {s[0].id: 1, s[2].id: -1}.get(e.step_id, 0)
            assert 0 <= inside <= 1
    assert any(e.kind == "lot_ship" for e in events)


def test_ltl_dedication(fab, run2):
    groups, line, rails, _ = run2
    route = fab.routes[fab.products[0].route_id]
    s = route.steps
    litho = [i for i, x in enumerate(s) if x.tool_group == "LITHO"]
    first, later = litho[0], litho[1]
    with pytest.raises(ValueError, match="dedicated_to"):
        bad = [x.model_dump() for x in s]
        bad[first]["dedicated_to"] = s[later].id
        type(route).model_validate({"id": "r", "steps": bad})
    steps = [x.model_dump() for x in s]
    steps[later]["dedicated_to"] = s[first].id
    routes = {**fab.routes, route.id: type(route).model_validate({**route.model_dump(), "steps": steps})}
    events = sim.run(fab.products, routes, groups, line, Scenario(id="t", horizon_h=72), rails, fab.equipment)
    on = {(e.lot_id, e.step_id): e.tool_id for e in events if e.kind == "track_in"}
    pairs = [(t, on.get((lot, s[first].id))) for (lot, step), t in on.items() if step == s[later].id]
    assert pairs and all(t == t0 for t, t0 in pairs)


def test_timed_recipes_set_process_times(fab, run2):
    groups, line, rails, _ = run2
    step = next(s for r in fab.routes.values() for s in r.steps if s.recipe_id and s.batch_size_lots == 1)
    recipe = fab.recipes[step.recipe_id]
    with pytest.raises(ValueError, match="positive"):
        type(recipe).model_validate({**recipe.model_dump(), "time_min": 0.0})
    timed = recipe.model_validate({**recipe.model_dump(), "time_min": 3.0, "wafer_time_min": 0.5})
    assert timed.job_min(25) == 15.5 and recipe.job_min(25) is None
    recipes = {**fab.recipes, recipe.id: timed}
    scenario = Scenario(id="t", horizon_h=48, failures=False)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment, recipes)
    size = {p.id: p.lot_size for p in fab.products}
    ran = {s.id for r in fab.routes.values() for s in r.steps if s.recipe_id == recipe.id}
    start, seen = {}, 0
    for e in events:
        if e.step_id in ran and e.kind == "track_in":
            start[e.lot_id] = e.t
        elif e.step_id in ran and e.kind == "track_out":
            wafers = size[e.lot_id.split("-L")[0]]
            assert e.t - start.pop(e.lot_id) == pytest.approx(3.0 + 0.5 * wafers)
            seen += 1
    assert seen > 0
    # the planned step times no longer match: each step running the recipe is reported once per batch size
    assert capacity.recipe_time_issues(fab.products, fab.routes, fab.recipes) == []
    issues = capacity.recipe_time_issues(fab.products, fab.routes, recipes)
    assert issues and all(f"recipe {recipe.id} takes" in i for i in issues)
    assert {i.split(":")[0].removeprefix("step ") for i in issues} <= ran
    # untimed recipes leave the run as it was
    plain = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    assert sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment, fab.recipes) == plain


def test_random_process_times_and_releases(fab, run2):
    groups, line, rails, _ = run2
    route = fab.routes[fab.products[0].route_id]
    s0 = route.steps[0]
    with pytest.raises(ValueError, match="process_time_offset_min"):
        type(s0).model_validate({**s0.model_dump(), "process_time_offset_min": s0.process_time_min})
    steps = [s0.model_copy(update={"process_time_offset_min": s0.process_time_min / 2}), *route.steps[1:]]
    routes = {**fab.routes, route.id: route.model_copy(update={"steps": steps})}
    products = [p.model_copy(update={"release_dist": "exponential"}) for p in fab.products]
    assert '"release_dist":"exponential"' in engine.js(products[0])
    scenario = Scenario(id="t", horizon_h=48, failures=False)
    events = sim.run(products, routes, groups, line, scenario, rails, fab.equipment)
    ins = {e.lot_id: e.t for e in events if e.kind == "track_in" and e.step_id == s0.id}
    times = [e.t - ins[e.lot_id] for e in events if e.kind == "track_out" and e.step_id == s0.id]
    lo, hi = s0.process_time_min / 2, s0.process_time_min * 1.5
    assert len(set(times)) > 1 and all(lo <= t <= hi for t in times)
    plain = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    first = fab.products[0].id
    released = [e.t for e in events if e.kind == "lot_release" and e.lot_id.startswith(f"{first}-")]
    gaps = {round(b - a, 6) for a, b in zip(released, released[1:], strict=False)}
    assert len(gaps) > 1 and events != plain


def test_low_level_errors_and_the_whole_run(tmp_path):
    e = engine.get()
    with pytest.raises(ValueError, match="scenario"):
        empty = engine.js(Layout(id="l", site_id="s", bays=[], placements=[]))
        e.simulate("[]", "[]", "[]", empty, '{"id": "s", "nope": 1}')
    with pytest.raises(ValueError, match="events line 2"):
        e.kpis('{"t": 0, "kind": "queue"}\n{"t": 1}\n')
    lines = e.run(str(SPEC), str(tmp_path), horizon_h=48.0)
    assert lines[0].startswith("tools: 14 in 8 groups; layout issues: none")
    for name in ("events.jsonl", "sensors.csv", "kpis.json", "fab.usda", "scene.json", "layout.json"):
        assert (tmp_path / name).stat().st_size > 0


def test_downtime_prices_each_cause(tmp_path):
    spec = json.loads(SPEC.read_text())
    for eq in spec["equipment"]:
        if eq["id"] == "ETCH":
            eq["pm"] = [{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    seen = []
    d = json.loads(e.downtime(str(path), causes=["pm"], seeds=2, progress=seen.append, horizon_h=24.0 * 10))
    assert [json.loads(s) for s in seen] == d["costs"]
    (etch,) = d["costs"]
    assert etch["type"] == "ETCH" and etch["cause"] == "pm" and etch["tools"] == 3
    assert etch["cycle_time_h"] > 0 and [r["seed"] for r in etch["runs"]] == [0, 1]
    assert d["baseline"]["cycle_time_h"] > 0
    with pytest.raises(ValueError, match="causes"):
        e.downtime(str(path), causes=["repairs"])
    # staggered PMs: the three ETCH tools no longer stop together
    spread = json.loads(e.downtime(str(path), causes=["pm"], seeds=2, horizon_h=24.0 * 10, pm_stagger=True))
    assert spread["baseline"]["cycle_time_h"] < d["baseline"]["cycle_time_h"]
    assert Scenario(id="s", pm_stagger=True).pm_stagger


def test_break_even_finds_the_repair_time_from_which_pms_pay(tmp_path):
    spec = json.loads(SPEC.read_text())
    for eq in spec["equipment"]:
        if eq["id"] == "ETCH":
            eq |= {"mtbf_h": 60.0, "mttr_h": 0.5, "failure_dist": "weibull", "weibull_shape": 4.0}
            eq["pm"] = [{"name": "clean", "every_h": 40.0, "duration_h": 2.0, "as_good_as_new": True}]
        if eq["id"] == "CMP":
            eq["pm"] = [{"name": "pad", "every_h": 24.0, "duration_h": 1.0}]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    seen = []
    cmp, etch = json.loads(e.break_even(str(path), seeds=3, progress=seen.append, horizon_h=24.0 * 30))
    assert (cmp["types"], cmp["at"], cmp["factor"], cmp["trials"]) == (["CMP"], "never", None, [])
    assert (etch["types"], etch["mttr_h"], etch["at"]) == (["ETCH"], [0.5], "factor")
    assert etch["factor"] > 1 and len(etch["clear_between"]) == 2
    assert sorted(json.loads(s)["factor"] for s in seen) == [t["factor"] for t in etch["trials"]]
    assert next(t for t in etch["trials"] if t["factor"] == 1)["gain"] > 0
    assert etch["cases"] == [] and etch["verdict"] is None
    # the same comparison should the repairs take a day instead
    worn = next(q for q in spec["equipment"] if q["id"] == "ETCH") | {"mttr_h": 24.0}
    cases = {"long": json.dumps({"ETCH": worn})}
    (etch,) = json.loads(e.break_even(str(path), types=["ETCH"], seeds=3, cases=cases, horizon_h=24.0 * 30))
    assert [c["case"] for c in etch["cases"]] == ["long"] and etch["cases"][0]["gain"] < 0
    assert etch["verdict"] == "depends"
    with pytest.raises(ValueError, match="case long"):
        e.break_even(str(path), cases={"long": "{}x"})
    with pytest.raises(ValueError, match="shipped-first"):
        e.break_even(str(path), objective="shipped-first")


def test_keep_up_finds_the_release_plan_the_line_keeps_up_with():
    e = engine.get()
    seen = []
    out = json.loads(
        e.keep_up(
            str(SPEC), seeds=2, max_factor=2.0, step=0.25, tolerance=0.05, progress=seen.append, horizon_h=24.0 * 30
        )
    )
    assert len(seen) == len(out["trials"]) and out["from_h"] == pytest.approx(0.5 * 24 * 30)
    assert 1.0 <= out["factor"] < 2.0
    best = next(t for t in out["trials"] if t["factor"] == out["factor"])
    assert best["keeps_up"] and best["ratio"] >= 0.995
    assert out["clearly_over"] is None or out["clearly_over"] > (out["clearly_kept"] or 0)
    for t in out["trials"]:
        assert t["ci95"] >= 0 and t["clear"] == (abs(t["ratio"] - 0.995) > t["ci95"])
        for r in t["runs"]:
            assert r["wip_end"] - r["wip_from"] == r["released"] - r["shipped"]
    more = json.loads(e.keep_up(str(SPEC), seeds=2, max_seeds=4, confirm_seeds=3, horizon_h=24.0 * 30))
    assert all(len(t["runs"]) == 4 or t["clear"] for t in more["trials"])
    assert more["factor"] in [t["factor"] for t in more["confirmed"]]
    assert all([r["seed"] for r in t["runs"]] == [4, 5, 6] for t in more["confirmed"])
    assert more["confirmed_kept"] in [None, *(t["factor"] for t in more["confirmed"])]
    with pytest.raises(ValueError, match="keep_up"):
        e.keep_up(str(SPEC), seeds=0)
    with pytest.raises(ValueError, match="base"):
        e.keep_up(str(SPEC), base="LITHO")


def test_load_curve_compares_lines_at_the_same_release_plans():
    e = engine.get()
    seen = []
    out = json.loads(
        e.load_curve(
            str(SPEC),
            lines={"implant": "IMPLANT=tool"},
            factors=[0.8, 1.6],
            seeds=2,
            progress=seen.append,
            horizon_h=24.0 * 30,
        )
    )
    given, implant = out["lines"]
    assert [json.loads(t) for t in seen] == [given, implant]
    assert (given["name"], implant["name"], out["from_h"]) == ("as given", "implant", 360.0)
    assert [p["factor"] for p in implant["points"]] == [0.8, 1.6]
    assert given["points"][0]["added_shipped"] is None
    for g, f in zip(given["points"], implant["points"], strict=True):
        assert f["added_shipped"][0] == pytest.approx(f["shipped"] - g["shipped"])
        assert f["added_shipped"][1] >= 0
    assert implant["points"][1]["added_shipped"][0] > 20
    for p in implant["points"]:
        assert p["failures"] == pytest.approx(sum(r["failures"] for r in p["runs"]) / 2)
        assert p["pm_h"] == 0.0 and p["down_h"] > 0 and len(p["saved_down_h"]) == len(p["added_failures"]) == 2
    spec = json.loads(SPEC.read_text())
    slow = next(q for q in spec["equipment"] if q["id"] == "IMPLANT") | {"mttr_h": 12.0}
    cases = {"slow": json.dumps({"IMPLANT": slow})}
    again = json.loads(
        e.load_curve(
            str(SPEC), lines={"implant": "IMPLANT=tool"}, factors=[1.6], seeds=3, cases=cases, horizon_h=24.0 * 30
        )
    )
    assert [(c["name"], c["case"]) for c in again["cases"]] == [("as given", "slow"), ("implant", "slow")]
    assert again["lines"][1]["points"][0]["verdict"]["shipped"] == "better"
    with pytest.raises(ValueError, match="load_curve"):
        e.load_curve(str(SPEC), factors=[])
    with pytest.raises(ValueError, match="a: "):
        e.load_curve(str(SPEC), lines={"a": "LITHO"})


def test_improve_weighs_a_tool_more_against_shorter_setups(tmp_path):
    spec = json.loads(SPEC.read_text())
    for route in spec["routes"]:
        litho = [s for s in route["steps"] if s["tool_group"] == "LITHO"]
        for n, step in enumerate(litho):
            step["setup"] = "AB"[n % 2]
            step["setup_min"] = 30.0
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    seen = []
    d = json.loads(
        e.improve(
            str(path), types=["LITHO"], levers=["tool", "setups"], seeds=2, progress=seen.append, horizon_h=24.0 * 10
        )
    )
    assert sorted(json.loads(s)["lever"] for s in seen) == ["setups:0.5", "tool"]
    assert {g["lever"] for g in d["gains"]} == {"tool", "setups:0.5"}
    both = json.loads(e.improve(str(path), types=["LITHO"], levers=["repairs:0.25", "pm"], seeds=1, horizon_h=24.0))
    assert [g["lever"] for g in both["gains"]] == ["repairs:0.25"]
    spec["equipment"][0]["scrap_on_failure"] = 0.5
    first = spec["equipment"][0]["id"]
    scrap = tmp_path / "scrap.json"
    scrap.write_text(json.dumps(spec))
    cut = json.loads(e.improve(str(scrap), types=[first], levers=["failures", "scrap:0"], seeds=1, horizon_h=240.0))
    assert {g["lever"] for g in cut["gains"]} == {"failures:0.5", "scrap:0"}
    combo = json.loads(e.improve(str(path), combos=["LITHO=tool+LITHO=setups"], seeds=2, horizon_h=24.0 * 10))
    (c,) = combo["combos"]
    assert c["parts"] == [["LITHO", "tool"], ["LITHO", "setups:0.5"]]
    assert len(combo["gains"]) == 2
    parts = sum(g["cycle_time_h"] for g in combo["gains"])
    assert c["interaction"]["cycle_time_h"] == pytest.approx(c["cycle_time_h"] - parts)
    with pytest.raises(ValueError, match="combos"):
        e.improve(str(path), combos=["LITHO"])
    # a base: the line as given has the tool, setups gain on top of it
    based = json.loads(e.improve(str(path), combos=["LITHO=setups"], base="LITHO=tool", seeds=2, horizon_h=24.0 * 10))
    tool = next(g for g in combo["gains"] if g["lever"] == "tool")
    assert based["baseline"]["runs"] == tool["runs"]
    assert based["combos"][0]["runs"] == c["runs"]
    with pytest.raises(ValueError, match="base"):
        e.improve(str(path), combos=["LITHO=tool"], base="LITHO")
    # by lots shipped on a line loaded past its plan
    by_lots = json.loads(
        e.improve(
            str(path),
            types=["LITHO", "FURNACE"],
            levers=["tool"],
            seeds=2,
            greedy=2,
            objective="shipped",
            release_factor=1.4,
            horizon_h=24.0 * 10,
        )
    )
    lots = [g["shipped"] for g in by_lots["gains"]]
    assert lots == sorted(lots, reverse=True)
    for step in by_lots["greedy"]:
        assert "shipped" in step["added"]
    with pytest.raises(ValueError, match="objective"):
        e.improve(str(path), objective="fast")
    for g in d["gains"]:
        assert g["type"] == "LITHO" and g["tools"] == 2 and g["cycle_time_h"] > 0
        assert [r["seed"] for r in g["runs"]] == [0, 1]
    for bad in ["setups:-1", "split:1", "merge:1"]:
        with pytest.raises(ValueError, match="levers"):
            e.improve(str(path), levers=[bad])
    built = json.loads(
        e.improve(str(path), types=["LITHO"], levers=["setups:0", "tool"], seeds=3, greedy=2, horizon_h=24.0 * 14)
    )
    steps = built["greedy"]
    assert steps and steps[0]["part"] == ["LITHO", "setups:0"] and steps[0]["kept"]
    assert steps[0]["added"]["cycle_time_h"] == pytest.approx(steps[0]["cycle_time_h"])
    assert d["greedy"] == [] and d["confirmed"] is None
    again = json.loads(
        e.improve(
            str(path),
            types=["LITHO"],
            levers=["setups:0"],
            seeds=3,
            greedy=1,
            confirm_seeds=2,
            horizon_h=24.0 * 14,
        )
    )["confirmed"]
    assert [r["seed"] for r in again["baseline"]] == [3, 4]
    assert again["steps"][0]["part"] == ["LITHO", "setups:0"] and again["trimmed"] is None
    with pytest.raises(ValueError, match="needs the greedy build"):
        e.improve(str(path), types=["LITHO"], levers=["setups:0"], seeds=1, confirm_seeds=2)
    costed = json.loads(
        e.improve(
            str(path),
            types=["LITHO"],
            levers=["setups:0", "tool"],
            seeds=3,
            greedy=2,
            costs={"tool": 10.0, "setups": 1.0},
            budget=5.0,
            horizon_h=24.0 * 14,
        )
    )
    assert [s["part"] for s in costed["greedy"]] == [["LITHO", "setups:0"]]
    assert costed["greedy"][0]["cost"] == 1.0 and costed["greedy_cost"] == 1.0
    assert costed["curve"] == [] and costed["greedy"][0]["replaces"] is None
    depths = json.loads(
        e.improve(
            str(path),
            types=["LITHO"],
            levers=["setups:0.5", "setups:0"],
            seeds=3,
            greedy=1,
            costs={"setups:0.5": 1.0, "setups:0": 100.0},
            horizon_h=24.0 * 14,
        )
    )
    assert [(s["part"][1], s["replaces"]) for s in depths["greedy"]] == [
        ("setups:0.5", None),
        ("setups:0", "setups:0.5"),
    ]
    alone = {g["lever"]: g["runs"] for g in depths["gains"]}
    assert all(s["runs"] == alone[s["part"][1]] for s in depths["greedy"])
    curve = json.loads(
        e.improve(
            str(path),
            types=["LITHO"],
            levers=["setups:0"],
            seeds=3,
            greedy=2,
            costs={"setups": 1.0},
            budgets=[1.0, 0.0],
            confirm_seeds=2,
            price_factors=[2.0],
            horizon_h=24.0 * 14,
        )
    )
    assert [(p["kind"], p["factor"]) for p in curve["prices"]] == [("setups", 2.0)]
    assert [p["set"] for p in curve["prices"][0]["curve"]] == [[], []]
    assert curve["price_shares"][1]["levers"] == [
        {"type": "LITHO", "kind": "setups", "cases": 1, "levers": [["setups:0", 1]]}
    ]
    curve = curve["curve"]
    assert [(p["budget"], p["cost"], p["set"]) for p in curve] == [(0.0, 0.0, []), (1.0, 1.0, [["LITHO", "setups:0"]])]
    assert all(p["own_build"] for p in curve)
    assert curve[1]["gain"]["more"]["cycle_time_h"] == pytest.approx(curve[1]["gain"]["cycle_time_h"])
    assert [r["seed"] for r in curve[1]["confirmed"]["runs"]] == [3, 4]
    tuned = json.loads(
        e.improve(
            str(path), types=["LITHO"], levers=["setups:0"], seeds=2, greedy=1, tune="workload", horizon_h=24.0 * 14
        )
    )["tuned"]
    assert tuned["with_set"]["trials"][0]["limit"] is None
    assert tuned["lead_time_saved"]["h"] == pytest.approx(
        tuned["given"]["best"]["lead_time_h"] - tuned["with_set"]["best"]["lead_time_h"]
    )
    with pytest.raises(ValueError, match="tune"):
        e.improve(str(path), types=["LITHO"], greedy=1, tune="fifo", seeds=1)
    with pytest.raises(ValueError, match="no cost"):
        e.improve(str(path), types=["LITHO"], levers=["tool"], greedy=1, costs={"setups": 1.0}, seeds=1)


def test_tune_pm_searches_pm_intervals(tmp_path):
    spec = json.loads(SPEC.read_text())
    for eq in spec["equipment"]:
        if eq["id"] == "ETCH":
            eq["pm"] = [{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    seen = []
    # before the search: whether the PMs come together
    kw = {"horizon_h": 24.0 * 10}
    assert [(o["key"], o["clustered"]) for o in json.loads(e.line_pm_overlaps(str(path), **kw))] == [("ETCH", True)]
    assert json.loads(e.line_pm_overlaps(str(path), pm_stagger=True, **kw)) == []
    # with the levers a search pulls first
    assert [o["key"] for o in json.loads(e.line_pm_overlaps(str(path), base="ETCH=pm:0.5", **kw))] == ["ETCH"]
    with pytest.raises(ValueError, match="base"):
        e.line_pm_overlaps(str(path), base="ETCH", **kw)
    with pytest.raises(ValueError, match="base"):
        e.line_pm_overlaps(str(path), base="NONE=tool", **kw)
    # stops for PMs every 48 h: at most one PM each on a tool, due every 8 h
    stops = json.loads(e.line_pm_overlaps(str(path), pm_window_h=48.0, horizon_h=230.0))
    assert [o["pms"] for o in stops] == [4 * stops[0]["tools"]]
    assert Scenario(id="s", pm_window_h=48.0).pm_window_h == 48.0
    with pytest.raises(ValueError, match="pm_window_h"):
        Scenario(id="s", pm_window_h=0.0)
    with pytest.raises(ValueError, match="line_pm_overlaps"):
        e.line_pm_overlaps(str(tmp_path / "none.json"))
    tuned = json.loads(
        e.tune_pm(str(path), factors=[0.0, 3.0], seeds=2, confirm_seeds=2, progress=seen.append, horizon_h=24.0 * 10)
    )
    confirmed = tuned["confirmed"]
    assert [r["seed"] for r in confirmed["given"]["runs"]] == [2, 3]
    assert confirmed["best"]["factors"] == tuned["best"]["factors"]
    trials = tuned["trials"]
    assert [json.loads(s) for s in seen] == trials and len(trials) == 3
    assert trials[0]["changed"] is None and trials[1]["changed"] == ["ETCH", 0.0]
    assert all(len(t["runs"]) == 2 for t in trials)
    best = tuned["best"]
    assert best["feasible"] and best["factors"]["ETCH"] in (0.0, 3.0)
    assert best["cycle_time_h"] < trials[0]["cycle_time_h"]
    etch = EquipmentType.model_validate(tuned["equipment"]["ETCH"])
    assert etch.pm == [] or etch.pm[0].every_h == 24.0
    with pytest.raises(ValueError, match="LITHO"):
        e.tune_pm(str(path), types=["LITHO"], horizon_h=24.0)
    # seeds added while a change is unclear, in steps of `seeds`
    adaptive = json.loads(e.tune_pm(str(path), factors=[3.0], seeds=2, max_seeds=6, horizon_h=24.0 * 10))
    assert all(len(t["runs"]) in (2, 4, 6) for t in adaptive["trials"])
    assert adaptive["best"]["factors"]["ETCH"] == 3.0
    # bounded, none is dropped
    kept = json.loads(e.tune_pm(str(path), types=["ETCH"], max_stretch=2.0, horizon_h=24.0 * 10))
    assert {t["factors"]["ETCH"] for t in kept["trials"]} == {1.0, 2.0, 0.5, 0.75, 1.5}
    with pytest.raises(ValueError, match="at least 1"):
        e.tune_pm(str(path), max_stretch=0.5)
    # from a plan fitted to a run: a PM restoring nothing is dropped at once
    planned = json.loads(e.tune_pm(str(path), from_plan=True, passes=0, horizon_h=24.0 * 10))
    assert [t["planned"] for t in planned["trials"]] == [False, True]
    assert planned["plans"]["ETCH"]["advice"] in ("no_gain", "no_ageing")
    assert planned["trials"][1]["factors"]["ETCH"] == 0.0
    assert planned["wafers_per_h"]["ETCH"] > 0
    grouped = json.loads(e.tune_pm(str(path), from_plan=True, plan_group=True, passes=0, horizon_h=24.0 * 10))
    assert set(grouped["plans"]) == set(planned["plans"])
    with pytest.raises(ValueError, match="needs from_plan"):
        e.tune_pm(str(path), plan_group=True)


def test_the_pm_searches_can_judge_by_lots_shipped(tmp_path):
    spec = json.loads(SPEC.read_text())
    for eq in spec["equipment"]:
        if eq["id"] == "ETCH":
            eq.update(failure_dist="weibull", weibull_shape=4.0, mtbf_h=40.0, mttr_h=1.0, scrap_on_failure=1.0)
            eq["pm"] = [{"name": "clean", "every_h": 48.0, "duration_h": 3.0, "as_good_as_new": True}]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    kw = {"types": ["ETCH"], "factors": [0.0, 0.5], "max_loss": 0.05, "seeds": 3, "horizon_h": 720.0}
    best = {o: json.loads(e.tune_pm(str(path), objective=o, **kw))["best"] for o in ("cycle_time", "shipped")}
    assert best["cycle_time"]["factors"]["ETCH"] == 0.0 and best["shipped"]["factors"]["ETCH"] == 0.5
    assert best["shipped"]["shipped"] > best["cycle_time"]["shipped"]
    first = json.loads(e.tune_pm(str(path), objective="shipped_first", max_seeds=12, **kw))
    assert first["best"]["factors"]["ETCH"] == 0.5
    with pytest.raises(ValueError, match="two seeds"):
        e.improve(str(path), objective="shipped_first", seeds=1)
    d = json.loads(e.improve(str(path), types=["ETCH"], levers=["tool"], objective="shipped_first", greedy=1))
    assert len(d["greedy"]) <= 1 and d["gains"][0]["type"] == "ETCH"
    d = json.loads(e.improve(str(path), types=["ETCH"], levers=["tool"], objective="worth:2", greedy=1))
    g, s = d["gains"][0], d["greedy"]
    assert g["worth"] == pytest.approx(g["shipped"] + 2 * g["cycle_time_h"]) and g["ci95"]["worth"] > 0
    assert all(x["kept"] == (x["added"]["worth"] > x["added"]["worth_ci95"]) for x in s)
    d = json.loads(
        e.improve(str(path), types=["ETCH"], levers=["tool", "scrap:0"], greedy=2, worths=[5.0, 1.0], confirm_seeds=2)
    )
    assert [w["worth"] for w in d["worths"]] == [1.0, 5.0]
    for w in d["worths"]:
        for g in (w["gain"], w["confirmed"]):
            assert g["value"]["lots"] == pytest.approx(g["shipped"] + w["worth"] * g["cycle_time_h"])
            assert g["level_at"] is None or g["level_at"] > 0
            if g["level_at"] is None:
                assert g["level_ci95"] is None and not g["level_settled"]
            else:
                low, high = g["level_ci95"]
                assert low <= g["level_at"] and (high is None or g["level_at"] <= high)
                assert g["level_settled"] == (low > 0 and high is not None)
    few, many = (json.loads(e.tune_pm(str(path), objective=o, **kw))["best"] for o in ("worth:0.001", "worth:1000"))
    assert (few["factors"]["ETCH"], many["factors"]["ETCH"]) == (0.5, 0.0)
    with pytest.raises(ValueError, match="positive number"):
        e.improve(str(path), objective="worth:0")
    joint = json.loads(e.tune_joint(str(path), objective="shipped", rounds=1, **kw))
    assert joint["target_shipped"] > 0.95 * joint["baseline"]["shipped"] + 1
    for search in (e.tune_pm, e.tune_joint):
        with pytest.raises(ValueError, match="objective"):
            search(str(path), objective="fast")


def test_tune_pm_searches_setup_campaigns(tmp_path):
    spec = json.loads(SPEC.read_text())
    for route in spec["routes"]:
        litho = [s for s in route["steps"] if s["tool_group"] == "LITHO"]
        for n, step in enumerate(litho):
            step["setup"] = "AB"[n % 2]
    for eq in spec["equipment"]:
        if eq["id"] == "LITHO":
            eq["setup_changes"] = [{"to": s, "setup_min": 30.0, "min_runs": 8} for s in "AB"]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    tuned = json.loads(e.tune_pm(str(path), factors=[0.0, 0.5], campaigns=True, horizon_h=24.0 * 10))
    assert [t["changed"] for t in tuned["trials"]] == [None, ["LITHO", 0.0], ["LITHO", 0.5]]
    runs = {1.0: 8, 0.0: 1, 0.5: 4}[tuned["best"]["factors"]["LITHO"]]
    litho = EquipmentType.model_validate(tuned["equipment"]["LITHO"])
    assert [c.min_runs for c in litho.setup_changes] == [runs, runs]
    with pytest.raises(ValueError, match="setup campaign"):
        e.tune_pm(str(path), types=["ETCH"], campaigns=True, horizon_h=24.0)


def test_tune_joint_searches_pms_and_the_limit_in_turn(tmp_path):
    spec = json.loads(SPEC.read_text())
    for eq in spec["equipment"]:
        if eq["id"] == "ETCH":
            eq["pm"] = [{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec))
    e = engine.get()
    seen = []
    tuned = json.loads(
        e.tune_joint(
            str(path),
            factors=[0.0, 3.0],
            seeds=2,
            rounds=1,
            progress=seen.append,
            confirm_seeds=1,
            baseline_seeds=3,
            horizon_h=24.0 * 10,
        )
    )
    assert [r["seed"] for r in tuned["baseline"]["runs"]] == [0, 1, 2]
    confirmed = tuned["confirmed"]
    assert [r["seed"] for r in confirmed["best"]["runs"]] == [3]
    assert confirmed["limit_alone"]["limit"] == tuned["limit"] == confirmed["best"]["limit"]
    stages = [json.loads(s)[0] for s in seen]
    assert stages[0] == "baseline" and "pm" in stages and stages[-1] == "release"
    assert tuned["target_shipped"] == pytest.approx(0.99 * sum(r["shipped"] for r in tuned["baseline"]["runs"]) / 3)
    (only,) = tuned["rounds"]
    assert only["limit_before"] is None and only["pm"]["best"]["factors"]["ETCH"] in (0.0, 3.0)
    assert tuned["best"]["feasible"] and tuned["equipment"]["ETCH"] == only["pm"]["equipment"]["ETCH"]
    assert tuned["worths"] == []
    seen.clear()
    kw = dict(factors=[3.0], seeds=2, rounds=1, confirm_seeds=2, horizon_h=24.0 * 10)
    worths = json.loads(e.tune_joint(str(path), worths=[50.0, 1.0], progress=seen.append, **kw))["worths"]
    assert [w["worth"] for w in worths] == [1.0, 50.0]
    assert {"worth_pm", "worth_release"} <= {json.loads(s)[0] for s in seen}
    for w in worths:
        for g in (w["gain"], w["confirmed"]):
            assert g["value"]["lots"] == pytest.approx(g["shipped"] + w["worth"] * g["cycle_time_h"])
            assert g["lead_time_h"] is not None
    (lead,) = json.loads(e.tune_joint(str(path), worths=[50.0], worths_lead=True, **kw))["worths"]
    g = lead["gain"]
    assert g["value"]["lots"] == pytest.approx(g["shipped"] + 50 * g["lead_time_h"])
    planned = json.loads(e.tune_joint(str(path), seeds=1, rounds=1, from_plan=True, horizon_h=24.0 * 10))
    assert planned["rounds"][0]["pm"]["trials"][1]["planned"]
    # the tuned types run as a run option
    lines = e.run(str(path), str(tmp_path / "out"), horizon_h=24.0, equipment=json.dumps(tuned["equipment"]))
    assert lines
    with pytest.raises(ValueError, match="equipment"):
        e.run(str(path), str(tmp_path / "out"), horizon_h=24.0, equipment="[]")
    with pytest.raises(ValueError, match="conwip and bottleneck_h"):
        e.tune_joint(str(path), conwip=5)


def test_tune_searches_the_release_limit_by_simulation():
    e = engine.get()
    seen = []
    tuned = json.loads(
        e.tune(str(SPEC), control="conwip", seeds=2, progress=seen.append, horizon_h=24.0 * 10, failures=False)
    )
    trials = tuned["trials"]
    assert trials[0]["limit"] is None and trials[0]["feasible"]
    assert [json.loads(s) for s in seen] == trials
    assert all(len(t["runs"]) == 2 and t["ci95"]["shipped"] is not None for t in trials)
    assert [r["seed"] for r in trials[0]["runs"]] == [0, 1]
    best = tuned["best"]
    assert best["feasible"] and best in trials
    if tuned["tightest"] is not None:
        assert tuned["tightest"]["feasible"] and tuned["tightest"]["limit"] >= 1
    with pytest.raises(ValueError, match="conwip and bottleneck_h"):
        e.tune(str(SPEC), conwip=5)
    with pytest.raises(ValueError, match="control"):
        e.tune(str(SPEC), control="nope")
    with pytest.raises(TypeError, match="nope"):
        e.tune(str(SPEC), nope=1)

    def stop(_):
        raise KeyError("enough")

    with pytest.raises(KeyError, match="enough"):
        e.tune(str(SPEC), progress=stop, horizon_h=48.0, failures=False)
    adaptive = json.loads(
        e.tune(str(SPEC), control="conwip", seeds=2, max_seeds=4, horizon_h=24.0 * 10, failures=False)
    )
    trials = adaptive["trials"]
    assert all(len(t["runs"]) in (2, 4) for t in trials)
    assert len(trials[0]["runs"]) == max(len(t["runs"]) for t in trials)


SMT_MINI = ROOT / "crates/wafertwin-ingest/tests/fixtures/smt2020_mini.xlsx"


def test_smt2020_workbook_loads_and_simulates():
    raw, notes = ingest.read_smt2020(SMT_MINI)
    assert any("preventive maintenance" in n for n in notes) and "notes" not in raw
    fab = ingest.load(SMT_MINI)
    assert [g.id for g in fab.tool_groups] == ["Diff_1", "Etch_1", "Litho_1", "Delay_1"]
    assert [g.dispatch_rule for g in fab.tool_groups] == ["fifo", "fifo", "ls", "fifo"]
    assert fab.equipment["Litho_1"].setup_changes[0].from_ == "SU2"
    assert [(p.id, p.priority, p.super_hot) for p in fab.products] == [
        ("Regular_A", 10, False),
        ("Hot_A", 20, False),
        ("SuperHot_A", 30, True),
    ]
    assert json.loads(engine.get().load(str(SMT_MINI)))["tool_groups"][0]["count"] == 2
    line = layout.generate(fab.tool_groups, fab.site, equipment=fab.equipment)
    assert not line.issues
    events = sim.run(fab.products, fab.routes, fab.tool_groups, line, Scenario(id="smt", horizon_h=72), None,
                     fab.equipment)  # fmt: skip
    assert sum(e.kind == "lot_ship" for e in events) > 0
    with pytest.raises(ValueError, match="nope.xlsx"):
        ingest.read_smt2020(ROOT / "nope.xlsx")


def test_synthetic_fab_plans_and_lays_out(tmp_path):
    raw = ingest.synthetic_fab(tool_types=12, layers=6, products=2, wafer_starts_per_month=8000)
    assert raw == ingest.synthetic_fab(tool_types=12, layers=6, products=2, wafer_starts_per_month=8000)
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(raw))
    fab = ingest.load(path)
    assert len(fab.equipment) == 12 and len(fab.routes) == 2
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    assert {g.id for g in groups} == set(fab.equipment)
    assert not layout.generate(groups, fab.site, equipment=fab.equipment).issues
    with pytest.raises(ValueError, match="at least 9"):
        ingest.synthetic_fab(tool_types=5)


def test_bay_rows_orders_bays_by_flow(tmp_path):
    raw = ingest.synthetic_fab(tool_types=16, layers=6, products=2, wafer_starts_per_month=8000, rows=2)
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(raw))
    fab = ingest.load(path)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    flows = capacity.group_flows(fab.products, fab.routes)
    assert flows and all(a != b and f > 0 for a, b, f in flows)
    plain = layout.generate(groups, fab.site, "bay-rows", equipment=fab.equipment)
    opt = layout.generate(groups, fab.site, "bay-rows", equipment=fab.equipment, flows=flows)
    assert not plain.issues and not opt.issues
    assert len({b.y_m for b in opt.bays}) == 2
    assert layout.flow_distance_m(opt, flows) < layout.flow_distance_m(plain, flows)
    rails = amhs.build_loop(opt)
    assert all(amhs.shortest_path_m(rails, f"port-{a.id}", f"port-{b.id}") < 1e9 for a in opt.bays for b in opt.bays)

    # the same rows facing each other across an aisle
    spine = layout.generate(groups, fab.site, "bay-spine", equipment=fab.equipment, flows=flows)
    assert not spine.issues and {b.faces for b in spine.bays} == {"north", "south"}
    assert layout.flow_distance_m(spine, flows) < layout.flow_distance_m(opt, flows)
    rails = amhs.add_stocker(amhs.build_loop(spine), "STOCKER", -2.0)
    assert all(amhs.shortest_path_m(rails, "port-STOCKER", f"port-{b.id}") < 1e9 for b in spine.bays)

    # the number of rows: fixed, or the one with the least flow distance
    kw = {"equipment": fab.equipment, "flows": flows}
    four = layout.BaySpineSolver(rows=4).solve(groups, fab.site, **kw)
    assert len({(b.y_m + b.length_m if b.faces == "north" else b.y_m) for b in four.bays}) == 4
    best = layout.BaySpineSolver(rows="best").solve(groups, fab.site, **kw)
    assert layout.flow_distance_m(best, flows) <= layout.flow_distance_m(spine, flows) + 1e-6
    with pytest.raises(ValueError):
        layout.BayRowsSolver(rows=0)
    with pytest.raises(ValueError):
        layout.BayRowsSolver(rows="most")


def test_event_log_stays_in_the_engine(fab, run2, tmp_path):
    groups, line, rails, events = run2
    scenario = Scenario(id="t", horizon_h=48)
    log = sim.run_log(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    assert isinstance(log, EventLog) and len(log) == len(events)
    assert log[0] == events[0] and log[-1] == events[-1] and log[10:13] == events[10:13]
    assert list(log) == events and log.kinds() == dict(Counter(e.kind for e in events))

    # the consumers take the log as they take the list
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    mapping = {p.tool_id: p.tool_group for p in line.placements}
    assert analytics.compute(log, mapping) == analytics.compute(events, mapping)
    n, alarms = sensors.write_csv(log, tools, tmp_path / "a.csv", period_min=10.0)
    assert (n, alarms) == sensors.write_csv(events, tools, tmp_path / "b.csv", period_min=10.0)
    assert (tmp_path / "a.csv").read_bytes() == (tmp_path / "b.csv").read_bytes()
    from wafertwin.viewer import WebViewer

    a = WebViewer().export(line, log, tmp_path / "va", fab.equipment, rails).read_text(encoding="utf-8")
    assert a == WebViewer().export(line, events, tmp_path / "vb", fab.equipment, rails).read_text(encoding="utf-8")

    # files
    assert log.write_parquet(tmp_path / "e.parquet") == len(log)
    assert list(EventLog.read_parquet(tmp_path / "e.parquet")) == events
    log.write_jsonl(tmp_path / "e.jsonl")
    assert list(EventLog.read_jsonl(tmp_path / "e.jsonl")) == events
    m, more = sensors.write_parquet(log, tools, tmp_path / "s.parquet", period_min=10.0)
    assert (m, more) == (n, alarms) and (tmp_path / "s.parquet").stat().st_size > 0

    # alarms merge in after same-time events; a window for the viewer
    merged = log.with_alarms(alarms)
    assert len(merged) == len(log) + len(alarms)
    assert [e.t for e in merged] == sorted(e.t for e in [*events, *alarms])
    assert all(e.t <= 600 for e in log.until(600)) and len(log.until(600)) < len(log)
    assert EventLog.of(events[:5]).to_list() == events[:5] and len(EventLog()) == 0
    with pytest.raises(IndexError):
        log[len(log)]


def test_condition_monitoring_and_maintenance_policy(fab, run2):
    groups, line, rails, _ = run2
    with pytest.raises(ValueError, match="recall"):
        ConditionMonitoring(lead_h=2, recall=1.5, maintenance_h=1)
    watch = ConditionMonitoring(lead_h=2, maintenance_h=1)
    equipment = {k: e.model_copy(update={"monitoring": watch}) for k, e in fab.equipment.items()}
    scenario = Scenario(id="t", horizon_h=24 * 20, seed=1)

    def kpis(policy):
        s = scenario.model_copy(update={"maintenance_policy": policy})
        events = sim.run(fab.products, fab.routes, groups, line, s, rails, equipment)
        return events, analytics.compute(events)

    events, reactive = kpis(None)
    alarms = [e for e in events if e.kind == "condition_alarm"]
    assert alarms and all(0 < e.value <= 120 for e in alarms)
    assert sum(g.condition_alarms or 0 for g in reactive.groups) == len(alarms)
    assert all(g.predictive_maintenances is None for g in reactive.groups)

    events, predictive = kpis("predictive")
    failures = sum(g.failures for g in predictive.groups)
    averted = sum(g.predictive_maintenances or 0 for g in predictive.groups)
    assert averted > 10 * failures and failures < sum(g.failures for g in reactive.groups)
    assert '"predictive_maintenances"' in predictive.model_dump_json()
    assert '"condition_alarms"' not in analytics.compute(run2[3]).model_dump_json()

    with pytest.raises(KeyError, match="psychic"):
        kpis("psychic")

    class Like:
        """The engine's ``predictive``: maintain after the job."""

        def __init__(self):
            self.alarms = []

        def on_alarm(self, alarm):
            self.alarms.append(alarm)
            return "after_job"

    like = Like()
    registry.register("maintenance_policies", "py-predictive", like)
    assert kpis("py-predictive")[0] == kpis("predictive")[0]
    context = {"tools", "tools_up", "pm_in_min", "lead_h", "alarm_age_min"}
    assert {"tool_id", "tool_group", "state", "queue_lots", "now"} | context == set(like.alarms[0])
    assert {a["state"] for a in like.alarms} <= {"IDLE", "PROD", "SETUP", "PM"}
    assert all(a["lead_h"] == 2 and a["alarm_age_min"] == 0 for a in like.alarms)

    class Later:
        """Ask again in 15 min, then like ``predictive``."""

        def on_alarm(self, alarm):
            return ("defer", 15.0) if alarm["alarm_age_min"] == 0 else "after_job"

    registry.register("maintenance_policies", "py-later", Later)
    events, _ = kpis("py-later")
    alarm_t = {}
    for e in events:
        if e.kind == "condition_alarm":
            alarm_t[e.tool_id] = e.t
        elif e.kind == "predictive_maintenance":
            assert e.t >= alarm_t[e.tool_id] + 15 - 1e-9
    assert kpis("predictive-pm")[0] == kpis("predictive")[0]  # the example has no time-based PM

    class Busy:
        """Maintain idle tools only."""

        def on_alarm(self, alarm):
            return "now" if alarm["state"] == "IDLE" else "ignore"

    registry.register("maintenance_policies", "idle-only", Busy)
    _, idle = kpis("idle-only")
    done = sum(g.predictive_maintenances or 0 for g in idle.groups)
    assert 0 < done < averted

    class Wrong:
        def on_alarm(self, alarm):
            return "later"

    registry.register("maintenance_policies", "wrong", Wrong)
    with pytest.raises(RuntimeError, match='maintenance policy "wrong" failed') as e:
        kpis("wrong")
    assert isinstance(e.value.__cause__, ValueError)


def test_sensor_realism_and_alarm_stats(fab, run2, tmp_path):
    groups, line, rails, _ = run2
    with pytest.raises(ValueError, match="offset"):
        SensorFault(per_week=1, duration_h=1, kind="offset")
    with pytest.raises(ValueError, match="common cause 'psu'"):
        EquipmentType(
            id="X",
            name="x",
            footprint_m=(1, 1),
            sensors=[
                sensors.sensors_for(fab.equipment["ETCH"])[i].model_copy(
                    update={"fault": SensorFault(per_week=i + 1, duration_h=1, kind="dropout", common="psu")}
                )
                for i in range(2)
            ],
        )
    scenario = Scenario(id="t", horizon_h=24 * 14, seed=2)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    _, alarms = sensors.write_csv(events, tools, tmp_path / "plain.csv", period_min=10)
    assert (tmp_path / "plain.csv").read_text().splitlines()[0] == ",".join(sensors.CSV_FIELDS)
    stats = {s.equipment_type: s for s in sensors.alarm_stats(events, alarms, tools)}
    assert set(stats) == {e.id for e in tools.values()}
    failed = [s for s in stats.values() if s.failures]
    assert failed and all(s.detected <= s.failures and (s.lead_h or 0) <= 12 for s in failed)
    assert sum(s.detected for s in stats.values()) > 0

    # a sensor that ages and gets stuck: labelled readings, a CSV column, more false alarms
    eq = fab.equipment["ETCH"]
    spec = sensors.sensors_for(eq)[0].model_copy(
        update={"aging_per_day": 1.0, "fault": SensorFault(per_week=5, duration_h=2, kind="stuck")}
    )
    worn = {t: (eq.model_copy(update={"sensors": [spec]}) if e.id == "ETCH" else e) for t, e in tools.items()}
    _, worn_alarms = sensors.write_csv(events, worn, tmp_path / "worn.csv", period_min=10)
    assert (tmp_path / "worn.csv").read_text().splitlines()[0].endswith(",source,sensor_fault")
    rows = [r for r in sensors.iter_readings(events, worn, period_min=10) if r.sensor_fault]
    assert rows and all(r.sensor_fault == "stuck" and r.sensor_id == spec.id for r in rows)
    worn_stats = {s.equipment_type: s for s in sensors.alarm_stats(events, worn_alarms, worn)}
    assert worn_stats["ETCH"].false_alarms >= stats["ETCH"].false_alarms

    # run-to-run control cancels the ageing: fewer false alarms
    with pytest.raises(ValueError, match="weight"):
        Apc(weight=0)
    aged = spec.model_copy(update={"fault": None})
    controlled = aged.model_copy(update={"apc": Apc(weight=0.2, max_correction=50)})
    for s, name in [(aged, "aged"), (controlled, "apc")]:
        types = {t: (eq.model_copy(update={"sensors": [s]}) if e.id == "ETCH" else e) for t, e in tools.items()}
        _, found = sensors.write_csv(events, types, tmp_path / f"{name}.csv", period_min=10)
        n = {s.equipment_type: s for s in sensors.alarm_stats(events, found, types)}["ETCH"].false_alarms
        if name == "aged":
            aged_false = n
        else:
            assert n < aged_false, (n, aged_false)
    # watching the controller's correction: alarms of their own, once a PM or repair cycle
    with pytest.raises(ValueError, match="alarm_correction"):
        Apc(weight=0.2, alarm_correction=0)
    with pytest.raises(ValueError, match="alarm_correction"):
        Apc(weight=0.2, baseline_jobs=5)
    watched = aged.model_copy(update={"apc": Apc(weight=0.2, alarm_correction=1.0)})
    types = {t: (eq.model_copy(update={"sensors": [watched]}) if e.id == "ETCH" else e) for t, e in tools.items()}
    _, found = sensors.write_csv(events, types, tmp_path / "watched.csv", period_min=10)
    apc_alarms = [a for a in found if a.sensor_id == f"{watched.id}:apc"]
    assert apc_alarms and all(abs(a.value) >= 1.0 for a in apc_alarms)

    # condition monitoring calibrated from the stats raises false alarms too
    etch = stats["ETCH"]
    watch = ConditionMonitoring(
        lead_h=etch.lead_h or 1, recall=etch.recall or 1, maintenance_h=1, false_alarms_per_week=3
    )
    equipment = {**fab.equipment, "ETCH": eq.model_copy(update={"monitoring": watch})}
    watched = sim.run(fab.products, fab.routes, groups, line, scenario, rails, equipment)
    false = [e for e in watched if e.kind == "condition_alarm" and e.value is None]
    assert false and all(e.tool_id.startswith("ETCH") for e in false)


def test_vehicle_contention(fab, run2, tmp_path):
    groups, line, _, _ = run2
    scenario = Scenario(id="t", horizon_h=48, failures=False, vehicle_contention=True)

    def run(n):
        events = sim.run(fab.products, fab.routes, groups, line, scenario, amhs.build_loop(line, vehicles=n))
        return events, analytics.compute(events)

    events, one = run(1)
    assert one.transport and one.transport.vehicles == 1
    starts = [e for e in events if e.kind == "move_start"]
    assert starts and all(e.vehicle_id == "V001" and e.value >= 0 for e in starts)
    assert sum(e.kind == "move_request" for e in events) >= len(starts)
    _, many = run(20)
    assert many.transport.mean_wait_min < one.transport.mean_wait_min
    assert one.transport.vehicle_utilization > many.transport.vehicle_utilization
    assert '"transport"' not in analytics.compute(run2[3]).model_dump_json()
    # the viewer draws each vehicle's runs; none without contention
    scene_dir = tmp_path / "scene"
    path = WebViewer().export(line, events, scene_dir)
    runs = json.loads(path.read_text())["vehicles"]["V001"]
    assert len(runs) >= len(starts) and {r[6] for r in runs} <= {0.0, 1.0}
    assert "vehicles" not in json.loads(WebViewer().export(line, run2[3], tmp_path / "plain").read_text())
    with pytest.raises(ValueError, match="vehicle"):
        sim.run(fab.products, fab.routes, groups, line, scenario)


def test_line_stocker(fab, run2, tmp_path):
    groups, line, _, _ = run2
    rails = amhs.add_stocker(amhs.build_loop(line, vehicles=3), "STK", -5.0)
    with pytest.raises(ValueError, match="already"):
        amhs.add_stocker(rails, "STK", 10.0)
    assert amhs.travel_time_min(rails, "STK", line.bays[0].id) > 1.0
    scenario = Scenario(id="t", horizon_h=48, failures=False, vehicle_contention=True)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails)
    assert all(e.location != "__start__" for e in events if e.kind == "move_start")
    shipped = {e.lot_id for e in events if e.kind == "lot_ship"}
    stored = {e.lot_id for e in events if e.kind == "move_end" and e.location == "STK"}
    assert shipped and shipped == stored
    scene = json.loads(WebViewer().export(line, events, tmp_path, amhs=rails).read_text())
    assert scene["stockers"] == [["STK", -5.0, 0.0]]
    runs = [r for v in scene["vehicles"].values() for r in v]
    assert any(r[2] == -5.0 or r[4] == -5.0 for r in runs)


def test_lots_go_to_the_bay_of_a_free_tool(fab, run2):
    groups, line, rails, _ = run2
    with pytest.raises(ValueError, match="deliver_to_tool_bay"):
        Scenario(id="t", send_to_free_tool=True)
    # the first tool of a two-tool group stands in another group's bay
    group = next(g for g in groups if g.count > 1)
    first = next(p for p in line.placements if p.tool_group == group.id)
    other = next(b.id for b in line.bays if b.id != first.bay)
    placements = [p.model_copy(update={"bay": other}) if p is first else p for p in line.placements]
    split = line.model_copy(update={"placements": placements})

    def run(free, pre=False):
        s = Scenario(
            id="t", horizon_h=24 * 7, failures=False, deliver_to_tool_bay=True, send_to_free_tool=free, pre_dispatch=pre
        )
        return sim.run(fab.products, fab.routes, groups, split, s, rails, fab.equipment, fab.recipes)

    after, free, pre = run(False), run(True), run(False, pre=True)
    steps = {s.id for r in fab.routes.values() for s in r.steps if s.tool_group == group.id}
    far = lambda ev: sum(e.kind == "queue" and e.location == other and e.step_id in steps for e in ev)  # noqa: E731
    assert far(after) == 0 < far(free)
    assert far(pre) > 0
    moves = lambda ev: sum(e.kind == "move_start" for e in ev)  # noqa: E731
    assert moves(free) < moves(after)
    assert moves(pre) < moves(after)
    with pytest.raises(ValueError, match="send_to_free_tool"):
        Scenario(id="t", deliver_to_tool_bay=True, send_to_free_tool=True, pre_dispatch=True)


def test_rail_graph_from_drawn_rails():
    rails = [amhs.Rail([(0, 0), (10, 0), (10, 5), (0, 5), (0, 0)]), amhs.Rail([(5, 0), (5, -3)], two_way=True)]
    ports = [amhs.RailPort("port-A", 2, 6), amhs.RailPort("tool-T", 5, -3, tool_id="T")]
    g, issues = amhs.rail_graph(rails, ports, speed_m_s=1.0)
    assert issues == []
    # port-A: 1 m spur at (2, 5), back round the loop to (5, 0), down the branch
    assert amhs.shortest_path_m(g, "port-A", "tool-T") == 1 + 2 + 5 + 5 + 3
    assert next(n for n in g.nodes if n.id == "tool-T").tool_id == "T"
    # one-way rail only: tool-T's spur still joins the loop; a second port-A is refused
    _, issues = amhs.rail_graph(rails[:1], [*ports, amhs.RailPort("port-A", 0, 0)])
    assert issues == ["port port-A is given twice"]
    _, issues = amhs.rail_graph([amhs.Rail([(0, 0), (10, 0)])], ports)
    assert issues == ["port tool-T is not connected both ways to port-A"]


def test_intrabay_vehicles_carry_lots_to_the_load_ports(fab, run2, tmp_path):
    groups, line, rails, _ = run2
    with pytest.raises(ValueError, match="intrabay_vehicles"):
        Scenario(id="t", intrabay_vehicles=1, deliver_to_tool_bay=True)
    ib_rails, _ = amhs.add_intrabay(rails, line, groups, fab.equipment)

    def run(n, blocking=None):
        s = Scenario(id="t", horizon_h=48, failures=False, intrabay_vehicles=n, intrabay_blocking=blocking)
        return sim.run(fab.products, fab.routes, groups, line, s, ib_rails, fab.equipment, fab.recipes)

    one, three = run(1), run(3)
    rides = [e for e in one if e.kind == "intrabay_move"]
    assert rides and all(e.vehicle_id.startswith("IB-") and e.value >= 0 for e in rides)
    k1, k3 = analytics.compute(one), analytics.compute(three)
    assert k1.intrabay.moves == len(rides)
    assert k3.intrabay.mean_wait_min <= k1.intrabay.mean_wait_min
    assert analytics.compute(run(0)).intrabay is None
    assert k1.intrabay.mean_blocked_min is None
    # intrabay blocking: an arrival per ride, the minutes blocked on the rail
    with pytest.raises(ValueError, match="intrabay_blocking needs intrabay_vehicles"):
        Scenario(id="t", intrabay_blocking=RailBlocking())
    blocked = run(3, RailBlocking(spacing_m=20, ports_on_line=True))
    arrive = [e for e in blocked if e.kind == "intrabay_arrive"]
    assert arrive and all(e.value >= 0 for e in arrive)
    kb = analytics.compute(blocked)
    assert kb.intrabay.mean_blocked_min is not None and kb.intrabay.mean_blocked_min >= 0
    # the viewer draws each bay vehicle's runs along the rail
    path = WebViewer().export(line, blocked, tmp_path, fab.equipment, ib_rails)
    runs = json.loads(path.read_text())["intrabay_vehicles"]
    assert set(runs) == {e.vehicle_id for e in blocked if e.kind == "intrabay_move"}
    assert all(t0 <= t1 and loaded in (0, 1) and len(pts) >= 2 for r in runs.values() for t0, t1, loaded, pts in r)
    # two-way aisles as one track: the same rides, oncoming vehicles wait for each other
    one_track = run(3, RailBlocking(spacing_m=20, ports_on_line=True, single_track=True))
    assert len([e for e in one_track if e.kind == "intrabay_arrive"]) > 0
    assert analytics.compute(one_track).intrabay.mean_blocked_min >= kb.intrabay.mean_blocked_min
    assert "single_track" not in RailBlocking().model_dump(exclude_defaults=True)
    # a second lane: vehicles overtake one loading on the rail
    two_lanes = run(3, RailBlocking(spacing_m=20, ports_on_line=True, lanes=2))
    assert analytics.compute(two_lanes).intrabay.mean_blocked_min <= kb.intrabay.mean_blocked_min
    assert "lanes" not in RailBlocking().model_dump(exclude_defaults=True)
    # lanes on single edges: where vehicles load, the rest keep the scenario's
    wide = ib_rails.model_copy(deep=True)
    for e in wide.edges:
        if e.dst.startswith("tool-"):
            e.lanes = 2
    assert sum(e.lanes == 2 for e in AmhsGraph.model_validate(wide.model_dump()).edges) > 0
    with pytest.raises(ValidationError):
        AmhsEdge(src="a", dst="b", length_m=1.0, lanes=0)


def test_rail_blocking(fab, run2):
    groups, line, _, _ = run2
    rails = amhs.build_loop(line, vehicles=4)
    with pytest.raises(ValueError, match="needs vehicle contention"):
        sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", rail_blocking=RailBlocking()), rails)
    # 30 m of rail per vehicle: the 9 m between neighbouring bays hold one at a time
    scenario = Scenario(id="t", horizon_h=72, vehicle_contention=True, rail_blocking=RailBlocking(spacing_m=30))
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    kpis = analytics.compute(events, {p.tool_id: p.tool_group for p in line.placements})
    assert kpis.transport.mean_blocked_min is not None and kpis.transport.mean_blocked_min >= 0
    assert all(e.value is not None for e in events if e.kind == "move_end")
    free = sim.run(
        fab.products,
        fab.routes,
        groups,
        line,
        scenario.model_copy(update={"rail_blocking": None}),
        rails,
        fab.equipment,
    )
    assert analytics.compute(free).transport.mean_blocked_min is None
    # ports on the main line: vehicles stop on the rail to load, the ones behind wait
    on_line = scenario.model_copy(update={"rail_blocking": RailBlocking(spacing_m=0.5, ports_on_line=True)})
    stops = sim.run(fab.products, fab.routes, groups, line, on_line, rails, fab.equipment)
    assert analytics.compute(stops).transport.mean_blocked_min > 0


def test_look_ahead_batching(fab, run2):
    groups, line, rails, _ = run2
    tg = {p.tool_id: p.tool_group for p in line.placements}
    ct = {}
    for policy in ("max_wait", "look_ahead"):
        scenario = Scenario(id="t", horizon_h=24 * 14, batch_policy=policy)
        events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
        ct[policy] = analytics.compute(events, tg).mean_cycle_time_h
    assert ct["look_ahead"] < ct["max_wait"]  # WET stops waiting for partners that come too late
    with pytest.raises(ValueError):
        Scenario(id="t", batch_policy="fill")
    # looking further back: a valid run, and only with the look-ahead
    scenario = Scenario(id="t", horizon_h=24 * 14, batch_policy="look_ahead", look_ahead_steps=3)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    assert analytics.compute(events, tg).lots_shipped > 0
    with pytest.raises(ValueError, match="look_ahead_steps needs"):
        Scenario(id="t", look_ahead_steps=2)
    # weighing the lots' waiting: batches start no later on average
    scenario = Scenario(id="t", horizon_h=24 * 14, batch_policy="look_ahead", batch_wait_weight=1.0)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    assert analytics.compute(events, tg).lots_shipped > 0
    with pytest.raises(ValueError, match="batch_wait_weight needs"):
        Scenario(id="t", batch_wait_weight=1.0)


def test_bay_buffer(fab, run2):
    groups, line, _, _ = run2
    rails = amhs.build_loop(line, vehicles=4)
    buffer = BayBuffer(lots_per_tool=1)
    with pytest.raises(KeyError, match="need an AMHS graph with a stocker"):
        sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", bay_buffer=buffer), rails)
    rails = amhs.add_lane_stockers(rails)
    assert [n.id for n in rails.nodes if n.kind == "stocker"] == ["port-BUFFER-0"]
    scenario = Scenario(id="t", horizon_h=72, vehicle_contention=True, bay_buffer=buffer)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    stores = [e for e in events if e.kind == "store"]
    assert stores and all(e.location == "BUFFER-0" for e in stores)
    kpis = analytics.compute(events, {p.tool_id: p.tool_group for p in line.placements})
    assert kpis.storage is not None and kpis.storage.stores == len(stores)
    assert kpis.storage.mean_stored_min > 0
    plain = sim.run(fab.products, fab.routes, groups, line, scenario.model_copy(update={"bay_buffer": None}), rails)
    assert analytics.compute(plain).storage is None
    # held at origin: no stocker needed, lots wait at the bay they left (or the start)
    held = BayBuffer(lots_per_tool=1, hold_at_origin=True)
    loop = amhs.build_loop(line, vehicles=4)
    origin = sim.run(fab.products, fab.routes, groups, line, scenario.model_copy(update={"bay_buffer": held}), loop)
    holds = [e for e in origin if e.kind == "store"]
    assert holds and all(not e.location.startswith("BUFFER") for e in holds)
    # one lot on a tool's port: tools block (or the line jams for good)
    ported = held.model_copy(update={"port_lots": 1})
    blocked = sim.run(fab.products, fab.routes, groups, line, scenario.model_copy(update={"bay_buffer": ported}), loop)
    assert any(e.state == "BLOCKED" for e in blocked)
    tg = {p.tool_id: p.tool_group for p in line.placements}
    assert any(g.blocked_share for g in analytics.compute(blocked, tg).groups)
    with pytest.raises(ValueError, match="port_lots needs hold_at_origin"):
        BayBuffer(lots_per_tool=1, port_lots=1)
    assert '"storage"' not in analytics.compute(plain).model_dump_json()
    # a crane taking 3 min a lot: stores and retrieves at least that far apart
    slow = scenario.model_copy(update={"bay_buffer": BayBuffer(lots_per_tool=1, stocker_lots=5, handling_min=3.0)})
    events = sim.run(fab.products, fab.routes, groups, line, slow, rails, fab.equipment)
    times = [e.t for e in events if e.kind in ("store", "retrieve")]
    assert times and all(b - a >= 3.0 - 1e-9 for a, b in zip(times, times[1:], strict=False))
    with pytest.raises(ValueError):
        BayBuffer(handling_min=-1.0)
    with pytest.raises(ValueError):
        BayBuffer(cranes=0)
    two = slow.model_copy(update={"bay_buffer": BayBuffer(lots_per_tool=1, handling_min=3.0, cranes=2)})
    events = sim.run(fab.products, fab.routes, groups, line, two, rails, fab.equipment)
    times = [e.t for e in events if e.kind in ("store", "retrieve")]
    assert all(c - a >= 3.0 - 1e-9 for a, c in zip(times, times[2:], strict=False))


def test_conwip_release_control(fab, run2):
    groups, line, rails, _ = run2
    tg = {p.tool_id: p.tool_group for p in line.placements}
    scenario = Scenario(id="t", horizon_h=24 * 7, release_control=ReleaseControl(wip_lots=12))
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    wip = most = 0
    for e in events:
        wip += {"lot_release": 1, "lot_ship": -1}.get(e.kind, 0)
        most = max(most, wip)
    assert most == 12
    kpis = analytics.compute(events, tg)
    hold = kpis.release_hold
    assert hold is not None and hold.released == kpis.lots_released and hold.held > 0
    assert 0 < hold.mean_hold_min <= hold.max_hold_min
    plain = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24), rails)
    assert '"release_hold"' not in analytics.compute(plain).model_dump_json()
    with pytest.raises(ValueError):
        ReleaseControl(wip_lots=0)
    with pytest.raises(ValueError, match="set wip_lots or bottleneck_h"):
        ReleaseControl()
    with pytest.raises(ValueError, match="bottleneck needs bottleneck_h"):
        ReleaseControl(wip_lots=3, bottleneck="FURNACE")
    # workload release on the furnaces: their work not yet started stays under 1 h a tool
    control = ReleaseControl(bottleneck_h=1, bottleneck="FURNACE")
    scenario = Scenario(id="t", horizon_h=24 * 7, release_control=control)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    hold = analytics.compute(events, tg).release_hold
    assert hold is not None and hold.held > 0
    with pytest.raises(KeyError, match="not a planned tool group"):
        bad = scenario.model_copy(update={"release_control": ReleaseControl(bottleneck_h=4, bottleneck="NOPE")})
        sim.run(fab.products, fab.routes, groups, line, bad, rails, fab.equipment)


def test_pms_due_soon_join_in_one_stop(tmp_path):
    """``EquipmentType.pm_merge`` from the pydantic model to the simulator."""
    from wafertwin.core import EquipmentType, PmMerge

    with pytest.raises(ValueError, match="window"):
        PmMerge(window=1.0)
    spec = json.loads((ROOT / "examples" / "minifab" / "fabspec.json").read_text(encoding="utf-8"))
    etch = next(e for e in spec["equipment"] if e["id"] == "ETCH")
    etch["pm"] = [
        {"name": "a", "every_h": 50.0, "duration_h": 8.0},
        {"name": "b", "every_h": 55.0, "duration_h": 6.0},
    ]
    merged = EquipmentType(**etch, pm_merge=PmMerge(window=0.2, saved_h=2.0))
    etch.update(json.loads(merged.model_dump_json(exclude_none=True)))
    path = tmp_path / "spec.json"
    path.write_text(json.dumps(spec), encoding="utf-8")
    e = importlib.import_module("wafertwin._engine")
    d = json.loads(e.improve(str(path), types=["ETCH"], levers=["merge:0.2:2", "merge:0.2:5"], seeds=2))
    gains = {g["lever"]: g["cycle_time_h"] for g in d["gains"]}
    assert gains["merge:0.2:2"] == 0.0  # as the spec has it
    assert gains["merge:0.2:5"] > 0.0


def test_a_pm_that_covers_another(tmp_path):
    """``Maintenance.covers`` from the pydantic model to the simulator."""
    from wafertwin.core import EquipmentType

    spec = json.loads(SPEC.read_text(encoding="utf-8"))
    etch = next(e for e in spec["equipment"] if e["id"] == "ETCH")
    weekly = {"name": "weekly", "every_h": 56.0, "duration_h": 8.0}
    monthly = {"name": "monthly", "every_h": 120.0, "duration_h": 12.0, "covers": ["weekly"]}
    for bad, what in [(["nope"], "no such plan"), (["monthly"], "must not cover itself")]:
        with pytest.raises(ValueError, match=what):
            EquipmentType(**{**etch, "pm": [weekly, {**monthly, "covers": bad}]})
    with pytest.raises(ValueError, match="must not cover itself"):
        EquipmentType(**{**etch, "pm": [{**weekly, "covers": ["monthly"]}, monthly]})
    covering = EquipmentType(**{**etch, "pm": [weekly, monthly]})
    etch.update(json.loads(covering.model_dump_json(exclude_none=True)))
    path = tmp_path / "spec.json"
    path.write_text(json.dumps(spec), encoding="utf-8")
    e = importlib.import_module("wafertwin._engine")
    with pytest.raises(ValueError, match="no lever applies"):
        e.improve(str(path), types=["ETCH"], levers=["cover"], seeds=1)
    etch["pm"] = [weekly, {k: v for k, v in monthly.items() if k != "covers"}]
    path.write_text(json.dumps(spec), encoding="utf-8")
    d = json.loads(e.improve(str(path), types=["ETCH"], levers=["cover", "cover:0.2"], seeds=2, horizon_h=1440.0))
    gains = {g["lever"]: g["cycle_time_h"] for g in d["gains"]}
    assert gains["cover:0.2"] > max(gains["cover"], 0.0)  # weekly PMs at 112 h wait for the monthly at 120 h
    # the plan itself may say how long it waits for the other
    etch["pm"] = [{**weekly, "grace": 0.2}, monthly]
    EquipmentType(**etch)
    with pytest.raises(ValueError, match="grace"):
        EquipmentType(**{**etch, "pm": [{**weekly, "grace": 1.0}, monthly]})
    path.write_text(json.dumps(spec), encoding="utf-8")
    with pytest.raises(ValueError, match="no lever applies"):
        e.improve(str(path), types=["ETCH"], levers=["cover:0.2"], seeds=1)


def test_improve_refines_the_greedy_set(tmp_path):
    """The halved setups go for the tool the budget could not pay beside them."""
    spec = json.loads(SPEC.read_text(encoding="utf-8"))
    for route in spec["routes"]:
        for n, step in enumerate(s for s in route["steps"] if s["tool_group"] == "LITHO"):
            step.update(setup="AB"[n % 2], setup_min=30.0)
    path = tmp_path / "fabspec.json"
    path.write_text(json.dumps(spec), encoding="utf-8")
    e = importlib.import_module("wafertwin._engine")
    d = json.loads(
        e.improve(
            str(path),
            types=["LITHO"],
            levers=["tool", "setups:0.5"],
            seeds=6,
            greedy=2,
            costs={"tool": 5.0, "setups": 1.0},
            budget=5.0,
            confirm_seeds=2,
            refine=3,
            refine_seeds=8,
            horizon_h=24.0 * 30,
        )
    )
    r = d["refined"]
    assert r["set"] == [["LITHO", "tool"]] and r["cost"] == 5.0
    took = [s for s in r["steps"] if s["taken"]]
    assert took[-1]["checked"] is None  # a trade that clearly gains is no saver
    assert took[-1]["removed"] == ["LITHO", "setups:0.5"] and took[-1]["added"] == ["LITHO", "tool"]
    assert r["gain"]["more"]["cycle_time_h"] > 0
    assert [x["seed"] for x in r["confirmed"]["runs"]] == [6, 7]
    with pytest.raises(ValueError, match="greedy build"):
        e.improve(str(path), refine=1)
    with pytest.raises(ValueError, match="greedy build"):
        e.improve(str(path), max_seeds=5)
    d = json.loads(
        e.improve(str(path), types=["LITHO"], levers=["tool", "repairs:0.5"], seeds=2, greedy=2, max_seeds=5)
    )
    assert d["greedy"] and all(len(g["runs"]) in (2, 4, 5) for g in d["greedy"])
    levers = {"types": ["LITHO"], "levers": ["tool", "setups:0.0", "repairs:0.5"], "seeds": 2, "greedy": 3}
    d = json.loads(e.improve(str(path), rerank=3, **levers))
    # the first goes by the gains alone, the set's order by what each adds
    assert d["greedy"][0] == json.loads(e.improve(str(path), **levers))["greedy"][0]
    with pytest.raises(ValueError, match="greedy build"):
        e.improve(str(path), rerank=2)
    with pytest.raises(ValueError, match="more seeds than the build"):
        e.improve(str(path), greedy=1, refine=1, seeds=3, refine_seeds=2)


def test_some_failures_damage_the_tool(fab, run2):
    groups, line, rails, _ = run2
    tg = {p.tool_id: p.tool_group for p in line.placements}
    major = MajorFailure(probability=0.3, mttr_h=60.0)
    worse = {k: v.model_copy(update={"major_failure": major}) for k, v in fab.equipment.items()}
    events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 60), rails, worse)
    hit = Counter(tg[e.tool_id] for e in events if e.kind == "failure" and e.value is not None)
    failed = Counter(tg[e.tool_id] for e in events if e.kind == "failure")
    assert hit and hit.total() < failed.total()
    kpis = analytics.compute(events, tg)
    assert {g.tool_group: g.major_failures for g in kpis.groups if g.major_failures} == hit
    eq = fab.equipment["ETCH"]
    damaged = worse["ETCH"]
    assert equipment.mean_ttr_h(eq) == eq.mttr_h
    assert equipment.mean_ttr_h(damaged) == pytest.approx(0.7 * eq.mttr_h + 18.0)
    assert equipment.availability(damaged) == pytest.approx(eq.mtbf_h / (eq.mtbf_h + 0.7 * eq.mttr_h + 18.0))
    with pytest.raises(ValidationError):
        MajorFailure(probability=0.0, mttr_h=60.0)


def test_repairs_that_come_with_age_show_in_the_fit(fab, run2):
    groups, line, rails, _ = run2
    tg = {p.tool_id: p.tool_group for p in line.placements}
    wears = {"failure_dist": "weibull", "weibull_shape": 3.0, "mtbf_h": 60.0, "mttr_h": 1.0}
    worn = {"major_failure": MajorFailure(probability=1.0, mttr_h=20.0, from_age_h=70.0)}
    found, fits, events_of = {}, {}, {}
    for name, extra in (("plain", {}), ("worn", worn)):
        eq = dict(fab.equipment)
        eq["ETCH"] = eq["ETCH"].model_copy(update=wears | extra)
        events = sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 120), rails, eq)
        events_of[name] = events
        fits[name] = next(f for f in analytics.fit_failures(events, tg) if f.key == "ETCH")
        found[name] = fits[name].repair_age
    assert found["worn"].p < 0.001 < found["plain"].p
    assert found["worn"].older_h > 5 * found["worn"].younger_h
    assert found["worn"].repairs >= 8 and found["worn"].oldest_h > found["worn"].split_h
    # the same repairs as a simulator input
    major = fits["worn"].repairs.major
    assert major.from_age_ci95[0] <= 70.0 <= major.from_age_ci95[1]
    assert fits["plain"].repairs.major is None
    back = analytics.apply_fit(fab.equipment["ETCH"], fits["worn"])
    assert back.major_failure == MajorFailure(
        probability=major.probability, mttr_h=major.mttr_h, from_age_h=major.from_age_h
    )
    assert back.mttr_h == fits["worn"].repairs.mttr_h == pytest.approx(1.0, rel=0.3)
    assert analytics.apply_fit(back, fits["plain"]).major_failure is None
    for i, bound in enumerate(("low", "high")):
        at = analytics.apply_fit(fab.equipment["ETCH"], fits["worn"], bound=bound).major_failure
        ends = major.probability_ci95[i] * major.mttr_ci95[i]
        cost, fitted = at.probability * at.mttr_h, major.probability * major.mttr_h
        assert ends <= cost < fitted if bound == "low" else fitted < cost <= ends
    # their repair hours known: the plain log then bounds how often they come
    known = next(
        f for f in analytics.fit_failures(events_of["plain"], tg, major_mttr_h={"ETCH": 20.0}) if f.key == "ETCH"
    )
    none = known.repairs.major
    assert none.mttr_ci95 == (20.0, 20.0) and none.probability == 0.0 < none.probability_ci95[1] < 0.2
    assert analytics.apply_fit(back, known).major_failure is None
    assert analytics.apply_fit(back, known, bound="high").major_failure.probability == none.probability_ci95[1]
    chosen = analytics.select_failure_models(events_of["worn"], tg, major_mttr_h={"ETCH": 20.0})
    assert next(s for s in chosen if s.fit.key == "ETCH").fit.repairs.major.mttr_h == 20.0
    # the two logs together: one model, which the longer repairs of one do not fit
    more = {"more_logs": [events_of["worn"]]}
    both = next(f for f in analytics.fit_failures(events_of["plain"], tg, **more) if f.key == "ETCH")
    assert both.failures == fits["plain"].failures + fits["worn"].failures
    assert both.agreement.majors_p < 0.01 and [s.majors for s in both.agreement.logs][0] == 0
    assert both.agreement.repairs_p < 0.01 and fits["plain"].agreement is None
    assert [s.failures for s in both.agreement.logs] == [fits["plain"].failures, fits["worn"].failures]
    assert sum(s.expected_failures for s in both.agreement.logs) == pytest.approx(both.failures, abs=0.02)
    chosen = analytics.select_failure_models(events_of["plain"], tg, **more)
    assert all(s.fit.agreement is not None for s in chosen if s.fit.failures >= 2)
    down = {d.key: d.repairs for d in analytics.down_times(events_of["plain"], tg, **more)}
    assert down["ETCH"] == sum(s.repairs for s in both.agreement.logs)
    # a log cut in two, the second carrying on (its minutes from 0 again): the tools stay the same
    cut = 24 * 60 * 30
    first = [e for e in events_of["worn"] if e.t <= cut]
    rest = [e.model_copy(update={"t": e.t - first[-1].t}) for e in events_of["worn"] if e.t > cut]
    joined, apart = (
        next(f for f in analytics.fit_failures(first, tg, more_logs=[rest], **kw) if f.key == "ETCH")
        for kw in ({"carry_on": [1]}, {})
    )
    whole = fits["worn"]
    assert (joined.tools, joined.failures, joined.pms) == (whole.tools, whole.failures, whole.pms)
    assert joined.shape == pytest.approx(whole.shape, abs=2e-3) and apart.shape != joined.shape
    assert joined.exposure_h == pytest.approx(whole.exposure_h, abs=0.2) and len(joined.agreement.logs) == 2
    split = analytics.down_times(first, tg, [rest], [1])
    assert [(d.repairs, d.pms) for d in split] == [
        (d.repairs, d.pms) for d in analytics.down_times(events_of["worn"], tg)
    ]
    assert analytics.select_failure_models(first, tg, more_logs=[rest], carry_on=[1])
    # tools in use where the log begins: their ages, or without what they did up to the first repair
    tool = min(t for t, g in tg.items() if g == "ETCH")
    aged, used = (
        next(f for f in analytics.fit_failures(rest, tg, **kw) if f.key == "ETCH")
        for kw in ({"start_ages": {tool: 30.0}}, {"in_use": True})
    )
    new = next(f for f in analytics.fit_failures(rest, tg) if f.key == "ETCH")
    assert (aged.failures, new.failures_left_out) == (new.failures, 0) and aged.shape != new.shape
    assert used.failures_left_out > 0 and used.failures + used.failures_left_out == new.failures
    assert analytics.select_failure_models(rest, tg, start_ages=[{tool: 30.0}], in_use=True)
    assert 0.0 <= new.start_p <= 1.0 and used.start_p is None
    assert analytics.combined_start_p([new, used]) == pytest.approx(new.start_p, abs=1e-5)
    assert analytics.combined_start_p([used]) is None
    with pytest.raises(ValueError, match="start age"):
        analytics.fit_failures(rest, tg, start_ages={tool: -1.0})
    with pytest.raises(ValueError, match="2 maps for 1 logs"):
        analytics.fit_failures(rest, tg, start_ages=[{}, {}])
    with pytest.raises(KeyError, match="no such tool"):
        analytics.fit_failures(rest, tg, start_ages={"NONE-1": 1.0})
    # a tool among others that fail less often: named, and the shape is that of a single tool
    mixed = {t: "ALL" if g in ("ETCH", "LITHO") else g for t, g in tg.items()}
    fit = next(f for f in analytics.fit_failures(events_of["worn"], mixed) if f.key == "ALL")
    often = analytics.frequent_failers([fit])
    assert often and all(tg[t.tool] == "ETCH" and t.key == "ALL" and t.times > 1 for t in often)
    assert fit.tool_spread.p < 0.01 and fit.tool_spread.shape > fit.shape
    assert sum(t.failures for t in fit.tool_spread.tools) == fit.failures
    assert not analytics.frequent_failers(fits.values())
    apart = analytics.fit_failures(events_of["worn"], mixed, set_apart=0.05)
    own = [f for f in apart if f.apart]
    assert {f.apart.tool for f in own} >= {t.tool for t in often} and own[0].key == f"ALL/{own[0].apart.tool}"
    down = analytics.down_times(events_of["worn"], mixed, fits=apart)
    assert [d.key for d in down] == [f.key for f in apart]
    assert analytics.select_failure_models(events_of["worn"], mixed, set_apart=0.05)
    # the tools set apart get models of their own in the type
    eq = fab.equipment["ETCH"].model_copy(update={"tools": {"GONE-01": ToolModel(mtbf_h=1.0)}})
    base = next(f for f in apart if f.key == "ALL")
    both = analytics.apply_fit(eq, base, apart=own)
    assert set(both.tools) == {f.apart.tool for f in own}
    assert not analytics.apply_fit(eq, base).tools
    t = own[0].apart.tool
    assert both.of_tool(t) == analytics.apply_fit(eq, own[0])
    assert both.of_tool("other") == analytics.apply_fit(eq, base)
    with pytest.raises(ValueError, match="not the fit of a tool set apart"):
        analytics.apply_fit(eq, base, apart=[base])
    bad = {"pm": [{"name": "m", "at_drift": 0.1, "duration_h": 1}]}
    with pytest.raises(ValueError, match="at_drift"):
        EquipmentType(id="E", name="E", footprint_m=(1, 1), tools={"E-1": bad})
    # a tool taken out: its time ends there, and without that it shows by its silence
    left = [e for e in events_of["worn"] if e.tool_id != tool or e.t <= cut]
    plain, served = (
        next(f for f in analytics.fit_failures(left, tg, **kw) if f.key == "ETCH")
        for kw in ({}, {"service": {tool: (None, cut / 60)}})
    )
    silent = analytics.silent_tools(left)
    assert [s.tool for s in silent] == [tool] and silent[0].last_h <= cut / 60 and silent[0].silent_h > 24
    assert not analytics.silent_tools(left, service={tool: (None, cut / 60)})
    last = max(e.t for e in left if e.tool_id == tool)
    assert last <= silent[0].to_h * 60 < last + 6.1
    drafted = analytics.fit_failures(left, tg, service={s.tool: (None, s.to_h) for s in silent})
    assert next(f for f in drafted if f.key == "ETCH").failures == plain.failures
    assert not analytics.silent_tools(first, more_logs=[rest], carry_on=[1])
    assert served.failures == plain.failures and served.exposure_h < plain.exposure_h - silent[0].silent_h / 2
    assert analytics.down_times(left, tg, service=[{tool: (1.0, cut / 60)}])
    with pytest.raises(ValueError, match="start must be below"):
        analytics.fit_failures(left, tg, service={tool: (5.0, 2.0)})
    with pytest.raises(KeyError, match="no such tool"):
        analytics.down_times(left, tg, service={"NONE-1": (None, 2.0)})
    for number, match in ((1, "after the end"), (2, "carry_on")):
        with pytest.raises(ValueError, match=match):
            late = [e.model_copy(update={"t": e.t + cut + 5000.0}) for e in rest]
            analytics.fit_failures(first, tg, more_logs=[late], carry_on=[number])
    with pytest.raises(ValueError, match="hours"):
        analytics.fit_failures(events_of["plain"], tg, major_mttr_h={"ETCH": 0.0})
    with pytest.raises(KeyError):
        analytics.fit_failures(events_of["plain"], tg, major_mttr_h={"NONE": 5.0})
    with pytest.raises(ValueError, match="low, fitted or high"):
        analytics.apply_fit(back, fits["worn"], bound="upper")


def test_failures_scrap_the_lots_they_hit(fab, run2):
    groups, line, rails, _ = run2
    tg = {p.tool_id: p.tool_group for p in line.placements}
    lossy = {k: v.model_copy(update={"scrap_on_failure": 1.0}) for k, v in fab.equipment.items()}
    scenario = Scenario(id="t", horizon_h=24 * 30)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, lossy)
    lost = [e for e in events if e.kind == "lot_scrap"]
    assert lost and all(e.lot_id and e.tool_id and e.value > 0 for e in lost)
    kpis = analytics.compute(events, tg)
    assert kpis.lots_scrapped == len(lost) == sum(g.lots_scrapped or 0 for g in kpis.groups)
    assert kpis.wip_end == kpis.lots_released - kpis.lots_shipped - kpis.lots_scrapped
    plain = analytics.compute(sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment), tg)
    assert plain.lots_scrapped is None and "lots_scrapped" not in plain.model_dump_json()
    with pytest.raises(ValueError):
        EquipmentType(id="X", name="X", footprint_m=(1, 1), scrap_on_failure=1.5)
