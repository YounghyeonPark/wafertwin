"""Dump reference fixtures for the Rust parity tests (ADR 0004).

The Python packages are the reference implementation during migration. This
writes what they compute into each crate's ``tests/fixtures/``, so the Rust
crates can be checked against them without Python installed:

    FABTWIN_ENGINE=0 python examples/minifab/run.py  # writes out/ with the reference
    python scripts/parity/dump_fixtures.py  # writes crates/*/tests/fixtures/

Values that go through libm (log, exp, pow, sin, cos) can differ in the last
bit between platforms, so CI regenerates the fixtures on the runner before
``cargo test``. The committed copies were made on the developer's machine.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import random
import struct
import sys
import zlib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).parents[2]
os.environ["FABTWIN_ENGINE"] = "0"  # fixtures come from the Python reference, never the engine (ADR 0005)
for src in (ROOT / "packages").glob("*/src"):
    sys.path.insert(0, str(src))

from fabtwin import amhs, analytics, capacity, layout, process, sensors, sim  # noqa: E402
from fabtwin.core import EquipmentType, Layout, Scenario, SensorSpec, SimEvent, ToolSetting, models, read_jsonl  # noqa: E402
from fabtwin.equipment import availability, can_fail, sample_ttf_h, sample_ttr_h, tool_rng  # noqa: E402
from fabtwin.ingest import load  # noqa: E402

CRATES = ROOT / "crates"
# Full Python outputs for debugging a mismatch; not committed (target/ is ignored).
DEBUG = ROOT / "target" / "parity"
EVENTS = ROOT / "examples" / "minifab" / "out" / "events.jsonl"
FABSPEC = ROOT / "examples" / "minifab" / "fabspec.json"


def write(crate: str, name: str, text: str) -> None:
    out = CRATES / crate / "tests" / "fixtures"
    out.mkdir(parents=True, exist_ok=True)
    (out / name).write_text(text, encoding="utf-8")


def write_json(crate: str, name: str, obj) -> None:
    write(crate, name, json.dumps(obj, indent=1) + "\n")


def dump(model) -> dict:
    return model.model_dump(mode="json", exclude_none=True)


# ------------------------------------------------------------------ core


def core_fixtures(fab) -> None:
    write_json(
        "fabtwin-core",
        "minifab_inputs.json",
        {
            "products": [dump(p) for p in fab.products],
            "site": dump(fab.site),
            "routes": [dump(r) for r in fab.routes.values()],
            "equipment": [dump(e) for e in fab.equipment.values()],
            "recipes": [dump(r) for r in fab.recipes.values()],
            "tool_settings": [dump(t) for t in fab.tool_settings],
            "scenario_defaults": dump(Scenario(id="s")),
        },
    )
    seen: Counter[str] = Counter()
    sample: list[SimEvent] = []
    for ev in read_jsonl(EVENTS):
        if seen[ev.kind] < 20:
            seen[ev.kind] += 1
            sample.append(ev)
    sample.append(SimEvent(t=0.0, kind="alarm", tool_id="X", sensor_id="s", value=-1.25e-07, source="live"))
    write("fabtwin-core", "events_sample.jsonl", "".join(ev.model_dump_json(exclude_none=True) + "\n" for ev in sample))
    # pydantic's JSON Schemas; spec/schemas/ comes from Rust (`fabtwin schema`) and is checked against these
    write_json("fabtwin-core", "python_schemas.json", {name: python_schema(name) for name in SCHEMA_OBJECTS})


SCHEMA_OBJECTS = [
    "ProductSpec",
    "SiteSpec",
    "Route",
    "EquipmentType",
    "ToolGroup",
    "Layout",
    "AmhsGraph",
    "Scenario",
    "SimEvent",
    "SensorSpec",
    "SensorReading",
    "Recipe",
    "ToolSetting",
]


def python_schema(name: str) -> dict:
    schema = getattr(models, name).model_json_schema()
    schema["$id"] = f"https://fabtwin.dev/schemas/{models.SCHEMA_VERSION}/{name}.json"
    schema["x-fabtwin-schema-version"] = models.SCHEMA_VERSION
    return schema


# --------------------------------------------------------------- numeric

SEEDS = [0, 1, 42, 2**32 - 1, 2**32, 2**40 + 7, zlib.crc32(b"0:ETCH-01:reliability")]
OPS = [
    ("random", ()),
    ("gauss", (0.0, 1.0)),
    ("expovariate", (0.1,)),
    ("gauss", (3.0, 0.5)),
    ("weibullvariate", (2.0, 1.5)),
    ("normalvariate", (0.0, 1.0)),
    ("gauss", (0.0, 2.0)),
    ("lognormvariate", (0.2, 0.4)),
]


# keys sorted: serde_json's Value keeps maps sorted (struct fields keep their own order)
JSON_VALUES = [
    {"a": 1, "b": [1.0, 2.5, 6.2e-05, 1e16, -0.0, 123456.789], "c": None, "d": True, "e": False},
    {
        "empty": [],
        "nested": {"x": {}, "y": [[], [{}]]},
        "s": 'tab\tnl\ncr\rq"bs\\ é ü 日本 \U0001f600 \x01\x1f\x7f /',
    },
    [],
    {},
    [1, -2, 3.0, "x", None, [True, [False]]],
    "plain",
    0.1,
]


def numeric_fixtures() -> None:
    gen = random.Random(1234)
    streams = []
    for seed in SEEDS:
        rng = random.Random(seed)
        first = [rng.random() for _ in range(20)]
        ops = []
        for _ in range(25):
            for name, args in OPS:
                ops.append([name, list(args), getattr(rng, name)(*args)])
        streams.append({"seed": seed, "random": first, "ops": ops})

    gamma_x = [1 + 1 / k for k in (0.3, 0.5, 0.8, 1.0, 1.2, 1.5, 2.0, 3.0, 5.0, 10.0)]
    gamma_x += [i / 7 for i in range(1, 300)] + [150.25, 171.5, 1e-25, 23.0, 24.0, 0.5]
    round_x = [0.0625, 0.125, 2.675, 1.0005, 0.0005, -0.0625, 123.4565, 0.8499999, 0.85, 1e-10, 2.5, 3.5, -2.5, 0.0]
    round_x += [gen.uniform(-5, 5) for _ in range(300)] + [gen.random() / 3 for _ in range(300)]
    sums = [
        [0.1] * 10,
        [1e16, 1.0, -1e16],
        [1e100, 1.0, -1e100, 1e-3],
        [gen.uniform(0, 400) for _ in range(57)],
        [gen.uniform(-1e6, 1e6) for _ in range(200)],
        [],
        [-0.0],
    ]
    repr_x = [0.0, -0.0, 1.0, 600.0, -2.5, 0.1, 1e-4, 1e-5, 6.2e-05, 1e15, 1e16, 1.5e16, 123456789012345.6]
    repr_x += [1e-300, 5e-324, 1.7976931348623157e308, 760000.0, -0.000123, math.inf, -math.inf, math.nan]
    repr_x += [round(gen.uniform(-1e4, 1e4), n) for n in (0, 3, 6) for _ in range(100)]
    repr_x += [gen.random() * 10.0**e for e in range(-8, 18) for _ in range(4)]
    crc_inputs = ["", "a", "0:ETCH-01:reliability", "7:LITHO-02:sensor:rf_power", "é"]
    write_json(
        "fabtwin-numeric",
        "python.json",
        {
            "streams": streams,
            "gamma": [[x, math.gamma(x)] for x in gamma_x],
            "round": [[x, n, round(x, n)] for x in round_x for n in (0, 1, 2, 3, 4)],
            "sum": [[xs, sum(xs)] for xs in sums],
            "crc32": [[s, zlib.crc32(s.encode())] for s in crc_inputs],
            # floats as bit patterns: JSON has no inf/nan
            "json": [
                [v, json.dumps(v), json.dumps(v, separators=(",", ":")), json.dumps(v, indent=2)] for v in JSON_VALUES
            ],
            "repr": [[struct.unpack("<Q", struct.pack("<d", x))[0], repr(x)] for x in repr_x],
        },
    )


# ------------------------------------------------------------- equipment


def equipment_variants(fab) -> list[EquipmentType]:
    base = next(e for e in fab.equipment.values() if can_fail(e))
    out = list(fab.equipment.values())
    for i, upd in enumerate(
        [
            {"failure_dist": "weibull", "weibull_shape": 2.3},
            {"failure_dist": "weibull", "weibull_shape": 0.7, "repair_dist": "exponential"},
            {"repair_dist": "fixed"},
            {"repair_cv": 0.0},
            {"mtbf_h": None},
        ]
    ):
        out.append(base.model_copy(update={"id": f"VARIANT-{i}", **upd}))
    return out


def equipment_fixtures(fab) -> None:
    cases = []
    for eq in equipment_variants(fab):
        for seed in (0, 7):
            for tool in (f"{eq.id}-01", f"{eq.id}-02"):
                draws = []
                if can_fail(eq):
                    rng = tool_rng(seed, tool, "reliability")
                    draws = [[sample_ttf_h(eq, rng), sample_ttr_h(eq, rng)] for _ in range(30)]
                cases.append({"equipment": dump(eq), "seed": seed, "tool": tool, "draws": draws})
    availabilities = [[eq.id, availability(eq), can_fail(eq)] for eq in equipment_variants(fab)]
    write_json("fabtwin-equipment", "python.json", {"cases": cases, "availability": availabilities})


# --------------------------------------------------------------- process


def process_fixtures(fab) -> None:
    write_json(
        "fabtwin-process",
        "python.json",
        [
            {
                "route": r.id,
                "tool_groups_used": process.tool_groups_used(r),
                "reentrancy": list(process.reentrancy(r).items()),
                "raw_process_time_min": process.raw_process_time_min(r),
            }
            for r in fab.routes.values()
        ],
    )


# -------------------------------------------------------------- capacity


def capacity_fixtures(fab) -> None:
    plans = []
    for target in (0.85, 0.6, 1.0, 0.33, 0.05):
        groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=target)
        plans.append({"target": target, "groups": [dump(g) for g in groups]})
    write_json("fabtwin-capacity", "python.json", plans)


# ------------------------------------------------------------- amhs, sim


def minifab_line(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    return groups, layout.generate(groups, fab.site, equipment=fab.equipment)


def amhs_fixtures(fab) -> None:
    _, line = minifab_line(fab)
    graph = amhs.build_loop(line)
    bays = [b.id for b in line.bays]
    travel = [[a, b, amhs.travel_time_min(graph, a, b)] for a in bays for b in bays]
    empty = Layout(id="empty", site_id="s", bays=[], placements=[])
    write_json(
        "fabtwin-amhs",
        "python.json",
        {
            "layout": dump(line),
            "graph": dump(graph),
            "graph_fast": dump(amhs.build_loop(line, speed_m_s=5.5, vehicles=3)),
            "empty_graph": dump(amhs.build_loop(empty, speed_m_s=5.5, vehicles=3)),
            "travel": travel,
        },
    )


def events_jsonl(events) -> str:
    return "".join(e.model_dump_json(exclude_none=True) + "\n" for e in events)


SIM_RUNS = [
    # name, scenario fields, dispatch rule override, layout ("minifab" or "empty"), use AMHS graph
    ("minifab-14d", {"horizon_h": 24 * 14, "seed": 0}, None, "minifab", True),
    ("seed7-10d", {"horizon_h": 24 * 10, "seed": 7}, None, "minifab", True),
    ("seed3-10d", {"horizon_h": 24 * 10, "seed": 3}, None, "minifab", True),
    ("no-failures-6d", {"horizon_h": 24 * 6, "failures": False}, None, "minifab", True),
    ("lifo-5d", {"horizon_h": 24 * 5, "seed": 1}, "lifo", "minifab", True),
    ("fixed-transport-5d", {"horizon_h": 24 * 5, "transport_min": 2.5, "max_batch_wait_min": 0}, None, "minifab", True),
    ("no-amhs-5d", {"horizon_h": 24 * 5, "seed": 2, "max_batch_wait_min": 240}, None, "minifab", False),
    ("no-layout-3d", {"horizon_h": 24 * 3, "seed": 4}, None, "empty", False),
]


def sim_fixtures(fab) -> None:
    groups, line = minifab_line(fab)
    graph = amhs.build_loop(line)
    empty = Layout(id="empty", site_id="s", bays=[], placements=[])
    DEBUG.mkdir(parents=True, exist_ok=True)
    runs = []
    for name, fields, rule, lay, use_amhs in SIM_RUNS:
        scenario = Scenario(id=name, **fields)
        gs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups] if rule else groups
        events = sim.run(
            fab.products, fab.routes, gs, line if lay == "minifab" else empty, scenario,
            graph if use_amhs else None, fab.equipment,
        )  # fmt: skip
        text = events_jsonl(events)
        (DEBUG / f"sim-{name}.jsonl").write_text(text, encoding="utf-8")
        runs.append(
            {
                "name": name,
                "scenario": dump(scenario),
                "dispatch_rule": rule,
                "layout": lay,
                "amhs": use_amhs,
                "events": len(events),
                "kinds": dict(Counter(e.kind for e in events)),
                "sha256": hashlib.sha256(text.encode()).hexdigest(),
            }
        )
    write_json(
        "fabtwin-sim",
        "python.json",
        {"groups": [dump(g) for g in groups], "layout": dump(line), "amhs": dump(graph), "runs": runs},
    )


# ---------------------------------------------------------------- sensors

# Extra tool settings on top of the fab spec's ("extra" context).
EXTRA_SETTINGS = [
    ToolSetting(tool_id="CVD-01", from_h=50, offsets={"heater_temp": -3.0}, gains={"rf_power": 1.01}),
    ToolSetting(tool_id="CVD-01", from_h=0, offsets={"chamber_pressure": 0.02}),
    ToolSetting(tool_id="LITHO-01", from_h=120.25, gains={"laser_energy": 0.97}),
]


def custom_equipment(fab) -> dict[str, EquipmentType]:
    """Sensor overrides: own period, no dynamics, no noise, an added sensor, a type without a template."""
    eq = dict(fab.equipment)
    etch = eq["ETCH"]
    rf = next(s for s in sensors.sensors_for(etch) if s.id == "rf_forward")
    eq["ETCH"] = etch.model_copy(
        update={
            "sensors": [
                rf.model_copy(update={"period_min": 2.5, "time_constant_min": 0.0, "noise_std": 0.0}),
                SensorSpec(id="extra", name="Extra", unit="u", level={"PROD": 3.0}, noise_std=0.1, low_limit=2.0,
                           drift_to_failure=-2.0, drift_states=["PROD"], time_constant_min=1.5, tool_gain_std=0.01),
            ]
        }
    )  # fmt: skip
    eq["LITHO"] = eq["LITHO"].model_copy(update={"sensor_template": None, "degradation_window_h": 0.0})
    return eq


TRACE = {"start_min": 5760.0, "end_min": 6120.0}  # the example's 6-hour window
SENSOR_RUNS = [
    # name, sim run, sampling, context ("full", "none", "extra"), equipment ("spec", "custom")
    ("minifab-5min", "minifab-14d", {"period_min": 5.0, "seed": 0}, "full", "spec"),
    ("minifab-trace", "minifab-14d", {"period_min": 0.1, "seed": 0, **TRACE}, "full", "spec"),
    ("seed7-plain", "seed7-10d", {"period_min": 10.0, "seed": 7}, "none", "spec"),
    ("seed3-window", "seed3-10d", {"period_min": 7.0, "seed": 3, "start_min": 1000.5, "end_min": 9e3}, "extra", "spec"),
    ("no-failures-fast", "no-failures-6d", {"period_min": 0.2, "seed": 1, "end_min": 720.0}, "full", "spec"),
    ("lifo-custom", "lifo-5d", {"period_min": 3.0, "seed": 5}, "full", "custom"),
]


def sensors_fixtures(fab) -> None:
    groups, line = minifab_line(fab)
    graph = amhs.build_loop(line)
    runs = {r[0]: r for r in SIM_RUNS}
    equipment = {"spec": fab.equipment, "custom": custom_equipment(fab)}
    contexts = {
        "full": sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings),
        "none": sensors.Context(),
        "extra": sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings + EXTRA_SETTINGS),
    }
    out = []
    for name, sim_name, sampling, ctx, eq in SENSOR_RUNS:
        _, fields, rule, lay, use_amhs = runs[sim_name]
        assert lay == "minifab" and use_amhs
        gs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups] if rule else groups
        events = sim.run(fab.products, fab.routes, gs, line, Scenario(id=sim_name, **fields), graph, fab.equipment)
        tools = sensors.tool_equipment(line, gs, equipment[eq])
        path = DEBUG / f"sensors-{name}.csv"
        n, alarms = sensors.write_csv(events, tools, path, ctx=contexts[ctx], **sampling)
        alarm_text = events_jsonl(alarms)
        (DEBUG / f"sensors-{name}-alarms.jsonl").write_text(alarm_text, encoding="utf-8")
        out.append(
            {
                "name": name,
                "sim_run": sim_name,
                "sampling": sampling,
                "context": ctx,
                "equipment": eq,
                "rows": n,
                "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                "alarms": len(alarms),
                "alarms_sha256": hashlib.sha256(alarm_text.encode()).hexdigest(),
            }
        )
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    write_json(
        "fabtwin-sensors",
        "python.json",
        {
            "templates": {k: [dump(s) for s in v] for k, v in sensors.TEMPLATES.items()},
            "custom_equipment": {k: dump(v) for k, v in equipment["custom"].items()},
            "extra_settings": [dump(s) for s in EXTRA_SETTINGS],
            "groups": [dump(g) for g in groups],
            "layout": dump(line),
            "amhs": dump(graph),
            "sim_runs": {r[0]: {"scenario": dump(Scenario(id=r[0], **r[1])), "dispatch_rule": r[2]} for r in SIM_RUNS},
            "tools": {k: v.id for k, v in tools.items()},
            "catalog": {str(seed): sensors.sensor_catalog(tools, seed) for seed in (0, 1, 42)},
            "check_full": sensors.check(contexts["full"], fab.equipment, tools),
            "runs": out,
        },
    )


# -------------------------------------------------------------- analytics

# Corner cases: a repair without a failure, a lot shipped twice, one shipped
# without a release, a track-in without a queue, a state of None-free tools only.
ODD_EVENTS = [
    SimEvent(t=0.0, kind="tool_state", tool_id="A-1", state="IDLE"),
    SimEvent(t=0.0, kind="tool_state", tool_id="B-x-2", state="IDLE"),
    SimEvent(t=0.0, kind="lot_release", lot_id="L1"),
    SimEvent(t=1.5, kind="repair", tool_id="A-1"),
    SimEvent(t=2.0, kind="queue", lot_id="L1", step_id="S1"),
    SimEvent(t=2.25, kind="track_in", lot_id="L1", step_id="S1", tool_id="A-1"),
    SimEvent(t=2.25, kind="tool_state", tool_id="A-1", state="PROD"),
    SimEvent(t=3.0, kind="track_in", lot_id="L2", step_id="S1", tool_id="B-x-2"),
    SimEvent(t=4.0, kind="failure", tool_id="A-1"),
    SimEvent(t=4.0, kind="tool_state", tool_id="A-1", state="DOWN"),
    SimEvent(t=4.5, kind="alarm", tool_id="B-x-2", sensor_id="s", value=1.0),
    SimEvent(t=7.75, kind="repair", tool_id="A-1"),
    SimEvent(t=7.75, kind="tool_state", tool_id="A-1", state="IDLE"),
    SimEvent(t=8.0, kind="lot_ship", lot_id="L1"),
    SimEvent(t=9.0, kind="lot_ship", lot_id="L9"),
    SimEvent(t=10.0, kind="lot_ship", lot_id="L1"),
    SimEvent(t=12.0, kind="tool_state", tool_id="B-x-2", state="PROD"),
]


def analytics_fixtures(fab) -> None:
    groups, line = minifab_line(fab)
    graph = amhs.build_loop(line)
    empty = Layout(id="empty", site_id="s", bays=[], placements=[])
    tool_group = {p.tool_id: p.tool_group for p in line.placements}
    cases = []
    for name, fields, rule, lay, use_amhs in SIM_RUNS:
        gs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups] if rule else groups
        lay_ = line if lay == "minifab" else empty
        events = sim.run(
            fab.products, fab.routes, gs, lay_, Scenario(id=name, **fields), graph if use_amhs else None, fab.equipment
        )
        mapping = {p.tool_id: p.tool_group for p in lay_.placements}
        cases.append({"name": name, "sim_run": name, "mapping": "layout", "kpis": analytics.compute(events, mapping)})
        if name == "minifab-14d":  # run.py: sensor alarms merged in, sorted stably by time
            tools = sensors.tool_equipment(line, groups, fab.equipment)
            ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
            alarms: list[SimEvent] = []
            for _ in sensors.iter_readings(events, tools, period_min=5.0, seed=0, alarms=alarms, ctx=ctx):
                pass
            merged = sorted(events + alarms, key=lambda e: e.t)
            kpis = analytics.compute(merged, tool_group)
            cases.append(
                {"name": "minifab-14d-alarms", "sim_run": name, "mapping": "layout", "alarms": True, "kpis": kpis}
            )
        if name == "seed7-10d":
            cases.append({"name": "seed7-by-id", "sim_run": name, "mapping": "id", "kpis": analytics.compute(events)})
    cases.append({"name": "empty", "events": [], "mapping": "id", "kpis": analytics.compute([])})
    odd = [dump(e) for e in ODD_EVENTS]
    cases.append({"name": "odd", "events": odd, "mapping": "id", "kpis": analytics.compute(ODD_EVENTS)})
    odd_map = {"A-1": "GA", "B-x-2": "GB"}
    cases.append(
        {"name": "odd-mapped", "events": odd, "mapping": odd_map, "kpis": analytics.compute(ODD_EVENTS, odd_map)}
    )
    for c in cases:
        c["kpis"] = c["kpis"].model_dump_json(indent=2)  # the exact text of kpis.json
    write_json(
        "fabtwin-analytics",
        "python.json",
        {
            "groups": [dump(g) for g in groups],
            "layout": dump(line),
            "amhs": dump(graph),
            "sim_runs": {
                r[0]: {"scenario": dump(Scenario(id=r[0], **r[1])), "dispatch_rule": r[2], "layout": r[3], "amhs": r[4]}
                for r in SIM_RUNS
            },
            "cases": cases,
        },
    )


# ---------------------------------------------------------- layout, viewer


def layout_inputs(fab) -> dict:
    """Named (tool groups, site, equipment) inputs of the layout cases."""
    groups, _ = minifab_line(fab)
    low = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.5)
    odd = [
        groups[1].model_copy(update={"id": "LITHO-A", "count": 3}),  # group id differs from its type
        groups[0].model_copy(update={"count": 1}),
        groups[2].model_copy(update={"id": "MYSTERY", "equipment_type": "UNKNOWN", "count": 5}),
        groups[3].model_copy(update={"count": 7}),
    ]
    tight = fab.site.model_copy(update={"cleanroom_width_m": 30.0, "cleanroom_length_m": 7.5})
    wide = fab.site.model_copy(update={"bay_width_m": 6.25, "aisle_width_m": 2.5})
    return {
        "minifab": (groups, fab.site, "spec"),
        "minifab-no-equipment": (groups, fab.site, None),
        "plan-0.5": (low, fab.site, "spec"),
        "odd": (odd, fab.site, "spec"),
        "tight": (groups, tight, "spec"),
        "odd-wide": (odd, wide, "spec"),
        "empty": ([], fab.site, "spec"),
    }


def usd_equipment(fab) -> dict[str, EquipmentType]:
    """An asset reference, own sensors with and without limits."""
    eq = dict(fab.equipment)
    eq["ETCH"] = eq["ETCH"].model_copy(update={"usd_asset": "./assets/etch.usd"})
    eq["CMP"] = eq["CMP"].model_copy(
        update={
            "sensors": [
                SensorSpec(id="pad wear", name="Pad wear", unit="um", level={"PROD": 1.0}, low_limit=0.25),
                SensorSpec(id="9th", name="Ninth", unit="-", level={"IDLE": 0.0}),
            ]
        }
    )
    return eq


def layout_fixtures(fab) -> None:
    inputs = layout_inputs(fab)
    equipment = {"spec": fab.equipment, "usd": usd_equipment(fab)}
    layouts = {}
    for name, (groups, site, eq) in inputs.items():
        line = layout.generate(groups, site, equipment=equipment[eq] if eq else None)
        layouts[name] = line
    usd_cases = [
        # name, layout, equipment, amhs, sensors_for
        ("minifab-full", "minifab", "spec", True, True),
        ("minifab-own-sensors", "minifab", "spec", False, False),
        ("odd-full", "odd", "usd", True, True),
        ("usd-own-sensors", "minifab", "usd", True, False),
        ("bare", "minifab", None, False, False),
        ("empty", "empty", "spec", True, True),
    ]
    usd = []
    tmp = DEBUG / "usd"
    for name, lay, eq, use_amhs, with_templates in usd_cases:
        line = layouts[lay]
        path = layout.export_usda(
            line, tmp / f"{name}.usda", equipment[eq] if eq else None, amhs.build_loop(line) if use_amhs else None,
            sensors_of=sensors.sensors_for if with_templates else None,
        )  # fmt: skip
        text = "\n".join(path.read_text(encoding="utf-8").splitlines()) + "\n"  # undo write_text's CRLF
        (DEBUG / f"usd-{name}.usda").write_bytes(text.encode())
        usd.append(
            {
                "name": name,
                "layout": lay,
                "equipment": eq,
                "amhs": use_amhs,
                "templates": with_templates,
                "sha256": hashlib.sha256(text.encode()).hexdigest(),
            }
        )
    write_json(
        "fabtwin-layout",
        "python.json",
        {
            "inputs": {
                k: {"groups": [dump(g) for g in g_], "site": dump(s), "equipment": e}
                for k, (g_, s, e) in inputs.items()
            },
            "usd_equipment": {k: dump(v) for k, v in equipment["usd"].items()},
            "layouts": {k: dump(v) for k, v in layouts.items()},
            "usd": usd,
        },
    )


SCENE_CASES = [
    # name, sim run, equipment, use the AMHS graph in the scene
    ("minifab-14d", "minifab-14d", True, True),
    ("no-amhs-5d", "no-amhs-5d", True, False),
    ("no-layout-3d", "no-layout-3d", False, False),
    ("lifo-5d", "lifo-5d", False, True),
]


def viewer_fixtures(fab) -> None:
    from fabtwin.viewer import WebViewer

    groups, line = minifab_line(fab)
    graph = amhs.build_loop(line)
    empty = Layout(id="empty", site_id="s", bays=[], placements=[])
    runs = {r[0]: r for r in SIM_RUNS}
    cases = []
    for name, sim_name, with_eq, with_amhs in SCENE_CASES:
        _, fields, rule, lay, use_amhs = runs[sim_name]
        gs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups] if rule else groups
        lay_ = line if lay == "minifab" else empty
        events = sim.run(
            fab.products, fab.routes, gs, lay_, Scenario(id=sim_name, **fields), graph if use_amhs else None,
            fab.equipment,
        )  # fmt: skip
        out = DEBUG / f"scene-{name}"
        path = WebViewer().export(lay_, events, out, fab.equipment if with_eq else None, graph if with_amhs else None)
        data = path.read_bytes()
        (DEBUG / f"scene-{name}.json").write_bytes(data)
        cases.append(
            {"name": name, "sim_run": sim_name, "equipment": with_eq, "amhs": with_amhs, "bytes": len(data),
             "sha256": hashlib.sha256(data).hexdigest()}
        )  # fmt: skip
    write_json(
        "fabtwin-viewer",
        "python.json",
        {
            "groups": [dump(g) for g in groups],
            "layout": dump(line),
            "amhs": dump(graph),
            "sim_runs": {
                r[0]: {"scenario": dump(Scenario(id=r[0], **r[1])), "dispatch_rule": r[2], "layout": r[3], "amhs": r[4]}
                for r in SIM_RUNS
            },
            "cases": cases,
        },
    )


def main() -> int:
    if not EVENTS.exists():
        print(f"{EVENTS} is missing: run examples/minifab/run.py first")
        return 1
    fab = load(FABSPEC)
    core_fixtures(fab)
    numeric_fixtures()
    equipment_fixtures(fab)
    process_fixtures(fab)
    capacity_fixtures(fab)
    amhs_fixtures(fab)
    sim_fixtures(fab)
    sensors_fixtures(fab)
    analytics_fixtures(fab)
    layout_fixtures(fab)
    viewer_fixtures(fab)
    print(f"wrote fixtures under {CRATES}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
