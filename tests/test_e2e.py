import importlib.util
from pathlib import Path

import pytest

from wafertwin import amhs, analytics, capacity, ingest, layout, sim
from wafertwin.core import Scenario, SimEvent, registry

ROOT = Path(__file__).parents[1]
SPEC = ROOT / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def fab():
    return ingest.load(SPEC)


def test_capacity_respects_target(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    assert {g.id for g in groups} == {s.tool_group for s in fab.routes["R1"].steps}
    assert all(g.utilization_planned <= 0.85 for g in groups)


def test_layout_places_every_tool(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    assert len(line.placements) == sum(g.count for g in groups)
    assert len({p.tool_id for p in line.placements}) == len(line.placements)


def test_amhs_loop_is_connected(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    g = amhs.build_loop(line)
    bays = [b.id for b in line.bays]
    for a in bays:
        for b in bays:
            assert amhs.travel_time_min(g, a, b) < float("inf")


def test_sim_conserves_lots_and_ships(fab):
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    events = sim.run(
        fab.products,
        fab.routes,
        groups,
        line,
        Scenario(id="t", horizon_h=24 * 10),
        amhs.build_loop(line),
        fab.equipment,
    )
    assert all(isinstance(e, SimEvent) for e in events)
    k = analytics.compute(events, {p.tool_id: p.tool_group for p in line.placements})
    assert k.lots_shipped > 0
    assert k.lots_released == k.lots_shipped + k.wip_end
    assert all(0 <= g.utilization <= 1 for g in k.groups)
    assert [e.t for e in events] == sorted(e.t for e in events)


def test_dispatcher_plugins_registered():
    assert {"fifo", "lifo"} <= set(registry.names("dispatchers"))


def test_example_writes_outputs(tmp_path):
    spec = importlib.util.spec_from_file_location("run", ROOT / "examples" / "minifab" / "run.py")
    run = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(run)
    run.main(out=tmp_path, horizon_h=48)
    for name in ("layout.json", "kpis.json", "events.jsonl", "fab.usda", "scene.json", "sensors.csv"):
        assert (tmp_path / name).stat().st_size > 0
    assert (tmp_path / "fab.usda").read_text().startswith("#usda 1.0")
