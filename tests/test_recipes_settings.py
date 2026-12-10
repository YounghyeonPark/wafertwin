import statistics as st
from pathlib import Path

import pytest

from wafertwin import amhs, capacity, ingest, layout, sensors, sim
from wafertwin.core import EquipmentType, Recipe, RecipePhase, Scenario, SensorSpec, SimEvent, Step, ToolSetting

SPEC = Path(__file__).parents[1] / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def fab_run():
    fab = ingest.load(SPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    events = sim.run(
        fab.products, fab.routes, groups, line, Scenario(id="t", horizon_h=24 * 6, failures=False),
        amhs.build_loop(line), fab.equipment,
    )  # fmt: skip
    tools = sensors.tool_equipment(line, groups, fab.equipment)
    ctx = sensors.Context(steps=fab.steps, recipes=fab.recipes, settings=fab.tool_settings)
    return fab, tools, ctx, events


def _mean(rows, **match):
    vals = [r.value for r in rows if all(getattr(r, k) == v for k, v in match.items())]
    assert vals, f"no readings for {match}"
    return st.mean(vals)


def test_example_spec_is_consistent(fab_run):
    fab, tools, ctx, _ = fab_run
    assert sensors.check(ctx, fab.equipment, tools) == []


def test_recipe_phases_set_sensor_values(fab_run):
    fab, tools, ctx, events = fab_run
    etch = {k: v for k, v in tools.items() if k.startswith("ETCH")}
    rows = list(sensors.iter_readings(events, etch, period_min=0.2, ctx=ctx, end_min=24 * 60))
    poly = _mean(rows, sensor_id="rf_forward", recipe_id="ETCH-POLY", phase="main_etch")
    oxide = _mean(rows, sensor_id="rf_forward", recipe_id="ETCH-OXIDE", phase="main_etch")
    assert poly == pytest.approx(1500, rel=0.05)
    assert oxide == pytest.approx(2200, rel=0.05)
    over = _mean(rows, sensor_id="chamber_pressure", recipe_id="ETCH-POLY", phase="over_etch")
    assert over == pytest.approx(45, abs=2.5)
    assert all(r.recipe_id is None for r in rows if r.state == "IDLE")


def test_tool_setting_applies_from_its_hour(fab_run):
    fab, tools, ctx, events = fab_run
    rows = list(sensors.iter_readings(events, {"ETCH-03": tools["ETCH-03"]}, period_min=0.2, ctx=ctx))
    main = [r for r in rows if r.sensor_id == "rf_forward" and r.phase == "main_etch"]

    def ratio(rs):  # measured / nominal, so the recipe mix does not matter
        return st.mean(r.value for r in rs) / st.mean(r.target for r in rs)

    before = ratio([r for r in main if r.t < 96 * 60])
    after = ratio([r for r in main if r.t >= 96 * 60])
    assert after / before == pytest.approx(1.02, rel=0.005)  # RF generator replaced at hour 96


def test_tools_of_one_type_differ_but_are_reproducible(fab_run):
    fab, tools, ctx, _ = fab_run
    cat = {(r["tool_id"], r["sensor_id"]): r for r in sensors.sensor_catalog(tools, seed=1)}
    assert cat[("ETCH-01", "chamber_pressure")]["tool_offset"] != cat[("ETCH-02", "chamber_pressure")]["tool_offset"]
    assert sensors.sensor_catalog(tools, seed=1) == sensors.sensor_catalog(tools, seed=1)


def _toy():
    eq = EquipmentType(
        id="T", name="toy", footprint_m=(1, 1),
        sensors=[SensorSpec(id="p", name="p", unit="u", level={"IDLE": 0, "PROD": 10}, time_constant_min=5)],
    )  # fmt: skip
    recipe = Recipe(id="R", equipment_type="T", phases=[RecipePhase(name="a", duration=1, setpoints={"p": 100})])
    step = Step(id="S", name="s", tool_group="T", process_time_min=60, recipe_id="R")
    events = [
        SimEvent(t=0, kind="tool_state", tool_id="T-01", state="IDLE"),
        SimEvent(t=10, kind="tool_state", tool_id="T-01", state="PROD"),
        SimEvent(t=10, kind="track_in", tool_id="T-01", lot_id="L", step_id="S"),
        SimEvent(t=70, kind="track_out", tool_id="T-01", lot_id="L", step_id="S"),
        SimEvent(t=70, kind="tool_state", tool_id="T-01", state="IDLE"),
        SimEvent(t=100, kind="tool_state", tool_id="T-01", state="IDLE"),
    ]
    return eq, recipe, step, events


def test_first_order_response():
    eq, recipe, step, events = _toy()
    ctx = sensors.Context(steps={"S": step}, recipes={"R": recipe})
    v = {r.t: r.value for r in sensors.iter_readings(events, {"T-01": eq}, period_min=5, ctx=ctx)}
    assert v[10] < 100 * 0.7  # one sample (5 min = 1 tau) after the setpoint jumped: about 63 %
    assert v[40] == pytest.approx(100, abs=1)  # settled
    assert v[75] > 0  # still falling after the step ended


def test_setting_history():
    eq, recipe, step, events = _toy()
    eq = eq.model_copy(update={"sensors": [eq.sensors[0].model_copy(update={"time_constant_min": 0})]})
    settings = [ToolSetting(tool_id="T-01", from_h=0.5, offsets={"p": 7})]
    ctx = sensors.Context(steps={"S": step}, recipes={"R": recipe}, settings=settings)
    v = {r.t: r.value for r in sensors.iter_readings(events, {"T-01": eq}, period_min=5, ctx=ctx)}
    assert v[25] == 100 and v[30] == 107


def test_check_reports_bad_references():
    eq, recipe, step, _ = _toy()
    bad_step = step.model_copy(update={"recipe_id": "nope"})
    bad_recipe = recipe.model_copy(update={"phases": [RecipePhase(name="a", duration=1, setpoints={"zz": 1})]})
    issues = sensors.check(sensors.Context(steps={"S": bad_step}, recipes={"R": bad_recipe}), {"T": eq}, ["T-01"])
    assert any("unknown recipe" in i for i in issues)
    assert any("no sensor zz" in i for i in issues)
