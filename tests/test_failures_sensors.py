from pathlib import Path

import pytest

from wafertwin import amhs, analytics, capacity, ingest, layout, sensors, sim
from wafertwin.core import EquipmentType, Scenario, SensorSpec

SPEC = Path(__file__).parents[1] / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def world():
    fab = ingest.load(SPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    return fab, groups, line, amhs.build_loop(line)


def _run(world, **kw):
    fab, groups, line, rails = world
    sc = Scenario(id="t", horizon_h=24 * 10, **kw)
    return sim.run(fab.products, fab.routes, groups, line, sc, rails, fab.equipment)


def test_failures_happen_and_can_be_switched_off(world):
    assert any(e.kind == "failure" for e in _run(world))
    assert not any(e.kind in ("failure", "repair") for e in _run(world, failures=False))


def test_simulation_is_reproducible(world):
    a = [(e.t, e.kind, e.tool_id) for e in _run(world, seed=7) if e.kind in ("failure", "repair")]
    b = [(e.t, e.kind, e.tool_id) for e in _run(world, seed=7) if e.kind in ("failure", "repair")]
    c = [(e.t, e.kind, e.tool_id) for e in _run(world, seed=8) if e.kind in ("failure", "repair")]
    assert a == b and a != c


def test_no_work_starts_on_a_down_tool_and_preempted_jobs_finish_after_repair(world):
    events = _run(world, seed=3)
    down: dict[str, float] = {}
    for e in events:
        if e.kind == "failure":
            down[e.tool_id] = e.t
        elif e.kind == "repair":
            down.pop(e.tool_id, None)
        elif e.kind == "track_in":
            assert e.tool_id not in down, f"{e.lot_id} started on {e.tool_id} while it was down"
        elif e.kind == "track_out":
            assert e.tool_id not in down, f"{e.lot_id} finished on {e.tool_id} while it was down"


def test_lots_conserved_with_failures(world):
    fab, groups, line, rails = world
    events = _run(world, seed=1)
    k = analytics.compute(events, {p.tool_id: p.tool_group for p in line.placements})
    assert k.lots_released == k.lots_shipped + k.wip_end
    assert all(0 <= g.availability <= 1 for g in k.groups)
    assert sum(g.failures for g in k.groups) == sum(e.kind == "failure" for e in events)


def test_sensor_readings_follow_state_drift_and_label(world):
    fab, groups, line, rails = world
    events = _run(world, seed=2)
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    alarms = []
    rows = list(sensors.iter_readings(events, tools, period_min=10, seed=2, alarms=alarms))
    horizon = max(e.t for e in events)
    expected = sum(len(sensors.sensors_for(eq)) for eq in tools.values()) * (int(horizon // 10) + 1)
    assert len(rows) == expected

    fail_t = {}
    for e in events:
        if e.kind == "failure":
            fail_t.setdefault(e.tool_id, []).append(e.t)
    # labels: minutes_to_failure points at the next failure of that tool
    for r in rows[:: max(1, len(rows) // 500)]:
        nxt = [t for t in fail_t.get(r.tool_id, []) if t >= r.t]
        assert r.minutes_to_failure == (pytest.approx(nxt[0] - r.t, abs=1e-3) if nxt else None)

    # alarms are mostly failure precursors; tool-to-tool offsets give a few false alarms
    def in_window(a):
        window = tools[a.tool_id].degradation_window_h * 60
        nxt = [t for t in fail_t.get(a.tool_id, []) if t >= a.t]
        return bool(nxt) and nxt[0] - a.t <= window

    assert alarms
    assert sum(map(in_window, alarms)) / len(alarms) >= 0.8


def test_template_merge_and_override():
    eq = EquipmentType(
        id="X",
        name="x",
        footprint_m=(1, 1),
        sensor_template="etch",
        sensors=[SensorSpec(id="rf_forward", name="RF fwd", unit="W", level={"PROD": 2000})],
    )
    specs = {s.id: s for s in sensors.sensors_for(eq)}
    assert specs["rf_forward"].level["PROD"] == 2000
    assert "rf_reflected" in specs
    with pytest.raises(KeyError):
        sensors.sensors_for(eq.model_copy(update={"sensor_template": "nope"}))


def test_usd_carries_sensor_prims(world, tmp_path):
    fab, groups, line, rails = world
    path = layout.export_usda(line, tmp_path / "fab.usda", fab.equipment, rails, sensors_of=sensors.sensors_for)
    text = path.read_text()
    assert 'def Scope "Sensors"' in text
    assert "fab://sensor/ETCH-01/rf_reflected" in text
