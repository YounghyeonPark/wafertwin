"""Floor-plan images (M1): render a layout to the drawing convention, read it back."""

from pathlib import Path

import pytest

np = pytest.importorskip("numpy")
cv2 = pytest.importorskip("cv2")

from wafertwin import amhs, capacity, ingest, layout, sim  # noqa: E402
from wafertwin.core import Scenario  # noqa: E402
from wafertwin.ingest.floorplan import Legend, read_floorplan, render_floorplan, write_png  # noqa: E402

FABSPEC = Path(__file__).parent.parent / "examples" / "minifab" / "fabspec.json"
PALETTE = [(230, 120, 40), (200, 40, 160), (40, 170, 90), (150, 90, 40), (60, 190, 210), (130, 130, 30),
           (210, 60, 60), (110, 80, 200)]  # fmt: skip


@pytest.fixture(scope="module")
def plant():
    fab = ingest.load(FABSPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    legend = Legend(tools=dict(zip(fab.equipment, PALETTE, strict=False)))
    return fab, groups, line, legend, render_floorplan(line, fab.equipment, legend, site=fab.site)


def counts(groups):
    return [(g.id, g.equipment_type, g.count) for g in groups]


def test_a_rendered_layout_reads_back_exactly(plant, tmp_path):
    fab, groups, line, legend, img = plant
    path = tmp_path / "도면.png"  # a non-ASCII path, as on a Korean Windows desktop
    write_png(img, path)
    plan = read_floorplan(path, legend, cleanroom_width_m=120, equipment=fab.equipment, site_id=fab.site.id)
    assert plan.issues == []
    assert plan.metres_per_unit == 0.05
    assert plan.site == fab.site
    assert counts(plan.tool_groups) == counts(groups)
    assert plan.layout.bays == line.bays
    assert plan.layout.placements == line.placements


def test_a_compressed_noisy_scan_reads_within_a_pixel(plant):
    fab, groups, line, legend, img = plant
    blurred = cv2.GaussianBlur(cv2.cvtColor(img, cv2.COLOR_RGB2BGR), (3, 3), 0)
    _, jpg = cv2.imencode(".jpg", blurred, [cv2.IMWRITE_JPEG_QUALITY, 60])
    scan = cv2.cvtColor(cv2.imdecode(jpg, cv2.IMREAD_COLOR), cv2.COLOR_BGR2RGB).astype(float)
    scan = np.clip(scan + np.random.default_rng(0).normal(0, 6, scan.shape), 0, 255).astype(np.uint8)
    plan = read_floorplan(scan, legend, metres_per_px=0.05, equipment=fab.equipment, site_id=fab.site.id)
    assert plan.issues == []
    assert counts(plan.tool_groups) == counts(groups)
    for got, want in zip(plan.layout.placements, line.placements, strict=True):
        assert (got.tool_id, got.bay, got.rotation_deg) == (want.tool_id, want.bay, want.rotation_deg)
        assert abs(got.x_m - want.x_m) < 0.06 and abs(got.y_m - want.y_m) < 0.06


def test_the_drawing_runs_the_same_simulation(plant):
    fab, groups, line, legend, img = plant
    plan = read_floorplan(img, legend, cleanroom_width_m=120, equipment=fab.equipment, site_id=fab.site.id)
    scenario = Scenario(id="t", horizon_h=48)

    def run(tool_groups, lay):
        return sim.run(fab.products, fab.routes, tool_groups, lay, scenario, amhs.build_loop(lay), fab.equipment)

    # The drawing fixes the tool counts; the planned utilization is not in it.
    assert run(plan.tool_groups, plan.layout) == run(groups, line)


def test_drawing_problems_are_reported(plant):
    fab, _, line, legend, img = plant
    img = img.copy()
    # 20 px per metre; x 0 m is column 120, the bays' front (y 0 m) row 1120
    img[1130:1200, 400:450] = PALETTE[2]  # an ETCH tool, 2.5 x 3.5 m, in the aisle
    img[300:360, 1700:1760] = (120, 200, 120)  # a colour not in the legend
    img[1055:1085, 1420:1460] = PALETTE[7]  # a second METRO touching the first
    plan = read_floorplan(img, legend, metres_per_px=0.05, equipment=fab.equipment)
    text = "\n".join(plan.issues)
    assert "ETCH-01 at x 15.25 m, y -2.25 m is in no bay" in text
    assert "unknown colour (120, 200, 120)" in text
    assert "touching tools?" in text
    assert [g.count for g in plan.tool_groups if g.id == "ETCH"] == [4]
    with pytest.raises(ValueError, match="metres_per_px"):
        read_floorplan(img, legend)


def test_a_bay_with_two_types_and_an_empty_bay(plant):
    fab, _, line, legend, _ = plant
    moved = line.model_copy(deep=True)
    for p in moved.placements:
        if p.tool_group == "METRO":  # beside the ETCH row
            p.bay, p.x_m, p.y_m, p.rotation_deg = "bay-ETCH", 23.0, 5.0, 0.0
    img = render_floorplan(moved, fab.equipment, legend)
    plan = read_floorplan(img, legend, metres_per_px=0.05, equipment=fab.equipment)
    bays = {p.tool_group: p.bay for p in plan.layout.placements}
    assert bays["METRO"] == bays["ETCH"] == "bay-3"
    assert [b.id for b in plan.layout.bays][-1] == "bay-8"
    assert plan.issues == ["bay-8 at x 63 m holds no tools"]
