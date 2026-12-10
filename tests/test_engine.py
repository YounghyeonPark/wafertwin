"""fabtwin._engine (the Rust crates, ADR 0005) against the Python reference.

The public functions delegate to the engine (stage 8b), so the reference runs
inside ``engine.reference()``. Skipped unless the engine is installed:
``pip install ./crates/fabtwin-py``.
"""

import json
from pathlib import Path

import pytest
from fabtwin import amhs, analytics, capacity, ingest, layout, sensors, sim
from fabtwin.core import AmhsGraph, Layout, Scenario, SimEvent, ToolGroup
from fabtwin.core.engine import get, reference

engine = pytest.importorskip("fabtwin._engine")

ROOT = Path(__file__).parents[1]
SPEC = ROOT / "examples" / "minifab" / "fabspec.json"


def js(models) -> str:
    """A model, or a list of models, as the engine reads it."""
    if isinstance(models, list):
        return json.dumps([m.model_dump(mode="json", exclude_none=True) for m in models])
    return models.model_dump_json(exclude_none=True)


def jsonl(events) -> str:
    return "".join(e.model_dump_json(exclude_none=True) + "\n" for e in events)


def events_of(text: str) -> list[SimEvent]:
    return [SimEvent.model_validate_json(line) for line in text.splitlines() if line.strip()]


@pytest.fixture(scope="module")
def fab():
    return ingest.load(SPEC)


@pytest.fixture(scope="module")
def world(fab):
    with reference():
        groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
        line = layout.generate(groups, fab.site, equipment=fab.equipment)  # Python's layout, overlaps and all
        return groups, line, amhs.build_loop(line)


def test_load_and_plan_match(fab, world):
    raw = json.loads(engine.load(str(SPEC)))
    assert raw["products"] == [p.model_dump(mode="json", exclude_none=True) for p in fab.products]
    assert raw["routes"] == [r.model_dump(mode="json", exclude_none=True) for r in fab.routes.values()]
    assert [e["id"] for e in raw["equipment"]] == list(fab.equipment)
    assert [r["id"] for r in raw["recipes"]] == list(fab.recipes)
    groups = [ToolGroup.model_validate(g) for g in json.loads(engine.plan(*inputs(fab), 0.85))]
    assert groups == world[0]


def inputs(fab) -> tuple[str, str, str]:
    return js(fab.products), js(list(fab.routes.values())), js(list(fab.equipment.values()))


def test_layout_matches_where_two_rows_fit(fab, world):
    groups, _, _ = world
    # without equipment every tool is 2 x 3 m: two rows fit a 6 m bay, as in Python
    ours = Layout.model_validate_json(engine.generate_layout(js(groups), js(fab.site)))
    with reference():
        assert ours == layout.generate(groups, fab.site)
    # with the real footprints the engine fixes Python's overlaps: one row where two don't fit
    fixed = Layout.model_validate_json(engine.generate_layout(js(groups), js(fab.site), inputs(fab)[2]))
    furnace = [p for p in fixed.placements if p.tool_group == "FURNACE"]
    assert len({p.x_m for p in furnace}) == 1 and len({p.y_m for p in furnace}) == 2
    graph = AmhsGraph.model_validate_json(engine.build_loop(js(world[1])))
    assert graph == world[2]


SCENARIOS = [
    {"horizon_h": 24 * 7, "seed": 0},
    {"horizon_h": 24 * 5, "seed": 3, "max_batch_wait_min": 240},
    {"horizon_h": 24 * 3, "failures": False, "transport_min": 2.5},
]


@pytest.mark.parametrize("fields", SCENARIOS, ids=lambda f: "-".join(f"{k}={v}" for k, v in f.items()))
def test_simulation_matches(fab, world, fields):
    groups, line, rails = world
    scenario = Scenario(id="t", **fields)
    with reference():
        want = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment)
    products, routes, equipment = inputs(fab)
    got = engine.simulate(products, routes, js(groups), js(line), js(scenario), js(rails), equipment)
    assert got == jsonl(want)


@pytest.fixture(scope="module")
def run7(fab, world):
    groups, line, rails = world
    with reference():
        return sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 7), rails, fab.equipment)


@reference()
def test_sensors_kpis_usd_and_scene_match(fab, world, run7, tmp_path):
    from fabtwin.viewer import WebViewer

    groups, line, rails = world
    events = run7
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
    n, alarms = sensors.write_csv(events, tools, tmp_path / "py.csv", period_min=5.0, seed=1, ctx=ctx)
    tools_js = json.dumps({k: v.model_dump(mode="json", exclude_none=True) for k, v in tools.items()})
    m, alarms_js = engine.write_sensors_csv(
        jsonl(events), tools_js, str(tmp_path / "rs.csv"), period_min=5.0, seed=1,
        steps=js(list(fab.steps.values())), recipes=js(list(fab.recipes.values())), settings=js(fab.tool_settings),
    )  # fmt: skip
    assert (m, (tmp_path / "rs.csv").read_bytes()) == (n, (tmp_path / "py.csv").read_bytes())
    assert alarms_js == jsonl(alarms)
    assert json.loads(engine.sensor_catalog(tools_js, 1)) == sensors.sensor_catalog(tools, 1)

    merged = sorted(events + alarms, key=lambda e: e.t)
    mapping = {p.tool_id: p.tool_group for p in line.placements}
    want = analytics.compute(merged, mapping).model_dump_json(indent=2)
    assert engine.kpis(jsonl(merged), json.dumps(mapping)) == want

    equipment = inputs(fab)[2]
    path = layout.export_usda(line, tmp_path / "fab.usda", fab.equipment, rails, sensors_of=sensors.sensors_for)
    assert engine.usda(js(line), equipment, js(rails), templates=True) == path.read_bytes().decode().replace(
        "\r\n", "\n"
    )

    scene = WebViewer().export(line, merged, tmp_path, fab.equipment, rails).read_text(encoding="utf-8")
    assert engine.scene(js(line), jsonl(merged), equipment, js(rails)) == scene


def test_run_writes_the_example(tmp_path):
    lines = engine.run(str(SPEC), str(tmp_path), horizon_h=48.0)
    assert lines[0].startswith("tools: 14 in 8 groups; layout issues: none")
    for name in ("events.jsonl", "sensors.csv", "kpis.json", "fab.usda", "scene.json", "layout.json"):
        assert (tmp_path / name).stat().st_size > 0


def test_bad_input_raises_value_error(fab, world):
    with pytest.raises(ValueError, match="scenario"):
        engine.simulate(*inputs(fab)[:2], js(world[0]), js(world[1]), '{"id": "s", "nope": 1}')
    with pytest.raises(ValueError, match="layout"):
        engine.generate_layout("[]", js(fab.site), "[]", "no-such-solver")
    with pytest.raises(ValueError, match="events line 2"):
        engine.kpis('{"t": 0, "kind": "queue"}\n{"t": 1}\n')


def test_public_functions_use_the_engine(fab, world, run7, tmp_path, monkeypatch):
    """Same results through the public API with the engine as with the reference (stage 8b)."""
    if get() is None:
        pytest.skip("engine switched off (FABTWIN_ENGINE=0)")
    from fabtwin.viewer import WebViewer

    groups, ref_line, _ = world
    assert capacity.plan(fab.products, fab.routes, fab.equipment) == groups
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    assert line != ref_line and not line.issues  # the engine's layout: no overlapping rows
    with reference():
        rails = amhs.build_loop(line)
        events = sim.run(
            fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 3), rails, fab.equipment
        )
    assert amhs.build_loop(line) == rails
    calls, real = [], engine.simulate
    monkeypatch.setattr(engine, "simulate", lambda *a: calls.append(a) or real(*a))
    assert (
        sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 3), rails, fab.equipment)
        == events
    )
    assert len(calls) == 1

    tools = sensors.tool_equipment(line, groups, fab.equipment)
    ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
    window = {"period_min": 1.0, "seed": 2, "ctx": ctx, "start_min": 600.0, "end_min": 900.0}
    got_alarms: list[SimEvent] = []
    got = list(sensors.iter_readings(events, tools, alarms=got_alarms, **window))
    n, alarms = sensors.write_csv(events, tools, tmp_path / "rs.csv", **window)
    with reference():
        want_alarms: list[SimEvent] = []
        want = list(sensors.iter_readings(events, tools, alarms=want_alarms, **window))
        m, ref_alarms = sensors.write_csv(events, tools, tmp_path / "py.csv", **window)
        kpis = analytics.compute(events + alarms)
        catalog = sensors.sensor_catalog(tools, 2)
        WebViewer().export(line, events, tmp_path / "py", fab.equipment, rails)
        layout.export_usda(line, tmp_path / "py.usda", fab.equipment, rails, sensors_of=sensors.sensors_for)
    assert (got, got_alarms) == (want, want_alarms) and len(got) == n == m
    assert ((tmp_path / "rs.csv").read_bytes(), alarms) == ((tmp_path / "py.csv").read_bytes(), ref_alarms)
    assert analytics.compute(events + alarms) == kpis
    assert sensors.sensor_catalog(tools, 2) == catalog
    WebViewer().export(line, events, tmp_path / "rs", fab.equipment, rails)
    assert (tmp_path / "rs" / "scene.json").read_bytes() == (tmp_path / "py" / "scene.json").read_bytes()
    layout.export_usda(line, tmp_path / "rs.usda", fab.equipment, rails, sensors_of=sensors.sensors_for)
    assert (tmp_path / "rs.usda").read_bytes() == (tmp_path / "py.usda").read_bytes()


def test_engine_errors_keep_the_reference_types(fab, world, tmp_path):
    groups, line, _ = world
    with pytest.raises(ValueError, match="target_utilization"):
        capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0)
    with pytest.raises(ValueError, match="period_min"):
        sensors.write_csv([], {}, tmp_path / "s.csv", period_min=0)
    with pytest.raises(KeyError):
        analytics.compute(run_events(fab, world), {"nobody": "X"})


def run_events(fab, world):
    groups, line, rails = world
    return sim.run(fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=12), rails, fab.equipment)
