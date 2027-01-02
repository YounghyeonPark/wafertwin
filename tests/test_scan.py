"""Scanned line drawings (M1): outlines and tags, read with and without OCR."""

from dataclasses import replace
from pathlib import Path

import pytest

np = pytest.importorskip("numpy")
cv2 = pytest.importorskip("cv2")

from wafertwin import capacity, ingest, layout  # noqa: E402
from wafertwin.core import Placement  # noqa: E402
from wafertwin.ingest.corrections import apply_corrections, reading_id  # noqa: E402
from wafertwin.ingest.floorplan import check_numbers, check_plan  # noqa: E402
from wafertwin.ingest.overlay import CHECK, LEFT_OUT, READ, draw_findings  # noqa: E402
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


class _Page:
    """An OCR engine that knows what stands on the page."""

    def __init__(self, words):
        self.words = words

    def __call__(self, crop):
        return "", 0.0

    def page(self, image):
        return self.words


def _lab():
    """A plotted plan, 50 pixels a metre: walls in heavy black, tools in thin
    grey broken lines with names, no outline around a bay."""
    import cv2

    from wafertwin.core import EquipmentType
    from wafertwin.ingest._plotted import Word

    img = np.full((600, 1000, 3), 240, np.uint8)
    words = []

    def text(line, x, y):
        cv2.putText(img, line, (x, y), cv2.FONT_HERSHEY_SIMPLEX, 0.6, (20, 20, 20), 2, cv2.LINE_AA)
        (w, h), _ = cv2.getTextSize(line, cv2.FONT_HERSHEY_SIMPLEX, 0.6, 2)
        words.append(Word(line, 0.95, x, y - h, x + w, y + 3))

    def tool(x, y, w, d, *lines, grey=185):
        cv2.rectangle(img, (x, y), (x + w, y + d), (grey,) * 3, 1)
        cv2.line(img, (x + w // 3, y), (x + w // 3 + w // 6, y), (240, 240, 240), 3)  # worn off
        if d >= 80:
            cv2.line(img, (x + w, y + d // 2), (x + w, y + d // 2 + d // 6), (240, 240, 240), 3)
        for i, line in enumerate(lines):
            text(line, x + 8, y + 25 + 24 * i)

    cv2.rectangle(img, (30, 30), (970, 570), (0, 0, 0), 4)
    cv2.rectangle(img, (30, 250), (110, 350), (0, 0, 0), 4)  # a pier, as large as a pump
    tool(150, 60, 220, 60, "FURNACE (3 TUBES)")
    tool(150, 160, 220, 60, "FURNACE (2 TUBES)")
    tool(450, 60, 130, 90, "MASK ALIGN", "STATION")
    tool(650, 60, 200, 80, "BENCH")
    tool(150, 400, 300, 100, "BENCH")
    tool(600, 400, 80, 100)
    text("PUMP", 690, 450)
    tool(800, 300, 80, 100)  # no name in reach
    equipment = {
        k: EquipmentType(id=k, name=name, footprint_m=size)
        for k, name, size in (
            ("F3", "Furnace (3 tubes)", (4.4, 1.2)), ("F2", "Furnace (2 tubes)", (4.4, 1.2)),
            ("ALIGN", "Mask align station", (2.6, 1.8)), ("PUMP", "Pump", (1.6, 2.0)),
            ("B1", "Bench", (4.0, 1.6)), ("B2", "Bench", (6.0, 2.0)),
        )
    }  # fmt: skip
    return img, equipment, words


def _check_lab(plan):
    ox, oy = plan.origin_m
    at = {p.tool_group: (p.x_m + ox, -(p.y_m + oy)) for p in plan.layout.placements}
    want = {"F3": (5.2, 1.8), "F2": (5.2, 3.8), "ALIGN": (10.3, 2.1), "B1": (15, 2), "B2": (6, 9), "PUMP": (12.8, 9)}
    assert len(plan.layout.placements) == len(want)
    for k, xy in want.items():
        assert at[k] == pytest.approx(xy, abs=0.1), k
    assert sum("without a name, may be PUMP" in i for i in plan.issues) == 1  # not the pier
    assert any("PUMP named by the text 'PUMP' beside it" in i for i in plan.issues)


@pytest.mark.parametrize("method", ["names", "auto"])
def test_names_on_thin_broken_outlines(method):
    img, equipment, words = _lab()
    _check_lab(read_scan(img, equipment, metres_per_px=0.02, ocr=_Page(words), method=method))


def test_names_read_by_ocr(ocr):
    img, equipment, _ = _lab()
    _check_lab(read_scan(img, equipment, metres_per_px=0.02, ocr=ocr))


def test_the_names_need_a_scale_and_a_page_reader():
    img, equipment, words = _lab()
    with pytest.raises(ValueError, match="metres_per_px"):
        read_scan(img, equipment, cleanroom_width_m=20, ocr=_Page(words), method="names")
    with pytest.raises(ValueError, match="reads pages"):
        read_scan(img, equipment, metres_per_px=0.02, ocr=None, method="names")
    with pytest.raises(ValueError, match="no outline with the name"):
        read_scan(img, equipment, metres_per_px=0.02, ocr=_Page([]), method="names")


def _near(picture, colour, x, y, reach=4):
    """Whether the picture has the colour around a pixel."""
    x, y = int(round(x)), int(round(y))
    part = picture[max(y - reach, 0) : y + reach + 1, max(x - reach, 0) : x + reach + 1].astype(int)
    return bool((np.abs(part - np.array(colour)).sum(axis=2) < 40).any())


def test_findings_are_drawn_where_they_stand_in_a_turned_scan(plant):
    fab, _, line, img = plant
    scan = scanned(img, angle=2.0)
    plan = read_scan(scan, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
    assert plan.turned_deg == pytest.approx(-2.0, abs=0.1)
    picture = draw_findings(scan, plan)
    zoom = picture.shape[1] / scan.shape[1]
    # where the tools of the layout stand in the scan: as rendered, with the margin, turned
    h, w = scan.shape[:2]
    turn = cv2.getRotationMatrix2D((w / 2, h / 2), 2.0, 1.0)
    left = min(b.x_m for b in line.bays) - 5.0
    front = min(b.y_m for b in line.bays) - 5.0
    oy = 30 + (front + fab.site.cleanroom_length_m) * 40
    assert len(line.placements) == 14
    for p in line.placements:
        fw, fd = fab.equipment[p.tool_group].footprint_m
        ex, ey = (fd, fw) if p.rotation_deg % 180 == 90 else (fw, fd)
        # a third along each side: the middle may carry a label
        for u, v in ((-1 / 6, -1 / 2), (1 / 6, 1 / 2), (-1 / 2, 1 / 6), (1 / 2, -1 / 6)):
            at = (150 + 30 + (p.x_m + u * ex - left) * 40, 150 + oy - (p.y_m + v * ey) * 40, 1.0)
            x, y = turn @ at * zoom
            colour = CHECK if p.tool_group in ("ETCH", "CVD") else READ  # one footprint: in doubt without tags
            assert _near(picture, colour, x, y), (p.tool_id, u, v)


def test_each_issue_with_a_place_has_a_mark():
    img, equipment, words = _lab()
    words = [*words, type(words[0])("FURNACE (2 TUBES)", 0.95, 700, 520, 900, 540, True)]
    plan = read_scan(img, equipment, metres_per_px=0.02, ocr=_Page(words), method="names")
    assert sorted(m.id for m in plan.marks if m.kind == "tool") == sorted(p.tool_id for p in plan.layout.placements)
    at = {m.id: m for m in plan.marks if m.kind == "tool"}
    for p in plan.layout.placements:
        x0, y0, x1, y1 = at[p.tool_id].box
        assert ((x0 + x1) / 2, (y0 + y1) / 2) == pytest.approx((p.x_m, p.y_m), abs=0.03)
    placed = [i for i in plan.issues if " at x " in i]
    assert len(placed) == 3
    assert sorted(t for m in plan.marks for t in m.issues) == sorted(placed)
    assert [t for t in at["PUMP-01"].issues] == [i for i in plan.issues if "beside it" in i]
    assert not at["F3-01"].issues
    left = {m.kind: m for m in plan.marks if m.kind != "tool"}
    assert set(left) == {"outline", "name"}

    picture = draw_findings(img, plan)
    zoom = picture.shape[1] / img.shape[1]
    assert _near(picture, READ, 200 * zoom, 120 * zoom)  # the furnace's lower side
    assert _near(picture, CHECK, 640 * zoom, 500 * zoom)  # the pump named from beside it
    assert _near(picture, LEFT_OUT, 840 * zoom, 400 * zoom, 20)  # dashed
    assert _near(picture, LEFT_OUT, 800 * zoom, 540 * zoom)  # the name's underline
    more = draw_findings(img, plan, issues=plan.issues + check_plan(plan, tool_ids=["F3-01"]))
    assert more.shape[0] > picture.shape[0]


def test_numbers_that_do_not_run_through_mark_the_tools(plant):
    fab, _, _, img = plant
    read = iter(range(1, 100))
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=lambda crop: (f"LITHO-{2 * next(read):02}", 0.95))
    line = next(i for i in plan.issues if "LITHO tools but no" in i)
    marked = {m.id for m in plan.marks if line in m.issues}
    assert marked == {f"LITHO-{n}" for n in (16, 18, 20, 22, 24, 26, 28)}


def test_findings_need_the_image_that_was_read(plant):
    fab, _, _, img = plant
    plan = read_scan(img, fab.equipment, metres_per_px=1 / 40, ocr=None)
    with pytest.raises(ValueError, match="pixels, not"):
        draw_findings(img[:-10], plan)
    with pytest.raises(ValueError, match="not read from an image"):
        draw_findings(img, replace(plan, image_px=None))


def _lab_read():
    img, equipment, words = _lab()
    words = [*words, type(words[0])("FURNACE (2 TUBES)", 0.95, 700, 520, 900, 540, True)]
    return img, equipment, read_scan(img, equipment, metres_per_px=0.02, ocr=_Page(words), method="names")


def test_corrections_make_the_plan_again(tmp_path):
    import json

    img, equipment, plan = _lab_read()
    before = repr(plan)
    file = tmp_path / "corrections.json"
    file.write_text(
        json.dumps(
            {
                "reading": reading_id(plan),
                "ok": ["PUMP-*"],
                "remove": ["B1-01", "n*"],
                "tools": [
                    {"of": "o1", "type": "PUMP"},
                    {"of": "F2-01", "type": "F3", "id": "F3-07"},
                    {"type": "ALIGN", "at_px": [700, 200], "turned": True},
                ],
                "bays": [
                    {"id": "HOT", "around": ["F3-01", "F2-01", "B2-01"]},
                    {"around": ["ALIGN-01"]},
                    {"box_px": [890, 520, 590, 290]},
                ],
                "room_px": [30, 30, 970, 570],
            }
        )
    )
    out = apply_corrections(plan, file)
    assert repr(plan) == before
    ids = {p.tool_id: p for p in out.layout.placements}
    # what was read keeps its id; the new type's number is the next free one
    assert set(ids) == {"F3-01", "F3-07", "ALIGN-01", "ALIGN-02", "B2-01", "PUMP-01", "PUMP-02"}
    assert [b.id for b in out.layout.bays] == ["HOT", "bay-1", "bay-2"]
    assert ids["F3-07"].bay == "HOT" and ids["ALIGN-01"].bay == "bay-1"
    assert ids["PUMP-01"].bay == ids["PUMP-02"].bay == "bay-2"
    hot, pumps = out.layout.bays[0], out.layout.bays[2]
    assert (hot.x_m, hot.width_m, hot.length_m) == pytest.approx((0, 6.0, 8.8), abs=0.06)
    assert (pumps.width_m, pumps.length_m) == pytest.approx((6.0, 4.6), abs=0.03)
    ox, oy = out.origin_m
    assert (ids["ALIGN-02"].x_m + ox, -ids["ALIGN-02"].y_m - oy) == pytest.approx((14.0, 4.0), abs=0.05)
    assert ids["ALIGN-02"].rotation_deg in (90.0, 270.0)
    assert (out.site.cleanroom_width_m, out.site.cleanroom_length_m) == pytest.approx((18.8, 10.8))
    assert [i.partition(" at ")[0] for i in out.issues[:1]] == ["ALIGN-02"] and "in no bay" in out.issues[0]
    assert len(out.issues) == 2 and out.issues[1].startswith("ALIGN stands in bay-1, bay-ALIGN")

    picture = draw_findings(img, out)
    zoom = picture.shape[1] / img.shape[1]
    assert _near(picture, READ, 840 * zoom, 400 * zoom)  # the outline is a tool now
    with pytest.raises(ValueError, match="corrected already"):
        apply_corrections(out, file)


def test_a_corrected_drawing_runs():
    from wafertwin import amhs, sim
    from wafertwin.core import ProductSpec, Route, Scenario, Step

    _, equipment, plan = _lab_read()
    bays = [{"id": "HOT", "around": ["F*", "B2-01"]}, {"id": "LITHO", "around": ["ALIGN-01", "B1-01", "PUMP-01"]}]
    out = apply_corrections(plan, {"remove": ["o1", "n1"], "ok": ["PUMP-01"], "bays": bays})
    assert not [i for i in out.issues if "cleanroom" not in i]
    steps = [Step(id=f"S{i}", name=t, tool_group=t, process_time_min=30) for i, t in enumerate(("F3", "ALIGN", "F2"))]
    route = Route(id="R", steps=steps)
    product = ProductSpec(id="P", name="P", route_id="R", wafer_starts_per_month=3000)
    events = sim.run(
        [product], {"R": route}, out.tool_groups, out.layout,
        Scenario(id="s", horizon_h=48), amhs.build_loop(out.layout), equipment,
    )  # fmt: skip
    assert sum(e.kind == "lot_ship" for e in events) > 3


def test_corrections_in_a_turned_scan_are_in_its_own_pixels(plant):
    fab, _, line, img = plant
    scan = scanned(img, angle=2.0)
    plan = read_scan(scan, fab.equipment, metres_per_px=1 / 40, ocr=None, site_id=fab.site.id)
    bay, old = plan.layout.bays[0], plan.origin_m
    h, w = scan.shape[:2]
    turn = cv2.getRotationMatrix2D((w / 2, h / 2), 2.0, 1.0)  # as the scan was made
    x0, y0 = old[0] * 40, -old[1] * 40  # the first bay's front left corner, straight
    corners = [(turn @ (x, y, 1.0)).tolist() for x, y in ((x0, y0), (x0 + bay.width_m * 40, y0 - bay.length_m * 40))]
    same = apply_corrections(plan, {"bays": [{"of": bay.id, "box_px": corners[0] + corners[1]}]})
    got = same.layout.bays[0]
    assert got.id == bay.id and len(same.layout.bays) == len(plan.layout.bays)
    assert (got.width_m, got.length_m) == pytest.approx((bay.width_m, bay.length_m), abs=0.1)
    assert same.origin_m == pytest.approx(old, abs=0.1)
    # nothing to correct: the same plan
    same = apply_corrections(plan, {})
    assert (same.layout, same.tool_groups, same.site, same.issues) == (
        plan.layout, plan.tool_groups, plan.site, plan.issues,
    )  # fmt: skip


@pytest.mark.parametrize(
    "wrong, says",
    [
        ({"ok": ["F9-01"]}, "nothing in the drawing as read matches 'F9-01'"),
        ({"remove": ["x*"]}, "matches 'x\\*'"),
        ({"tools": [{"of": "o7", "type": "PUMP"}]}, "has no 'o7'"),
        ({"tools": [{"of": "o1"}]}, "needs a type"),
        ({"tools": [{"of": "o1", "type": "PUMPS"}]}, "not in the equipment catalogue"),
        ({"tools": [{"of": "n1", "type": "F2"}]}, "needs a box_px or an at_px"),
        ({"tools": [{"type": "F2", "at_px": [1200, 10]}]}, "outside the image"),
        ({"tools": [{"type": "F2", "box_px": [20, 10, 20, 90]}]}, "is empty"),
        ({"remove": ["o1"], "tools": [{"of": "o1", "type": "PUMP"}]}, "both removed and changed"),
        ({"ok": ["F3-01"], "remove": ["F3-01"]}, "both ok and removed"),
        ({"bays": [{"id": "A"}]}, "a bay needs"),
        ({"bays": [{"id": "A", "around": ["F*"]}, {"id": "A", "around": ["B*"]}]}, "two bays 'A'"),
        ({"reading": "00000000"}, "written for reading 00000000"),
        ({"delete": ["o1"]}, "delete"),
    ],
)
def test_wrong_corrections_are_refused(wrong, says):
    plan = _lab_read()[2]
    with pytest.raises(ValueError, match=says):
        apply_corrections(plan, wrong)
