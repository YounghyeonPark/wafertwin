"""End-to-end: requirements -> capacity -> layout -> AMHS -> simulation (with
breakdowns) -> sensor data -> KPIs -> 3D.

uv run python examples/minifab/run.py          # writes examples/minifab/out/
python -m http.server -d .                     # then open
http://localhost:8000/apps/viewer/?scene=../../examples/minifab/out/scene.json

Outputs: tool_groups.json, layout.json, events.jsonl (incl. failures, repairs,
alarms), sensors.csv, sensors_trace.csv (+ sensor_catalog.json), kpis.json, fab.usda, scene.json.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "python"))  # run from source; the engine must be built (pip install .)

from wafertwin import amhs, analytics, capacity, ingest, layout, sensors, sim  # noqa: E402
from wafertwin.core import Scenario, write_jsonl  # noqa: E402
from wafertwin.viewer import WebViewer  # noqa: E402


def main(
    out: Path = HERE / "out",
    horizon_h: float = 24 * 14,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
) -> analytics.Kpis:
    fab = ingest.load(HERE / "fabspec.json")
    scenario = Scenario(
        id="base", horizon_h=horizon_h, failures=failures, sensor_period_min=sensor_period_min, seed=seed
    )
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    rails = amhs.build_loop(line)
    events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, fab.equipment, fab.recipes)

    out.mkdir(parents=True, exist_ok=True)
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
    for issue in sensors.check(ctx, fab.equipment, tools) + capacity.recipe_time_issues(
        fab.products, fab.routes, fab.recipes
    ):
        print("spec issue:", issue)
    # whole horizon at the scenario period: long-term trends, failures, RUL labels
    n_readings, alarms = sensors.write_csv(
        events, tools, out / "sensors.csv", period_min=scenario.sensor_period_min, seed=scenario.seed, ctx=ctx
    )
    # a 6-hour window at 6-second sampling: recipe phases and transients within each step
    trace_start = min(96 * 60, horizon_h * 60 / 2)
    n_trace, _ = sensors.write_csv(
        events, tools, out / "sensors_trace.csv", period_min=0.1, seed=scenario.seed, ctx=ctx,
        start_min=trace_start, end_min=trace_start + 6 * 60,
    )  # fmt: skip
    (out / "sensor_catalog.json").write_text(json.dumps(sensors.sensor_catalog(tools, scenario.seed), indent=2))
    events = sorted(events + alarms, key=lambda e: e.t)  # stable: alarms after same-time events
    kpis = analytics.compute(
        events,
        {p.tool_id: p.tool_group for p in line.placements},
        due_allowance_min=sim.due_allowances(fab.products, fab.routes),
    )

    (out / "tool_groups.json").write_text(json.dumps([g.model_dump() for g in groups], indent=2))
    (out / "layout.json").write_text(line.model_dump_json(indent=2))
    (out / "kpis.json").write_text(kpis.model_dump_json(indent=2))
    write_jsonl(events, out / "events.jsonl")
    layout.export_usda(line, out / "fab.usda", fab.equipment, rails, sensors_of=sensors.sensors_for)
    WebViewer().export(line, events, out, fab.equipment, rails)

    print(f"tools: {sum(g.count for g in groups)} in {len(groups)} groups; layout issues: {line.issues or 'none'}")
    print(
        f"lots released {kpis.lots_released}, shipped {kpis.lots_shipped}, "
        f"mean cycle time {kpis.mean_cycle_time_h} h, bottleneck {kpis.bottleneck}"
    )
    d = kpis.delivery
    print(
        f"on time {d.lots_on_time} of {d.lots_due} lots due ({d.lots_late_unshipped} unshipped late), "
        f"mean tardiness {d.mean_tardiness_h} h, max lateness {d.max_lateness_h} h"
    )
    if len(d.products) > 1:
        for p in d.products:
            print(
                f"  {p.product}: shipped {p.lots_shipped}, mean cycle time {p.mean_cycle_time_h} h, "
                f"on time {p.lots_on_time} of {p.lots_due}"
            )
    if kpis.reworks is not None or kpis.queue_time_violations is not None:
        print(f"reworks {kpis.reworks or 0}, critical queue time violations {kpis.queue_time_violations or 0}")
    print(f"sensor readings {n_readings:,} (+ {n_trace:,} in the 6 h trace), alarms {len(alarms)}")
    print("  group    tools  util  avail  fails  mttr_h  alarms  queue_min")
    for g in kpis.groups:
        print(
            f"  {g.tool_group:8s} {g.tools:5d}  {g.utilization:.2f}  {g.availability:.2f}  {g.failures:5d}"
            f"  {g.mean_repair_h if g.mean_repair_h is not None else '-':>6}  {g.alarms:6d}  {g.mean_queue_min:9}"
        )
    print(f"wrote {out}")
    return kpis


if __name__ == "__main__":
    main()
