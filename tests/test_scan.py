"""Scanned line drawings (M1): outlines and tags, read with and without OCR."""

from dataclasses import replace
from pathlib import Path

import pytest

np = pytest.importorskip("numpy")
cv2 = pytest.importorskip("cv2")

from wafertwin import capacity, ingest, layout  # noqa: E402
from wafertwin.core import Placement  # noqa: E402
from wafertwin.ingest.floorplan import check_numbers, check_plan  # noqa: E402
from wafertwin.ingest.scan import Clutter, parse_tag, read_scan, render_scan  # noqa: E402

FABSPEC = Path(__file__).parent.parent / "examples" / "minifab" / "fabspec.json"


@pytest.fixture(scope="module")
def plant():
    fab = ingest.load(FABSPEC)
    groups = capacity.plan(fab.products, fab.routes, fab.equipment, target_utilization=0.85)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    return fab, groups, line, render_scan(line, fab.equipment, site=fab.site)


@pytest.fixture(scope="module")
def ocr():
    pytest.importorskip("rapidocr")
    from wafertwin.ingest.scan import rapid_ocr

    return rapid_ocr()


def scanned(img, angle=1.2, quality=70, noise=8.0):
    """A skewed, blurred, JPEG-compressed, noisy copy with a margin."""
    img = cv2.copyMakeBorder(img, 150, 150, 150, 150, cv2.BORDER_CONSTANT, value=(255, 255, 255))
    h, w = img.shape[:2]
    img = cv2.warpAffine(img, cv2.getRotationMatrix2D((w / 2, h / 2), angle, 1.0), (w, h), borderValue=(255,) * 3)
    _, jpg = cv2.imencode(".jpg", cv2.GaussianBlur(img, (3, 3), 0), [cv2.IMWRITE_JPEG_QUALITY, quality])
    img = cv2.imdecode(jpg, cv2.IMREAD_COLOR).astype(float)
    return np.clip(img + np.random.default_rng(0).normal(0, noise, img.shape), 0, 255).astype(np.uint8)


def test_tags_survive_ocr_confusions():
    types = ["LITHO", "ETCH", "FURNACE", "CMP"]
    assert parse_tag("LITH0-O2", types) == ("LITHO", "LITHO-02")
    assert parse_tag("etch 1l", types) == ("ETCH", "ETCH-11")
    assert parse_tag("FURNAGE-01", types) == ("FURNACE", "FURNACE-01")
    assert parse_tag("CMP_3", types) == ("CMP", "CMP-3")
    assert parse_tag("XYZ-01", types) is None
    assert parse_tag("FURNACE", types) is None
    # types that end like a number, or hold one
    assert parse_tag("METRO01", ["METRO"]) == ("METRO", "METRO-01")
    assert parse_tag("CMP-1-02", ["CMP-1", "CMP-2"]) == ("CMP-1", "CMP-1-02")


def test_without_ocr_types_come_from_footprints(plant):
    fab, groups, line, img = plant
    plan = read_scan(img, fab.equipment, cleanroom_width_m=120, ocr=None, site_id=fab.site.id)
    assert plan.site == fab.site
    assert [b.x_m for b in plan.layout.bays] == [b.x_m for b in line.bays]
    # ETCH and CVD share a 2.5 x 3.5 m footprint: the reader says so and takes ETCH
    ambiguous = [i for i in plan.issues if i.startswith("tool fits ETCH or CVD, took ETCH")]
    assert len(ambiguous) == 5
    counts = {g.id: g.count for g in plan.tool_groups}
    assert counts == {"FURNACE": 2, "LITHO": 2, "ETCH": 5, "IMPLANT": 1, "WET": 1, "CMP": 2, "METRO": 1}


def test_an_ocr_that_reads_nothing_falls_back(plant):
    fab, _, _, img = plant
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=lambda crop: ("~", 0.2))
    assert sum("tag '~' (confidence 0.20) not read" in i for i in plan.issues) == 14
    assert sum(g.count for g in plan.tool_groups) == 14


def test_the_tags_name_the_tools(plant, ocr):
    fab, groups, line, img = plant
    plan = read_scan(img, fab.equipment, cleanroom_width_m=120, ocr=ocr, site_id=fab.site.id)
    assert plan.issues == []
    assert plan.site == fab.site
    assert [(g.id, g.count) for g in plan.tool_groups] == [(g.id, g.count) for g in groups]
    assert plan.layout.bays == line.bays
    assert plan.layout.placements == line.placements


def test_a_skewed_noisy_scan(plant, ocr):
    fab, groups, line, img = plant
    plan = read_scan(scanned(img), fab.equipment, metres_per_px=1 / 40, ocr=ocr, site_id=fab.site.id)
    assert plan.issues == []
    assert [(g.id, g.count) for g in plan.tool_groups] == [(g.id, g.count) for g in groups]
    got = {p.tool_id: p for p in plan.layout.placements}
    for want in line.placements:
        p = got[want.tool_id]
        assert (p.bay, p.rotation_deg) == (want.bay, want.rotation_deg)
        assert abs(p.x_m - want.x_m) <= 0.1 and abs(p.y_m - want.y_m) <= 0.1


def test_scale_and_empty_drawings(plant):
    fab, _, _, img = plant
    with pytest.raises(ValueError, match="metres_per_px"):
        read_scan(img, fab.equipment, ocr=None)
    with pytest.raises(ValueError, match="no closed outlines"):
        read_scan(np.full((200, 300, 3), 255, np.uint8), fab.equipment, metres_per_px=0.1, ocr=None)


KINDS = {
    "hatching": Clutter(hatch_m=0.25),
    "level hatching": Clutter(hatch_m=0.25, hatch_deg=0),
    "dimensions": Clutter(dimensions=True),
    "axes and columns": Clutter(axes_m=6.0, columns=True),
    "doors": Clutter(doors=True),
    "frame": Clutter(frame=True),
    "all": Clutter.all(),
}


@pytest.mark.parametrize("kind", KINDS)
def test_clutter_does_not_hide_the_outlines(plant, kind):
    fab, _, line, _ = plant
    img = render_scan(line, fab.equipment, site=fab.site, clutter=KINDS[kind])
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
    assert plan.site == fab.site
    key = ["x_m", "y_m", "width_m", "length_m"]
    assert [[getattr(b, k) for k in key] for b in plan.layout.bays] == [[getattr(b, k) for k in key] for b in line.bays]
    assert sorted((p.x_m, p.y_m) for p in plan.layout.placements) == sorted((p.x_m, p.y_m) for p in line.placements)


def test_a_cluttered_drawing_and_its_scan(plant, ocr):
    fab, groups, line, _ = plant
    img = render_scan(line, fab.equipment, site=fab.site, clutter=Clutter.all())
    want = {p.tool_id: p for p in line.placements}
    for drawing in (img, scanned(img)):
        # the sheet's frame is a rectangle too: the tools' footprints tell which one is the wall
        plan = read_scan(drawing, fab.equipment, cleanroom_width_m=120, ocr=ocr, site_id=fab.site.id)
        assert plan.site == fab.site
        assert [(g.id, g.count) for g in plan.tool_groups] == [(g.id, g.count) for g in groups]
        for p in plan.layout.placements:
            w = want[p.tool_id]
            assert p.bay == w.bay and abs(p.x_m - w.x_m) <= 0.1 and abs(p.y_m - w.y_m) <= 0.1


def test_the_outlines_reader_alone_fails_on_hatching(plant):
    fab, _, line, _ = plant
    img = render_scan(line, fab.equipment, site=fab.site, clutter=Clutter(hatch_m=0.25))
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, method="outlines")
    assert sum(g.count for g in plan.tool_groups) < 14
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, method="lines")
    assert sum(g.count for g in plan.tool_groups) == 14


def test_a_tag_read_with_doubt_is_reported(plant):
    fab, _, line, _ = plant
    img = render_scan(line, fab.equipment, site=fab.site, clutter=Clutter(frame=True))
    texts = iter([("CMP-07", 0.7)] * 2 + [("LITHO-1", 0.99)] + [(f"ETCH-{k:02}", 0.99) for k in range(20)])
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=lambda crop: next(texts), method="lines")
    assert sum("(confidence 0.70) read as CMP-07, check it" in i for i in plan.issues) == 1
    assert sum("LITHO-1 has fewer figures than the other tags, check it" in i for i in plan.issues) == 1


def place(tool_id, x=0.0):
    group = tool_id.rpartition("-")[0]
    return Placement(tool_id=tool_id, tool_group=group, bay=f"bay-{group}", x_m=x, y_m=1.0, rotation_deg=0.0)


def test_numbers_left_out_or_doubled_are_reported():
    line = [place(f"ETCH-{n:02}") for n in (1, 2, 3)] + [place("METRO-01")]
    assert check_numbers(line) == []
    # IMPLANT-03 read as 05, beyond the count
    got = check_numbers(line + [place("IMPLANT-01"), place("IMPLANT-02"), place("IMPLANT-05", 74.5)])
    assert got == ["3 IMPLANT tools but no IMPLANT-03; check IMPLANT-05 at x 74.5 m, y 1 m"]
    # 04 read as 1: twice the same number
    got = check_numbers([place("CVD-1-01"), place("CVD-1-02"), place("CVD-1-1", 9.0), *line])
    assert got == ["3 CVD-1 tools but no CVD-1-03; check CVD-1-01 at x 0 m, y 1 m, CVD-1-1 at x 9 m, y 1 m"]
    # the only tool of its type: the other types start at 1
    assert "no METRO-01; check METRO-81" in check_numbers([*line[:3], place("WET-01"), place("METRO-81")])[0]
    # a line that numbers from elsewhere
    assert check_numbers([place("ETCH-101"), place("ETCH-102"), place("CVD-201")]) == []


def test_the_drawing_against_the_spec(plant):
    fab, groups, _, img = plant
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
    # without tags every ETCH-sized tool is an ETCH
    have = {g.id: g.count for g in groups}
    lines = check_plan(plan, tool_groups=groups, routes=fab.routes)
    assert lines == [
        f"CVD: 0 tools drawn, {have['CVD']} in the spec",
        f"ETCH: 5 tools drawn, {have['ETCH']} in the spec",
    ]
    assert check_plan(plan, routes=fab.routes) == ["no CVD drawn, but the routes need it"]
    ids = [p.tool_id for p in plan.layout.placements]
    assert check_plan(plan, tool_ids=ids) == []
    lines = check_plan(plan, tool_ids=[*ids[1:], "LITHO-09"])
    assert lines[0] == "not in the drawing: LITHO-09" and lines[1].startswith(f"{ids[0]} at x ")


def test_dimension_lines_as_heavy_as_the_walls(plant):
    fab, _, line, _ = plant
    heavy = replace(Clutter.all(), line_px=2)
    img = render_scan(line, fab.equipment, site=fab.site, clutter=heavy)
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
    key = ["x_m", "y_m", "width_m", "length_m"]
    assert [[getattr(b, k) for k in key] for b in plan.layout.bays] == [[getattr(b, k) for k in key] for b in line.bays]
    assert sorted((p.x_m, p.y_m) for p in plan.layout.placements) == sorted((p.x_m, p.y_m) for p in line.placements)
    assert any(i.startswith("8 of 8 bays have a line as heavy as their walls") for i in plan.issues)
    # an axis runs on from the edge of two tools, 1 m in front of the bays' backs: no wall, but said
    unsure = [i for i in plan.issues if i.startswith("bay may be 1.00 m shorter at the back, check it")]
    assert len(unsure) == 2


@pytest.mark.parametrize("outline", ["rounded", "cut", "notched", "stepped", "mixed"])
def test_tools_that_are_not_plain_rectangles(plant, outline):
    fab, _, line, _ = plant
    want = sorted((p.x_m, p.y_m) for p in line.placements)
    for px in (1, 2):  # dimension lines and axes thinner than the outlines, or as heavy
        if px == 2 and outline != "mixed":
            continue
        clutter = replace(Clutter.all(), outline=outline, line_px=px)
        img = render_scan(line, fab.equipment, site=fab.site, clutter=clutter)
        plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
        assert sorted((p.x_m, p.y_m) for p in plan.layout.placements) == want
        assert [(b.x_m, b.length_m) for b in plan.layout.bays] == [(b.x_m, b.length_m) for b in line.bays]


def test_an_open_corner_is_no_outline():
    from wafertwin.ingest._lines import Lines

    img = np.zeros((300, 300), np.uint8)
    corners = [(50, 50), (190, 50), (190, 90), (250, 90), (250, 250), (50, 250)]  # a corner left out
    cv2.polylines(img, [np.array(corners)], True, 1, 2)
    size = [(200.0, 200.0)]
    assert len(Lines(img > 0, 40).cornerless(size, 0.04)) == 1
    img[60:95, 185:196] = 0  # its upright side is missing: the outline is open
    assert Lines(img > 0, 40).cornerless(size, 0.04) == []
