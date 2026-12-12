"""Scanned line drawings: tools, bays and the cleanroom from black outlines.

Where :mod:`.floorplan` needs colours, this reader takes what a plotted or
scanned CAD floor plan has: black lines on white. Every closed outline
encloses a region; regions nest:

- the largest is the cleanroom;
- a region holding tool-sized regions is a bay (its front, the AMHS side,
  at the bottom of the image);
- a region without such children is a tool; its type comes from the tag
  written inside it (``LITHO-02``: equipment type, number), read by OCR, or
  failing that from the equipment footprints its size fits.

Text, dimension lines and other open strokes enclose nothing and are
ignored. A slight skew (a scan) is turned back first. The size of a region
is measured to the middle of its lines. The result is the
:class:`~.floorplan.FloorPlan` the other readers give.

Needs the ``image`` extra (NumPy, OpenCV); OCR the ``ocr`` extra (RapidOCR on
ONNX Runtime), or pass any ``ocr`` callable.
"""

from __future__ import annotations

import difflib
import re
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import TYPE_CHECKING, Literal

from wafertwin.core import EquipmentType, Layout, SiteSpec, ToolGroup

from .floorplan import FOOTPRINT_TOLERANCE, Box, FloorPlan, _deps, _load, _Tool, assemble

if TYPE_CHECKING:
    import numpy as np

#: Reads one line of text from a grey crop: (text, confidence 0..1).
Ocr = Callable[["np.ndarray"], tuple[str, float]]

#: Confidence below which a tag is not used.
MIN_OCR_SCORE = 0.5

_TAG = re.compile(r"^([A-Z][A-Z0-9_]*?)[-_ ]?([0-9OILS]{1,4})$")


def rapid_ocr() -> Ocr | None:
    """RapidOCR's recogniser (no text detection: the crop is one line), or None
    when it is not installed."""
    try:
        from rapidocr import RapidOCR
    except ImportError:
        return None
    engine = RapidOCR(params={"Global.log_level": "error"})

    def read(crop: np.ndarray) -> tuple[str, float]:
        out = engine(crop, use_det=False, use_cls=False, use_rec=True)
        if not out.txts:
            return "", 0.0
        return str(out.txts[0]), float(out.scores[0])

    return read


def parse_tag(text: str, types: Sequence[str]) -> tuple[str, str] | None:
    """(equipment type, tool id) from a tag such as ``LITH0-O2``: OCR's
    confusions (0/O, 1/I/L, 5/S) are undone, the type is the closest one."""
    t = re.sub(r"\s+", "", text.upper()).replace("—", "-").replace("–", "-")
    m = _TAG.match(t)
    if not m:
        return None
    word, num = m.groups()
    num = num.translate(str.maketrans("OILS", "0115"))
    by_letters = {ty.upper().translate(str.maketrans("01", "OI")): ty for ty in types}
    key = word.translate(str.maketrans("01", "OI"))
    if key in by_letters:
        etype = by_letters[key]
    else:
        close = difflib.get_close_matches(key, list(by_letters), n=1, cutoff=0.75)
        if not close:
            return None
        etype = by_letters[close[0]]
    return etype, f"{etype}-{num}"


def _deskew(gray: np.ndarray) -> tuple[np.ndarray, float]:
    """Turns the image so that the largest outline's edges are axis-parallel."""
    np, cv2 = _deps()
    ink = (gray < 128).astype(np.uint8)
    contours, _ = cv2.findContours(ink, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    if not contours:
        return gray, 0.0
    (_, _), (w, h), angle = cv2.minAreaRect(max(contours, key=cv2.contourArea))
    angle = angle - 90 if angle > 45 else angle  # OpenCV gives [0, 90)
    if abs(angle) < 0.05 or abs(angle) > 10:
        return gray, 0.0
    centre = (gray.shape[1] / 2, gray.shape[0] / 2)
    m = cv2.getRotationMatrix2D(centre, angle, 1.0)
    out = cv2.warpAffine(gray, m, (gray.shape[1], gray.shape[0]), flags=cv2.INTER_LINEAR, borderValue=255)
    return out, angle


def _regions(ink: np.ndarray, min_area: int) -> list[tuple[int, int, int, int]]:
    """Boxes (x0, y0, x1, y1), pixel edges, of the regions closed outlines
    enclose, out to the middle of their lines."""
    np, cv2 = _deps()
    n, _, stats, _ = cv2.connectedComponentsWithStats((~ink).astype(np.uint8), connectivity=4)
    h, w = ink.shape
    boxes = []
    for i in range(1, n):
        x, y, bw, bh, area = (int(v) for v in stats[i])
        if area < min_area or x == 0 or y == 0 or x + bw == w or y + bh == h:
            continue

        def run(xs: range, ys: range) -> int:  # ink pixels outward from the region's side
            k = 0
            for xx, yy in zip(xs, ys, strict=False):
                if not (0 <= xx < w and 0 <= yy < h) or not ink[yy, xx] or k >= 20:
                    break
                k += 1
            return k

        cx, cy = x + bw // 2, y + bh // 2
        left = run(range(x - 1, -1, -1), [cy] * w)
        right = run(range(x + bw, w), [cy] * w)
        top = run([cx] * h, range(y - 1, -1, -1))
        bottom = run([cx] * h, range(y + bh, h))
        boxes.append((x - left / 2, y - top / 2, x + bw + right / 2, y + bh + bottom / 2, (x, y, x + bw, y + bh)))
    return boxes  # type: ignore[return-value]


def _inside(a: tuple, b: tuple, tol: float = 3.0) -> bool:
    return a[0] >= b[0] - tol and a[1] >= b[1] - tol and a[2] <= b[2] + tol and a[3] <= b[3] + tol


def _tag_crop(gray: np.ndarray, ink: np.ndarray, inner: tuple[int, int, int, int]) -> np.ndarray | None:
    """The text inside a tool's outline, cropped with a margin; turned upright
    when it runs along y."""
    np, cv2 = _deps()
    x0, y0, x1, y1 = inner
    m = 2
    sub = ink[y0 + m : y1 - m, x0 + m : x1 - m]
    ys, xs = np.nonzero(sub)
    if len(xs) < 5:
        return None
    a, b, c, d = xs.min() + x0 + m, xs.max() + x0 + m + 1, ys.min() + y0 + m, ys.max() + y0 + m + 1
    pad = 4
    crop = gray[max(c - pad, 0) : d + pad, max(a - pad, 0) : b + pad]
    if crop.shape[0] > 1.5 * crop.shape[1]:
        crop = cv2.rotate(crop, cv2.ROTATE_90_CLOCKWISE)
    return cv2.cvtColor(crop, cv2.COLOR_GRAY2BGR)


def read_scan(
    image: str | Path | np.ndarray,
    equipment: dict[str, EquipmentType],
    *,
    metres_per_px: float | None = None,
    cleanroom_width_m: float | None = None,
    ocr: Ocr | Literal["auto"] | None = "auto",
    site_id: str = "drawing",
    snap_m: float = 0.05,
    min_tool_area_m2: float = 0.5,
) -> FloorPlan:
    """Reads a black-on-white floor plan (a path or an image array). Give the
    scale as ``metres_per_px`` or as the cleanroom's inner width
    ``cleanroom_width_m``. ``ocr="auto"`` uses RapidOCR when it is installed;
    ``None`` takes the types from the footprints alone."""
    np, cv2 = _deps()
    img = _load(image)
    gray = cv2.cvtColor(img, cv2.COLOR_RGB2GRAY) if img.ndim == 3 else img
    issues: list[str] = []
    gray, _ = _deskew(gray)
    _, binary = cv2.threshold(gray, 0, 255, cv2.THRESH_BINARY_INV + cv2.THRESH_OTSU)
    ink = cv2.morphologyEx(binary, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8)) > 0
    if ocr == "auto":
        ocr = rapid_ocr()
        if ocr is None:
            issues.append("no OCR engine (pip install wafertwin[ocr]); tool types from footprints")

    regions = _regions(ink, 50)
    if not regions:
        raise ValueError("no closed outlines found")
    regions.sort(key=lambda r: (r[2] - r[0]) * (r[3] - r[1]), reverse=True)
    room_px = regions[0]
    if not all(_inside(r, room_px) for r in regions[1:]):
        issues.append("no outline encloses the others; their extent stands for the cleanroom")
        room_px = (min(r[0] for r in regions), min(r[1] for r in regions), max(r[2] for r in regions),
                   max(r[3] for r in regions), (0, 0, 0, 0))  # fmt: skip
        regions.insert(0, room_px)
    if metres_per_px is None:
        if cleanroom_width_m is None:
            raise ValueError("give metres_per_px or cleanroom_width_m for the scale")
        metres_per_px = cleanroom_width_m / (room_px[2] - room_px[0])
    s = metres_per_px
    min_px = min_tool_area_m2 / (s * s)
    boxes = [r for r in regions[1:] if (r[2] - r[0]) * (r[3] - r[1]) >= min_px]

    def world(r: tuple) -> Box:
        return (r[0] * s, -r[3] * s, r[2] * s, -r[1] * s)

    def fits(ex: float, ey: float) -> list[str]:
        def near(a: float, b: float) -> bool:
            return abs(a - b) <= FOOTPRINT_TOLERANCE * b

        return [
            t
            for t, eq in equipment.items()
            if (near(ex, eq.footprint_m[0]) and near(ey, eq.footprint_m[1]))
            or (near(ex, eq.footprint_m[1]) and near(ey, eq.footprint_m[0]))
        ]

    # Leaves (no outline inside) are tools; their parents bays. A leaf straight
    # in the cleanroom is a tool outside the bays if its size fits a type,
    # else an empty bay.
    def children(r: tuple) -> list[tuple]:
        return [o for o in boxes if o is not r and _inside(o, r) and not _inside(r, o)]

    tools_px, bays_px = [], []
    for r in boxes:
        if children(r):
            continue
        parents = [o for o in boxes if o is not r and _inside(r, o)]
        size = ((r[2] - r[0]) * s, (r[3] - r[1]) * s)
        if parents or fits(*size):
            tools_px.append(r)
            if parents:
                bay = min(parents, key=lambda o: (o[2] - o[0]) * (o[3] - o[1]))
                if bay not in bays_px:
                    bays_px.append(bay)
        else:
            bays_px.append(r)

    types = list(equipment)
    tools: list[_Tool] = []
    notes: list[tuple[str, float, float]] = []
    for r in tools_px:
        ex, ey = (r[2] - r[0]) * s, (r[3] - r[1]) * s
        x, y = (r[0] + r[2]) / 2 * s, -(r[1] + r[3]) / 2 * s
        etype, tool_id = None, None
        if ocr is not None and (crop := _tag_crop(gray, ink, r[4])) is not None:
            text, score = ocr(crop)
            parsed = parse_tag(text, types) if score >= MIN_OCR_SCORE else None
            if parsed:
                etype, tool_id = parsed
            else:
                notes.append((f"tag {text!r} (confidence {score:.2f}) not read", x, y))
        if etype is None:
            cands = fits(ex, ey)
            if not cands:
                notes.append((f"outline {ex:.2f} x {ey:.2f} m fits no footprint, skipped,", x, y))
                continue
            etype = cands[0]
            if len(cands) > 1:
                notes.append((f"tool fits {' or '.join(cands)}, took {etype},", x, y))
        tools.append(_Tool(etype, x, y, ex, ey, tool_id=tool_id))

    return assemble(
        tools, [world(b) for b in bays_px], world(room_px), equipment=equipment, site_id=site_id, snap_m=snap_m,
        scale=s, issues=issues, notes=notes,
    )  # fmt: skip


def render_scan(
    layout: Layout,
    equipment: dict[str, EquipmentType],
    *,
    site: SiteSpec | None = None,
    tool_groups: Sequence[ToolGroup] = (),
    px_per_m: float = 40.0,
    margin_m: float = 5.0,
    tags: bool = True,
) -> np.ndarray:
    """Draws a layout as a black line drawing (an RGB array) to the convention
    :func:`read_scan` reads: wall, bay and tool outlines, each tool's id
    written inside it, bay names behind the bays."""
    np, cv2 = _deps()
    left = min((b.x_m for b in layout.bays), default=0.0) - margin_m
    front = min((b.y_m for b in layout.bays), default=0.0) - margin_m
    if site is not None:
        width, length = site.cleanroom_width_m, site.cleanroom_length_m
    else:
        width = max((b.x_m + b.width_m for b in layout.bays), default=0.0) + margin_m - left
        length = max((b.y_m + b.length_m for b in layout.bays), default=0.0) + margin_m - front
    pad = 30
    ox, oy = pad - left * px_per_m, pad + (front + length) * px_per_m
    img = np.full((int(round(length * px_per_m)) + 2 * pad, int(round(width * px_per_m)) + 2 * pad, 3), 255, np.uint8)
    black = (0, 0, 0)

    def px(x: float, y: float) -> tuple[int, int]:
        return int(round(ox + x * px_per_m)), int(round(oy - y * px_per_m))

    def rect(x0: float, y0: float, x1: float, y1: float, t: int) -> None:
        cv2.rectangle(img, px(x0, y1), px(x1, y0), black, t)

    def text(s: str, cx: int, cy: int, max_w: float, max_h: float) -> None:
        font = cv2.FONT_HERSHEY_SIMPLEX
        (w, h), _ = cv2.getTextSize(s, font, 1.0, 1)
        scale = min(0.8 * max_w / w, 0.35 * max_h / h, 0.8)
        (w, h), _ = cv2.getTextSize(s, font, scale, 1)
        cv2.putText(img, s, (int(cx - w / 2), int(cy + h / 2)), font, scale, black, 1, cv2.LINE_AA)

    rect(left, front, left + width, front + length, 4)
    for b in layout.bays:
        rect(b.x_m, b.y_m, b.x_m + b.width_m, b.y_m + b.length_m, 2)
        c, r = px(b.x_m + b.width_m / 2, b.y_m + b.length_m + 0.6)
        text(b.id, c, r, b.width_m * px_per_m, 0.8 * px_per_m / 0.35)
    type_of = {g.id: g.equipment_type for g in tool_groups}
    for p in layout.placements:
        w, d = equipment[type_of.get(p.tool_group, p.tool_group)].footprint_m
        ex, ey = (d, w) if p.rotation_deg % 180 == 90 else (w, d)
        rect(p.x_m - ex / 2, p.y_m - ey / 2, p.x_m + ex / 2, p.y_m + ey / 2, 2)
        if tags:
            c, r = px(p.x_m, p.y_m)
            text(p.tool_id, c, r, ex * px_per_m, ey * px_per_m)
    return img


__all__ = ["Ocr", "parse_tag", "rapid_ocr", "read_scan", "render_scan"]
