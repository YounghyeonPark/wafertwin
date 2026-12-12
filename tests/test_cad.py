"""DXF floor plans (M1): write a layout as CAD blocks, read it back; a drawing in
another style (metres, vendor block names, doors, a turned tool)."""

from pathlib import Path

import pytest

ezdxf = pytest.importorskip("ezdxf")

from wafertwin import amhs, capacity, ingest, layout, sim  # noqa: E402
from wafertwin.core import Scenario  # noqa: E402
from wafertwin.ingest.cad import DxfLayers, read_dxf, write_dxf  # noqa: E402

FABSPEC = Path(__file__).parent.parent / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def plant():
    fab = ingest.load(FABSPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    return fab, groups, layout.generate(groups, fab.site, equipment=fab.equipment)


def test_a_written_layout_reads_back_exactly(plant, tmp_path):
    fab, groups, line = plant
    named = line.model_copy(deep=True)
    named.placements[0].tool_id = "DIFF-A"  # the ID attribute carries the drawing's tool names
    write_dxf(named, fab.equipment, tmp_path / "fab.dxf", site=fab.site)
    plan = read_dxf(tmp_path / "fab.dxf", equipment=fab.equipment, site_id=fab.site.id)
    assert plan.issues == []
    assert plan.metres_per_unit == 0.001
    assert plan.site == fab.site
    assert [(g.id, g.count) for g in plan.tool_groups] == [(g.id, g.count) for g in groups]
    assert plan.layout.bays == line.bays
    assert plan.layout.placements == named.placements

    scenario = Scenario(id="t", horizon_h=48)
    run = [
        sim.run(fab.products, fab.routes, tgs, lay, scenario, amhs.build_loop(lay), fab.equipment)
        for tgs, lay in ((plan.tool_groups, plan.layout), (groups, named))
    ]
    assert run[0] == run[1]


def test_a_drawing_in_another_style(plant, tmp_path):
    fab, _, _ = plant
    doc = ezdxf.new("R2010")
    doc.units = ezdxf.units.M
    msp = doc.modelspace()
    litho = doc.blocks.new("ASML_NXT")  # vendor name; base point at the centre
    litho.add_lwpolyline([(-2, -2.5), (2, -2.5), (2, 2.5), (-2, 2.5)], close=True)
    litho.add_attdef("TAG", (0, 0))
    etch = doc.blocks.new("ETCHER")  # drawn 3 x 3.5 m: footprint is 2.5 x 3.5
    etch.add_lwpolyline([(0, 0), (3, 0), (3, 3.5), (0, 3.5)], close=True)
    door = doc.blocks.new("DOOR")
    door.add_line((0, 0), (1, 0))
    msp.add_lwpolyline([(-5, -5), (40, -5), (40, 30), (-5, 30)], close=True, dxfattribs={"layer": "Wall"})
    msp.add_lwpolyline([(0, 0), (6, 0), (6, 12), (0, 12)], close=True, dxfattribs={"layer": "BAY"})
    msp.add_lwpolyline([(9, 0), (15, 0), (15, 12), (9, 12)], close=True, dxfattribs={"layer": "BAY"})
    msp.add_blockref("ASML_NXT", (3, 4), dxfattribs={"rotation": 90}).add_auto_attribs({"TAG": "PH-1"})
    msp.add_blockref("ASML_NXT", (3, 9), dxfattribs={"rotation": 45})
    msp.add_blockref("ETCHER", (9, 1))
    msp.add_blockref("ETCHER", (20, 1))  # in no bay
    msp.add_blockref("DOOR", (40, 10))
    doc.saveas(tmp_path / "plan.dxf")

    plan = read_dxf(
        tmp_path / "plan.dxf",
        equipment=fab.equipment,
        blocks={"ASML_NXT": "LITHO", "ETCHER": "ETCH"},
        layers=DxfLayers(wall="WALL"),  # layer names compare without case
    )
    assert (plan.site.cleanroom_width_m, plan.site.cleanroom_length_m, plan.metres_per_unit) == (45, 35, 1)
    assert [(g.id, g.count) for g in plan.tool_groups] == [("LITHO", 2), ("ETCH", 2)]
    got = {(p.tool_id, p.bay, p.x_m, p.y_m, p.rotation_deg) for p in plan.layout.placements}
    assert got == {
        ("PH-1", "bay-LITHO", 3.0, 4.0, 90.0),
        ("LITHO-02", "bay-LITHO", 3.0, 9.0, 45.0),
        ("ETCH-01", "bay-ETCH", 10.5, 2.75, 0.0),
        ("ETCH-02", "bay-ETCH", 21.5, 2.75, 0.0),
    }
    assert plan.issues == [
        "block DOOR (1 inserts) is no equipment type; skipped",
        "ETCH-01: drawn 3 x 3.5 m, footprint 2.5 x 3.5 m",
        "ETCH-02: drawn 3 x 3.5 m, footprint 2.5 x 3.5 m",
        "ETCH-02 at x 21.5 m, y 2.75 m is in no bay",
    ]


def test_units_and_missing_parts(tmp_path):
    doc = ezdxf.new("R2010")
    doc.header["$INSUNITS"] = 0
    doc.blocks.new("WET").add_lwpolyline([(0, 0), (2000, 0), (2000, 5000), (0, 5000)], close=True)
    doc.modelspace().add_blockref("WET", (0, 0))
    doc.saveas(tmp_path / "bare.dxf")
    plan = read_dxf(tmp_path / "bare.dxf")
    assert plan.issues[:3] == [
        "the drawing has no units ($INSUNITS); millimetres assumed",
        "no closed polyline on layer WALL; the drawing's extent stands for the cleanroom",
        "no bays found",
    ]
    assert plan.layout.placements[0].x_m == 1.0 and plan.layout.placements[0].y_m == 2.5
    assert read_dxf(tmp_path / "bare.dxf", units_m=0.01).layout.placements[0].x_m == 10.0
    (tmp_path / "broken.dxf").write_text("not a dxf")
    with pytest.raises(ValueError, match="cannot read DXF"):
        read_dxf(tmp_path / "broken.dxf")


def test_rails_and_ports_make_the_amhs(plant, tmp_path):
    fab, groups, line = plant
    base = amhs.add_stocker(amhs.build_loop(line), "STOCKER", -2.0)
    rails, issues = amhs.add_intrabay(base, line, groups, fab.equipment)
    assert issues == []
    write_dxf(line, fab.equipment, tmp_path / "fab.dxf", site=fab.site, amhs=rails)
    plan = read_dxf(tmp_path / "fab.dxf", equipment=fab.equipment, site_id=fab.site.id)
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
    assert any(e.state == "LOAD" for e in run[0])


def test_drawn_rails_ports_and_stockers(tmp_path):
    doc = ezdxf.new("R2010")
    doc.units = ezdxf.units.M
    msp = doc.modelspace()
    wet = doc.blocks.new("WET")  # 2 x 5 m; its load port drawn in the block, on the right side
    wet.add_lwpolyline([(0, 0), (2, 0), (2, 5), (0, 5)], close=True)
    wet.add_point((2, 2.5), dxfattribs={"layer": "PORT"})
    cmp_ = doc.blocks.new("CMP")  # 3 x 2 m, no port in the block
    cmp_.add_lwpolyline([(0, 0), (3, 0), (3, 2), (0, 2)], close=True)
    msp.add_lwpolyline([(0, 0), (6, 0), (6, 10), (0, 10)], close=True, dxfattribs={"layer": "BAY"})
    msp.add_blockref("WET", (0, 1))
    msp.add_blockref("CMP", (0, 7))
    # interbay: a one-way loop in front of the bay; intrabay: two-way up the aisle at x 4
    msp.add_lwpolyline([(-5, -2), (10, -2), (10, -4), (-5, -4)], close=True, dxfattribs={"layer": "RAIL"})
    msp.add_line((4, -2), (4, 9.5), dxfattribs={"layer": "RAIL2"})
    msp.add_point((4, 0), dxfattribs={"layer": "PORT"})  # the bay's port, on the intrabay rail
    msp.add_point((3.2, 8), dxfattribs={"layer": "PORT"})  # 0.2 m beside CMP-01: its load port
    msp.add_point((-5, -1), dxfattribs={"layer": "STOCKER"})
    doc.saveas(tmp_path / "rails.dxf")

    plan = read_dxf(tmp_path / "rails.dxf")
    assert plan.issues == ["no closed polyline on layer WALL; the drawing's extent stands for the cleanroom"]
    g = plan.amhs
    kinds = {n.id: (n.kind, n.tool_id) for n in g.nodes if n.kind != "junction"}
    assert kinds == {
        "tool-WET-01": ("port", "WET-01"),
        "tool-CMP-01": ("port", "CMP-01"),
        "port-bay-1": ("port", None),
        "port-STOCKER": ("stocker", None),
    }
    # bay port -> up the aisle 3.5 m -> 2 m across to WET-01's port at (2, 3.5)
    assert amhs.shortest_path_m(g, "port-bay-1", "tool-WET-01") == 3.5 + 2.0
    # the stocker: 1 m spur to the loop, round to x 4, up the aisle, across to CMP's port at (3.2, 8)
    assert amhs.shortest_path_m(g, "port-STOCKER", "tool-CMP-01") == 1.0 + 9.0 + 10.0 + 0.8

    # a second port for a tool is reported
    msp.add_point((2.1, 4), dxfattribs={"layer": "PORT"})
    doc.saveas(tmp_path / "rails.dxf")
    assert "amhs: port tool-WET-01 is given twice" in read_dxf(tmp_path / "rails.dxf").issues
