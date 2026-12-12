"""Scanned line drawings (M1): outlines and tags, read with and without OCR."""

from pathlib import Path

import pytest

np = pytest.importorskip("numpy")
cv2 = pytest.importorskip("cv2")

from wafertwin import capacity, ingest, layout  # noqa: E402
from wafertwin.ingest.scan import parse_tag, read_scan, render_scan  # noqa: E402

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
