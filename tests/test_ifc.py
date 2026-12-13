"""IFC models (M1): write a layout as a BIM model, read it back; a model edited
the way other authoring tools write them (type objects only, vendor type
names, other proxies, no cleanroom space, metres)."""

from pathlib import Path

import pytest

ifcopenshell = pytest.importorskip("ifcopenshell")
guid = pytest.importorskip("ifcopenshell.guid")

from wafertwin import amhs, capacity, ingest, layout, sim  # noqa: E402
from wafertwin.core import Scenario  # noqa: E402
from wafertwin.ingest.ifc import read_ifc, write_ifc  # noqa: E402

FABSPEC = Path(__file__).parent.parent / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def plant():
    fab = ingest.load(FABSPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    return fab, groups, layout.generate(groups, fab.site, equipment=fab.equipment)


def test_a_written_model_reads_back_exactly(plant, tmp_path):
    fab, groups, line = plant
    named = line.model_copy(deep=True)
    named.placements[0].tool_id = "DIFF-A"  # Tag carries the model's tool names
    named.placements[1].rotation_deg = 30.0
    write_ifc(named, fab.equipment, tmp_path / "fab.ifc", site=fab.site)
    plan = read_ifc(tmp_path / "fab.ifc", equipment=fab.equipment, site_id=fab.site.id)
    assert plan.issues == []
    assert plan.metres_per_unit == 0.001
    assert plan.site == fab.site
    assert [(g.id, g.count) for g in plan.tool_groups] == [(g.id, g.count) for g in groups]
    assert plan.layout.bays == line.bays
    assert plan.layout.placements == named.placements

    named.placements[1].rotation_deg = line.placements[1].rotation_deg
    write_ifc(named, fab.equipment, tmp_path / "fab.ifc", site=fab.site)
    plan = read_ifc(tmp_path / "fab.ifc", equipment=fab.equipment, site_id=fab.site.id)
    scenario = Scenario(id="t", horizon_h=48)
    run = [
        sim.run(fab.products, fab.routes, tgs, lay, scenario, amhs.build_loop(lay), fab.equipment)
        for tgs, lay in ((plan.tool_groups, plan.layout), (groups, named))
    ]
    assert run[0] == run[1]


def test_a_model_in_another_style(plant, tmp_path):
    fab, _, line = plant
    write_ifc(line, fab.equipment, tmp_path / "fab.ifc", site=fab.site)
    model = ifcopenshell.open(str(tmp_path / "fab.ifc"))
    for t in model.by_type("IfcBuildingElementProxyType"):
        t.Name = f"VENDOR_{t.Name}"  # vendor type names, mapped by `types`
    tools = model.by_type("IfcBuildingElementProxy")
    for t in tools:
        t.ObjectType = None  # the type object names the type
    model.create_entity(  # a column drawn as a proxy, where the first tool stands
        "IfcBuildingElementProxy",
        GlobalId=guid.new(),
        ObjectType="COLUMN",
        ObjectPlacement=tools[0].ObjectPlacement,
        Representation=tools[0].Representation,
    )
    for space in model.by_type("IfcSpace"):
        if space.Name == "CLEANROOM":
            model.remove(space)
    model.by_type("IfcSIUnit")[0].Prefix = None  # the same numbers in metres: 1000 x larger
    model.write(str(tmp_path / "other.ifc"))

    types = {f"VENDOR_{e}": e for e in fab.equipment}
    plan = read_ifc(tmp_path / "other.ifc", equipment=fab.equipment, types=types)
    assert plan.metres_per_unit == 1.0
    assert "type COLUMN (1 elements) is no equipment type; skipped" in plan.issues
    assert "no cleanroom space; the model's extent stands for it" in plan.issues
    assert len(plan.layout.placements) == len(line.placements)
    for got, want in zip(plan.layout.placements, line.placements, strict=True):
        assert (got.tool_id, got.tool_group, got.rotation_deg) == (want.tool_id, want.tool_group, want.rotation_deg)
        assert got.x_m == pytest.approx(1000 * want.x_m) and got.y_m == pytest.approx(1000 * want.y_m)
    # 1000 x the footprints: every tool is reported against the catalogue
    assert sum("footprint" in i for i in plan.issues) == len(line.placements)


def test_spaces_and_unknown_types(tmp_path):
    from wafertwin.core import Bay, EquipmentType, Layout, Placement

    eq = {"X": EquipmentType(id="X", name="x", footprint_m=(2.0, 3.0))}
    lay = Layout(
        id="l",
        site_id="s",
        bays=[Bay(id="bay-X", x_m=0.0, y_m=0.0, width_m=6.0, length_m=10.0)],
        placements=[
            Placement(tool_id="X-01", tool_group="X", bay="bay-X", x_m=1.5, y_m=2.0),
            Placement(tool_id="X-02", tool_group="X", bay="bay-X", x_m=20.0, y_m=2.0),  # in no bay
        ],
        issues=[],
    )
    write_ifc(lay, eq, tmp_path / "x.ifc")
    plan = read_ifc(tmp_path / "x.ifc", equipment={})
    assert "type X is not in the equipment catalogue" not in plan.issues  # not an equipment type at all
    assert any("type X (2 elements) is no equipment type" in i for i in plan.issues)
    plan = read_ifc(tmp_path / "x.ifc")  # without a catalogue every type counts
    assert [(g.id, g.count) for g in plan.tool_groups] == [("X", 2)]
    assert "X-02 at x 20 m, y 2 m is in no bay" in plan.issues
    with pytest.raises(ValueError, match="cannot read IFC"):
        read_ifc(tmp_path / "missing.ifc")


def test_rails_ports_and_stockers_make_the_amhs(plant, tmp_path):
    fab, groups, line = plant
    base = amhs.add_stocker(amhs.build_loop(line), "STOCKER", -2.0)
    rails, issues = amhs.add_intrabay(base, line, groups, fab.equipment)
    assert issues == []
    write_ifc(line, fab.equipment, tmp_path / "fab.ifc", site=fab.site, amhs=rails)
    plan = read_ifc(tmp_path / "fab.ifc", equipment=fab.equipment, site_id=fab.site.id)
    assert plan.issues == []
    ports = sorted(n.id for n in rails.nodes if n.kind != "junction")
    assert sorted(n.id for n in plan.amhs.nodes if n.kind != "junction") == ports
    for a in ports[::3]:
        for b in ports[1::4]:
            assert amhs.shortest_path_m(plan.amhs, a, b) == amhs.shortest_path_m(rails, a, b), (a, b)
    scenario = Scenario(id="t", horizon_h=48)
    run = [
        sim.run(fab.products, fab.routes, tgs, lay, scenario, g, fab.equipment)
        for tgs, lay, g in ((plan.tool_groups, plan.layout, plan.amhs), (groups, line, rails))
    ]
    assert run[0] == run[1]

    # ports without rails are reported; elements without geometry are skipped
    model = ifcopenshell.open(str(tmp_path / "fab.ifc"))
    for el in model.by_type("IfcTransportElement"):
        if el.ObjectType == "RAIL2":
            el.Representation = None
        elif el.ObjectType == "RAIL":
            model.remove(el)
    model.write(str(tmp_path / "ports.ifc"))
    plan = read_ifc(tmp_path / "ports.ifc", equipment=fab.equipment, site_id=fab.site.id)
    assert plan.amhs is None
    assert "ports but no RAIL elements" in plan.issues
    assert any(i.startswith("RAIL2 ") and i.endswith("has no Axis polyline; skipped") for i in plan.issues)
