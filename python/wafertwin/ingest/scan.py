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

Text and other open strokes enclose nothing and are ignored. When a drawing
holds more than that (hatching, dimension lines, axes, symbols, a sheet
frame), the reader looks for rectangles of the known footprints instead, and
for the bays and the cleanroom around them (:mod:`._lines`). When the tools
carry names instead of tags, it starts from the text (:mod:`._plotted`). A slight
skew (a scan) is turned back first. Sizes are measured to the middle of the lines. The
result is the :class:`~.floorplan.FloorPlan` the other readers give.

Needs the ``image`` extra (NumPy, OpenCV); OCR the ``ocr`` extra (RapidOCR on
ONNX Runtime), or pass any ``ocr`` callable.
"""

from __future__ import annotations

import difflib
import math
import re
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any, Literal

from wafertwin.core import EquipmentType, Layout, SiteSpec, ToolGroup

from ._lines import COVER, THINNER, WALL_COVER, Lines, Rect, skew, tag_crops
from ._plotted import Word, faint_ink, find_tools
from .floorplan import FOOTPRINT_TOLERANCE, Box, FloorPlan, Note, _deps, _load, _Tool, assemble, flag, numbering

if TYPE_CHECKING:
    import numpy as np

#: Reads one line of text from a grey crop: (text, confidence 0..1).
Ocr = Callable[["np.ndarray"], tuple[str, float]]

#: Confidence below which a tag is not used.
MIN_OCR_SCORE = 0.5
#: Below this a tag is taken but reported.
SURE_OCR_SCORE = 0.9
#: A name less alike than this is listed in the issues.
SURE_NAME = 0.9
#: How far from a bay its dimension lines are drawn at most, metres.
DIMENSION_M = 2.0
#: How a bay is smaller when its x0, y0, x1 or y1 (pixels, y down) lies further in.
SIDES = ("narrower on the left", "shorter at the back", "narrower on the right", "shorter at the front")

_TAG = re.compile(r"^([A-Z][A-Z0-9_-]*?)[-_ ]?([0-9OILS]{1,4})$")


class RapidOcr:
    """RapidOCR: called with a crop that is one line of text, or asked for all
    the text of a :meth:`page`."""

    def __init__(self, engine: Any) -> None:
        self._engine = engine

    def __call__(self, crop: np.ndarray) -> tuple[str, float]:
        out = self._engine(crop, use_det=False, use_cls=False, use_rec=True)
        if not out.txts:
            return "", 0.0
        return str(out.txts[0]), float(out.scores[0])

    def page(self, image: np.ndarray) -> list[Word]:
        """The lines of text along x and, turned by 90 degrees, along y."""
        _, cv2 = _deps()
        words = []
        for level in (True, False):
            turned = image if level else cv2.rotate(image, cv2.ROTATE_90_CLOCKWISE)
            out = self._engine(turned, use_det=True, use_cls=not level, use_rec=True)
            if not out.txts:
                continue
            for text, score, corners in zip(out.txts, out.scores, out.boxes, strict=True):
                (x0, y0), (x1, y1) = corners.min(axis=0).tolist(), corners.max(axis=0).tolist()
                if x1 - x0 < 1.2 * (y1 - y0):
                    continue  # runs the other way
                if not level:
                    x0, y0, x1, y1 = y0, image.shape[0] - 1 - x1, y1, image.shape[0] - 1 - x0
                words.append(Word(str(text), float(score), x0, y0, x1, y1, level))
        return words


def rapid_ocr() -> RapidOcr | None:
    """RapidOCR, or None when it is not installed."""
    try:
        from rapidocr import RapidOCR
    except ImportError:
        return None
    return RapidOcr(RapidOCR(params={"Global.log_level": "error"}))


def parse_tag(text: str, types: Sequence[str]) -> tuple[str, str] | None:
    """(equipment type, tool id) from a tag such as ``LITH0-O2``: OCR's
    confusions (0/O, 1/I/L, 5/S) are undone, the type is the closest one."""
    t = re.sub(r"\s+", "", text.upper()).replace("—", "-").replace("–", "-")
    m = _TAG.match(t)
    if not m:
        return None
    word, num = m.groups()
    for ty in types:  # no hyphen, and the type ends like a number: METRO01
        end = len(ty)
        if t[:end] == ty.upper() and t[end : end + 1].isdigit() and t[end:].isdigit():
            return ty, f"{ty}-{t[end:]}"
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


def _ink(gray: np.ndarray) -> np.ndarray:
    np, cv2 = _deps()
    _, binary = cv2.threshold(gray, 0, 255, cv2.THRESH_BINARY_INV + cv2.THRESH_OTSU)
    return cv2.morphologyEx(binary, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8)) > 0


def _turned(gray: np.ndarray, angle: float) -> np.ndarray:
    _, cv2 = _deps()
    if abs(angle) < 0.02:
        return gray
    centre = (gray.shape[1] / 2, gray.shape[0] / 2)
    m = cv2.getRotationMatrix2D(centre, angle, 1.0)
    return cv2.warpAffine(gray, m, (gray.shape[1], gray.shape[0]), flags=cv2.INTER_LINEAR, borderValue=255)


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
    return _turned(gray, angle), angle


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


@dataclass
class _Found:
    """What a reader found in the image: metres, y up from its top edge."""

    tools: list[_Tool]
    bays: list[Box]
    room: Box
    scale: float
    issues: list[str]
    notes: list[Note]
    #: How far the image was turned first, degrees.
    turned: float = 0.0


def _fits(equipment: dict[str, EquipmentType], ex: float, ey: float) -> list[str]:
    """The types whose footprint a size fits, either way round."""

    def near(a: float, b: float) -> bool:
        return abs(a - b) <= FOOTPRINT_TOLERANCE * b

    return [
        t
        for t, eq in equipment.items()
        if (near(ex, eq.footprint_m[0]) and near(ey, eq.footprint_m[1]))
        or (near(ex, eq.footprint_m[1]) and near(ey, eq.footprint_m[0]))
    ]


def _name(
    crops: Sequence[np.ndarray],
    size: tuple[float, float],
    at: tuple[float, float],
    equipment: dict[str, EquipmentType],
    ocr: Ocr | None,
    notes: list[Note],
) -> _Tool | None:
    """A tool from its tag (of the crops, the one read best), else from its footprint."""
    (ex, ey), (x, y) = size, at
    box = (x - ex / 2, y - ey / 2, x + ex / 2, y + ey / 2)
    read: list[tuple[str, float]] = []
    best: tuple[tuple[str, str], str, float] | None = None
    for crop in crops if ocr is not None else ():
        text, score = ocr(crop)  # type: ignore[misc]
        read.append((text, score))
        parsed = parse_tag(text, list(equipment)) if score >= MIN_OCR_SCORE else None
        if parsed and (best is None or score > best[2]):
            best = (parsed, text, score)
        if best and best[2] >= SURE_OCR_SCORE:
            break
    if best:
        (etype, tool_id), text, score = best
        if score < SURE_OCR_SCORE:
            notes.append(Note(f"tag {text!r} (confidence {score:.2f}) read as {tool_id}, check it,", x, y))
        return _Tool(etype, x, y, ex, ey, tool_id=tool_id)
    if read:
        notes.append(Note(f"tag {read[0][0]!r} (confidence {read[0][1]:.2f}) not read", x, y))
    cands = _fits(equipment, ex, ey)
    if not cands:
        notes.append(Note(f"outline {ex:.2f} x {ey:.2f} m fits no footprint, skipped,", x, y, "outline", box))
        return None
    if len(cands) > 1:
        notes.append(Note(f"tool fits {' or '.join(cands)}, took {cands[0]},", x, y))
    return _Tool(cands[0], x, y, ex, ey)


def _read_outlines(
    gray: np.ndarray,
    equipment: dict[str, EquipmentType],
    metres_per_px: float | None,
    cleanroom_width_m: float | None,
    ocr: Ocr | None,
    min_tool_area_m2: float,
) -> tuple[_Found, bool]:
    """Every closed outline is a tool, a bay or the cleanroom. Also says
    whether the drawing held nothing else."""
    np, cv2 = _deps()
    gray, angle = _deskew(gray)
    ink = _ink(gray)
    issues: list[str] = []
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
    s = metres_per_px or cleanroom_width_m / (room_px[2] - room_px[0])
    min_px = min_tool_area_m2 / (s * s)
    boxes = [r for r in regions[1:] if (r[2] - r[0]) * (r[3] - r[1]) >= min_px]

    def world(r: tuple) -> Box:
        return (r[0] * s, -r[3] * s, r[2] * s, -r[1] * s)

    # Leaves (no outline inside) are tools; their parents bays. A leaf straight
    # in the cleanroom is a tool outside the bays if its size fits a type,
    # else an empty bay.
    def children(r: tuple) -> list[tuple]:
        return [o for o in boxes if o is not r and _inside(o, r) and not _inside(r, o)]

    tools_px, bays_px = [], []
    empty = 0
    for r in boxes:
        if children(r):
            continue
        parents = [o for o in boxes if o is not r and _inside(r, o)]
        if parents or _fits(equipment, (r[2] - r[0]) * s, (r[3] - r[1]) * s):
            tools_px.append(r)
            if parents:
                bay = min(parents, key=lambda o: (o[2] - o[0]) * (o[3] - o[1]))
                if bay not in bays_px:
                    bays_px.append(bay)
        else:
            bays_px.append(r)
            empty += 1

    tools: list[_Tool] = []
    notes: list[Note] = []
    for r in tools_px:
        size = ((r[2] - r[0]) * s, (r[3] - r[1]) * s)
        at = ((r[0] + r[2]) / 2 * s, -(r[1] + r[3]) / 2 * s)
        crop = _tag_crop(gray, ink, r[4]) if ocr is not None else None
        if tool := _name([] if crop is None else [crop], size, at, equipment, ocr, notes):
            tools.append(tool)
    # a door's arc or an axis through the wall pushes the room's box off its wall
    x0, y0, x1, y1 = (int(round(v)) for v in room_px[:4])
    sides = (ink[y0 - 3 : y0 + 4, x0:x1].any(axis=0), ink[y1 - 3 : y1 + 4, x0:x1].any(axis=0),
             ink[y0:y1, x0 - 3 : x0 + 4].any(axis=1), ink[y0:y1, x1 - 3 : x1 + 4].any(axis=1))  # fmt: skip
    walled = all(len(side) and side.mean() > 0.95 for side in sides)
    clean = walled and not issues and not notes and not empty and len(tools) == len(tools_px)
    return _Found(tools, [world(b) for b in bays_px], world(room_px), s, issues, notes, angle), clean


def _read_lines(
    gray: np.ndarray,
    equipment: dict[str, EquipmentType],
    metres_per_px: float | None,
    cleanroom_width_m: float | None,
    ocr: Ocr | None,
    outlines: _Found | None,
) -> _Found | None:
    """Looks for what should be there, among anything else: rectangles of a
    known footprint, the rectangle around them (the bay) and the one around
    all (the cleanroom). None when no tool is found."""
    if not equipment:
        return None
    angle = skew(_ink(gray))
    gray = _turned(gray, angle)
    ink = _ink(gray)
    sides = sorted({s for eq in equipment.values() for s in eq.footprint_m})

    def off(q: Rect, sizes: Iterable[tuple[float, float]]) -> float:  # from the nearest size
        w, d = q.x1 - q.x0, q.y1 - q.y0
        return min(abs(w - a) / a + abs(d - b) / b for a, b in sizes)

    weights: dict[Rect, float] = {}

    def tools_at(s: float) -> tuple[Lines, list[Rect], float, list[Rect]]:
        """At ``s`` metres per pixel; also how well they fit their footprints,
        one for each tool that fits exactly, and all rectangles they were chosen from."""
        lines = Lines(ink, max(int(0.5 * sides[0] / s), 16))
        sizes = {(a / s, b / s) for eq in equipment.values() for a, b in (eq.footprint_m, eq.footprint_m[::-1])}
        drawn = {q: lines.weight(gray, q) for q in lines.sized(sorted(sizes), FOOTPRINT_TOLERANCE)}
        loose = set()
        for q, spans in lines.cornerless(sorted(sizes), 0.04):
            w = lines.weight(gray, q, spans)
            # whole, but only because an axis runs where the corner is missing
            if q not in drawn or drawn[q] < THINNER * w:
                drawn[q] = w
                loose.add(q)
        rects = list(drawn.items())
        weights.update(drawn)
        # with a dimension line for a side: another one there is drawn heavier
        rects = [(q, w) for q, w in rects if not any(w < THINNER * v and q.overlap(o) > 0.5 for o, v in rects)]
        # lines that run on past the corners: only if drawn as heavily as the other tools
        usual = sorted(w for q, w in rects if q.ends >= 4)
        rects = [(q, w) for q, w in rects if q.ends >= 4 or (usual and w >= THINNER * usual[len(usual) // 2])]
        found: list[Rect] = []
        for q, _ in sorted(
            rects,
            key=lambda r: (
                off(r[0], sizes) > 0.04,
                r[0] in loose,
                r[0].cover < 0.98,
                -r[0].ends,
                off(r[0], sizes),
            ),
        ):
            if all(q.overlap(o) < 0.05 for o in found):
                found.append(q)
        return (
            lines,
            found,
            sum(max(1 - off(q, sizes) / FOOTPRINT_TOLERANCE, 0.0) for q in found),
            [q for q, _ in rects],
        )

    def walls(lines: Lines, inner: Rect, least: float) -> list[tuple[Rect, float]]:
        """Rectangles around ``inner`` drawn with lines of the least weight, smallest first."""
        found = [(q, lines.weight(gray, q)) for q in lines.around(inner, WALL_COVER, longest=True) if q.ends >= 6]
        found = [r for r in found if r[1] >= least]
        # a row of bay fronts can look like a wall with many openings, whose sides run on
        cover, ends = max((q.cover for q, _ in found), default=0.0), max((q.ends for q, _ in found), default=0)
        found = [(q, w) for q, w in found if q.cover >= cover - 0.12 and q.ends >= ends - 1]
        return sorted(found, key=lambda r: r[0].area)

    if metres_per_px is not None:
        s = metres_per_px
        lines, rects, _, others = tools_at(s)
    else:  # the wall gives the scale: the one at which the tools fit their footprints best
        h, w = ink.shape
        rough = Lines(ink, max(max(h, w) // 150, 24))
        middle = Rect(w / 2 - 1, h / 2 - 1, w / 2 + 1, h / 2 + 1, 8, 1.0)
        s, lines, rects, best, others = 0.0, rough, [], 0.0, []
        widths: list[float] = []
        for q, _ in sorted(walls(rough, middle, 0.0), key=lambda r: -r[1]):
            width = q.x1 - q.x0
            if len(widths) == 6 or any(abs(width - o) < 0.002 * o for o in widths):
                continue
            widths.append(width)
            scale = cleanroom_width_m / width  # type: ignore[operator]
            got = tools_at(scale)
            if got[2] > best:
                s, (lines, rects, best, others) = scale, got
    if not rects:
        return None

    notes: list[Note] = []
    tools: list[_Tool] = []
    kept: list[Rect] = []
    for q in rects:
        size = ((q.x1 - q.x0) * s, (q.y1 - q.y0) * s)
        at = ((q.x0 + q.x1) / 2 * s, -(q.y0 + q.y1) / 2 * s)
        crops = tag_crops(gray, lines, q, int(0.6 / s)) if ocr is not None else []
        if ocr is not None and not crops:
            notes.append(Note("no tag in the tool", *at))
        if tool := _name(crops, size, at, equipment, ocr, notes):
            if tool.tool_id:
                # the tag says which footprint: another rectangle here may have just that one
                sizes = [(a / s, b / s) for f in [equipment[tool.etype].footprint_m] for a, b in (f, f[::-1])]
                if off(q, sizes) > 0.04:
                    near = [o for o in others if o.overlap(q) > 0.5 and off(o, sizes) <= 0.04]
                    q = min(near, key=lambda o: off(o, sizes), default=q)
                    tool.x, tool.y = (q.x0 + q.x1) / 2 * s, -(q.y0 + q.y1) / 2 * s
                    tool.ex, tool.ey = (q.x1 - q.x0) * s, (q.y1 - q.y0) * s
            tools.append(tool)
            kept.append(q)

    if not kept:
        return None
    # what is left of a tool set right by its tag: no tag, and across another tool
    named = [q for q, t in zip(kept, tools, strict=True) if t.tool_id]
    real = [t.tool_id is not None or all(q.overlap(o) < 0.05 for o in named) for q, t in zip(kept, tools, strict=True)]
    kept, tools = (
        [q for q, ok in zip(kept, real, strict=True) if ok],
        [t for t, ok in zip(tools, real, strict=True) if ok],
    )
    # a tag that lost a figure reads as surely as a whole one
    figures = [len(t.tool_id.rpartition("-")[2]) for t in tools if t.tool_id]
    usual = max(set(figures), key=figures.count) if figures else 0
    for t in tools:
        if t.tool_id and len(t.tool_id.rpartition("-")[2]) < usual:
            notes.append(Note(f"{t.tool_id} has fewer figures than the other tags, check it,", t.x, t.y))

    def world(r: Rect) -> Box:
        return (r.x0 * s, -r.y1 * s, r.x1 * s, -r.y0 * s)

    def hull(rs: list[Rect]) -> Rect:
        return Rect(min(r.x0 for r in rs), min(r.y0 for r in rs), max(r.x1 for r in rs), max(r.y1 for r in rs), 8, 1.0)

    issues: list[str] = []
    # a wall is drawn at least as heavily as the tools; axes and dimension lines are not
    drawn = sorted(weights[q] for q in kept)
    rooms = walls(lines, hull(kept), THINNER * drawn[len(drawn) // 2])
    room = rooms[0][0] if rooms else None
    bays: list[Rect] = []
    inside: list[list[Rect]] = []

    def fits_in(bay: Rect, b: Rect, strips: list[float] | None) -> bool:
        k, width = bay.other_side(b), bay.beside(b)
        if strips is None:
            return not any(b.holds(q) and abs(b[k] - q[k]) <= 3 for q in kept)
        return any(abs(width - w) <= 0.1 / s for w in strips)

    def bays_around(q: Rect) -> list[Rect]:
        around = [
            b
            for b in lines.around(q, COVER)
            if b.area > 1.05 * q.area and not b.extends(q) and (room is None or b.area < 0.9 * room.area)
        ]
        # Dimension lines beside a bay or a tool close larger and smaller
        # rectangles; they are thinner than walls, or run on past the corners.
        weights = [lines.weight(gray, b) for b in around]
        heavy = [b for b, w in zip(around, weights, strict=True) if w >= THINNER * max(weights)]
        return [b for b in heavy if b.cover >= max(o.cover for o in heavy) - 0.03]

    for q in kept:
        if not any(b.holds(q) for b in bays) and (whole := bays_around(q)):
            bays.append(min(whole, key=lambda b: (-b.ends, b.area)))
            inside.append([b for b in whole if b is not bays[-1]])
    # Drawn as heavily as the walls, a dimension line still leaves the bay itself
    # beside it. But a tool's edge that an axis or an extension line carries on
    # across the bay looks the same: there, other bays must have theirs as far out.
    beside: set[int] = set()
    strips: list[float] = []
    for sure in (True, False):
        if not sure and not strips:
            # tools along that wall in every bay: the same strip left or right of half of them
            # (not in front or behind, where one axis can touch the tools of all bays)
            seen = [
                {round(bay.beside(b) * s / 0.1) for b in rest if bay.extends(b) and bay.other_side(b) in (0, 2)}
                for bay, rest in zip(bays, inside, strict=True)
            ]
            for w in {w for widths in seen for w in widths if w * 0.1 <= DIMENSION_M}:
                if len(bays) >= 4 and 2 * sum(w in widths for widths in seen) >= len(bays):
                    strips.append(w * 0.1 / s)
        for i, rest in enumerate(inside):
            if not sure and beside and i not in beside:
                # the first tool may have been taken with its own dimension line: ask the others in the bay
                rest += [b for q in kept if bays[i].holds(q) for b in bays_around(q) if b not in rest]
            while True:
                near = [b for b in rest if bays[i].extends(b) and bays[i].beside(b) <= DIMENSION_M / s]
                near = [b for b in near if fits_in(bays[i], b, None if sure else strips)]
                if not near:
                    break
                inner = min(near, key=lambda b: b.area)
                if sure:
                    strips.append(bays[i].beside(inner))
                bays[i] = inner
                beside.add(i)
    for k, q in enumerate(kept):  # a tool across its bay's wall: the same size inside it
        size = [(q.x1 - q.x0, q.y1 - q.y0)]
        if home := [b for b in bays if b.overlap(q) > 0.5 and not b.holds(q)]:
            near = [o for o in others if home[0].holds(o) and o.overlap(q) > 0.5 and off(o, size) <= 0.04]
            if near:
                kept[k] = q = max(near, key=lambda o: o.cover)
                tools[k].x, tools[k].y = (q.x0 + q.x1) / 2 * s, -(q.y0 + q.y1) / 2 * s
    if len(beside) > len(bays) / 2:
        for i, b in enumerate(bays):
            if i not in beside:
                text = "bay has no dimension line beside it as the others have, check its size,"
                notes.append(Note(text, (b.x0 + b.x1) / 2 * s, -(b.y0 + b.y1) / 2 * s, "bay", world(b)))
    for bay, rest in zip(bays, inside, strict=True):
        for b in rest:
            if bay.extends(b) and bay.beside(b) <= DIMENSION_M / s:
                at = ((b.x0 + b.x1) / 2 * s, -(b.y0 + b.y1) / 2 * s)
                text = f"bay may be {bay.beside(b) * s:.2f} m {SIDES[bay.other_side(b)]}, check it,"
                notes.append(Note(text, *at, "bay", world(b)))
    if beside:
        issues.append(
            f"{len(beside)} of {len(bays)} bays have a line as heavy as their walls up to {DIMENSION_M:g} m outside, "
            "taken for a dimension line"
        )
    if room is None:
        issues.append("no outline encloses the others; their extent stands for the cleanroom")
        room = hull(kept + bays)
    # empty bays: closed outlines that are true rectangles, in the room and apart from the other bays
    for x0, y0, x1, y1 in outlines.bays if outlines else []:
        e = Rect(x0 / outlines.scale, -y1 / outlines.scale, x1 / outlines.scale, -y0 / outlines.scale, 8, 1.0)  # type: ignore[union-attr]
        if room.holds(e) and not any(e.overlap(o) > 0.05 for o in kept + bays):
            inner = Rect(e.x0 + 3, e.y0 + 3, e.x1 - 3, e.y1 - 3, 8, 1.0)
            bays += [b for b in lines.around(inner, COVER) if b.ends == 8 and b.area < 1.1 * e.area][:1]

    return _Found(tools, [world(b) for b in bays], world(room), s, issues, notes, angle)


def _read_names(
    img: np.ndarray, equipment: dict[str, EquipmentType], s: float, page: Callable[[np.ndarray], list[Word]]
) -> _Found | None:
    """Reads the text first: the tools are the outlines with a type's name in
    or beside them. None when there is none."""
    _, cv2 = _deps()

    def gray_of(image: np.ndarray) -> np.ndarray:
        return cv2.cvtColor(image, cv2.COLOR_RGB2GRAY) if image.ndim == 3 else image

    gray = gray_of(img)
    angle = skew(faint_ink(gray))
    gray = _turned(gray, angle)
    found, left = find_tools(gray, equipment, s, page(cv2.cvtColor(gray, cv2.COLOR_GRAY2BGR)))
    tools: list[_Tool] = []
    notes: list[Note] = []
    for p in found:
        q = p.rect
        x, y, ex, ey = (q.x0 + q.x1) / 2 * s, -(q.y0 + q.y1) / 2 * s, (q.x1 - q.x0) * s, (q.y1 - q.y0) * s
        box = (q.x0 * s, -q.y1 * s, q.x1 * s, -q.y0 * s)
        if p.text is None:
            fits = " or ".join([p.etype, *p.others][:3])
            text = f"outline {ex:.2f} x {ey:.2f} m without a name, may be {fits}, left out,"
            notes.append(Note(text, x, y, "outline", box))
            continue
        if not p.inside:
            notes.append(Note(f"{p.etype} named by the text {p.text!r} beside it, check it,", x, y))
        elif p.alike < SURE_NAME:
            notes.append(Note(f"text {p.text!r} read as {p.etype}, check it,", x, y))
        tools.append(_Tool(p.etype, x, y, ex, ey))
    if not tools:
        return None
    for b in left:
        x0, y0, x1, y1 = b.box
        text, box = f"no outline of its size found for the name {b.text!r}", (x0 * s, -y1 * s, x1 * s, -y0 * s)
        notes.append(Note(text, (x0 + x1) / 2 * s, -(y0 + y1) / 2 * s, "name", box))
    room = (
        min(t.x - t.ex / 2 for t in tools), min(t.y - t.ey / 2 for t in tools),
        max(t.x + t.ex / 2 for t in tools), max(t.y + t.ey / 2 for t in tools),
    )  # fmt: skip
    return _Found(tools, [], room, s, ["the tools' extent stands for the cleanroom"], notes, angle)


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
    method: Literal["auto", "outlines", "lines", "names"] = "auto",
) -> FloorPlan:
    """Reads a black-on-white floor plan (a path or an image array). Give the
    scale as ``metres_per_px`` or as the cleanroom's inner width
    ``cleanroom_width_m``. ``ocr="auto"`` uses RapidOCR when it is installed;
    ``None`` takes the types from the footprints alone.

    ``method="outlines"`` takes every closed outline for a tool, a bay or the
    cleanroom; ``"lines"`` looks for rectangles of the known footprints among
    hatching, dimension lines, axes and symbols; ``"names"`` looks for the
    types' names (:attr:`EquipmentType.name` or the id), with no numbers needed,
    and the outline of a fitting footprint around or beside each, also in thin and
    broken lines. It needs OCR and ``metres_per_px``, and finds no bays.
    ``"auto"`` takes the outlines when the drawing holds nothing else, else
    whichever of the first two finds more tools, and the names when most
    of those tools have no tag and more have a name."""
    _, cv2 = _deps()
    img = _load(image)
    gray = cv2.cvtColor(img, cv2.COLOR_RGB2GRAY) if img.ndim == 3 else img
    issues: list[str] = []
    if ocr == "auto":
        ocr = rapid_ocr()
        if ocr is None:
            issues.append("no OCR engine (pip install wafertwin[ocr]); tool types from footprints")
    if metres_per_px is None and cleanroom_width_m is None:
        raise ValueError("give metres_per_px or cleanroom_width_m for the scale")

    found, clean = None, False
    page = getattr(ocr, "page", None)
    if method == "names":
        if page is None or metres_per_px is None:
            raise ValueError("method 'names' needs metres_per_px and an OCR engine that reads pages (wafertwin[ocr])")
        found = _read_names(img, equipment, metres_per_px, page)
        if found is None:
            raise ValueError("no outline with the name of an equipment type found")
    if method in ("auto", "outlines"):
        try:
            found, clean = _read_outlines(gray, equipment, metres_per_px, cleanroom_width_m, ocr, min_tool_area_m2)
        except ValueError:
            if method == "outlines":
                raise
    if method in ("auto", "lines") and not clean:
        other = _read_lines(gray, equipment, metres_per_px, cleanroom_width_m, ocr, found)
        if other and (found is None or len(other.tools) >= len(found.tools)):
            found = other
    if method == "auto" and page is not None and metres_per_px is not None:
        tagged = sum(t.tool_id is not None for t in found.tools) if found else 0
        if found is None or 2 * tagged < len(found.tools) or not found.tools:
            other = _read_names(img, equipment, metres_per_px, page)
            if other and len(other.tools) > tagged:
                found = other
    if found is None:
        raise ValueError("no closed outlines found")
    plan = assemble(
        found.tools, found.bays, found.room, equipment=equipment, site_id=site_id, snap_m=snap_m,
        scale=found.scale, issues=issues + found.issues, notes=found.notes,
    )  # fmt: skip
    if ocr is not None:
        for line, ids in numbering(plan.layout.placements):
            plan.issues.append(line)
            flag(plan.marks, line, ids)
    plan.image_px, plan.turned_deg = (gray.shape[1], gray.shape[0]), found.turned
    return plan


@dataclass(frozen=True)
class Clutter:
    """What :func:`render_scan` draws besides the outlines and tags, as CAD
    drawings have it: to test a reader with."""

    #: Distance of the hatch lines in the tools, metres (0: none).
    hatch_m: float = 0.0
    #: Angle of the hatching, degrees; every other tool type gets its mirror image.
    hatch_deg: float = 45.0
    #: Leaves the hatching out behind the tag, as CAD programs do.
    hatch_clear: bool = True
    #: Dimension lines with extension lines, arrows and figures, at bays and tools.
    dimensions: bool = False
    #: Width of the dimension lines and axes, pixels (walls of bays and tools: 2).
    line_px: int = 1
    #: Dash-dotted axes every so many metres through the whole plan (0: none).
    axes_m: float = 0.0
    #: Columns, 0.6 m squares where the axes cross (not on a tool).
    columns: bool = False
    #: Doors: openings in the cleanroom's wall with a leaf and an arc.
    doors: bool = False
    #: A frame around the sheet with a title block.
    frame: bool = False

    #: Outline of the tools within their footprint: ``rounded`` corners, ``cut``
    #: ones, a corner left out (``notched``), a narrower front (``stepped``), or
    #: one after the other by equipment type (``mixed``, plain ones too).
    outline: Literal["plain", "rounded", "cut", "notched", "stepped", "mixed"] = "plain"

    @classmethod
    def all(cls) -> Clutter:
        return cls(hatch_m=0.25, dimensions=True, axes_m=6.0, columns=True, doors=True, frame=True)


def _shape(outline: str, n: int, ex: float, ey: float) -> list[tuple[float, float]]:
    """Corners of a tool's outline about its centre, metres."""
    if outline == "mixed":
        outline = ("plain", "rounded", "notched", "cut", "stepped")[n % 5]
    a, b = ex / 2, ey / 2
    r = 0.15 * min(ex, ey)
    if outline == "rounded":
        mid = ((a - r, b - r, 0), (-a + r, b - r, 90), (-a + r, -b + r, 180), (a - r, -b + r, 270))
        turn = [(x, y, math.radians(q + k)) for x, y, q in mid for k in range(0, 91, 10)]
        return [(x + r * math.cos(w), y + r * math.sin(w)) for x, y, w in turn]
    if outline == "cut":
        return [(a, b - r), (a - r, b), (r - a, b), (-a, b - r), (-a, r - b), (r - a, -b), (a - r, -b), (a, r - b)]
    if outline == "notched":
        return [(a, 0.4 * b), (0.3 * a, 0.4 * b), (0.3 * a, b), (-a, b), (-a, -b), (a, -b)]
    if outline == "stepped":
        return [(a, b), (-a, b), (-a, -0.4 * b), (-0.6 * a, -0.4 * b), (-0.6 * a, -b), (0.6 * a, -b),
                (0.6 * a, -0.4 * b), (a, -0.4 * b)]  # fmt: skip
    return [(a, b), (-a, b), (-a, -b), (a, -b)]


def render_scan(
    layout: Layout,
    equipment: dict[str, EquipmentType],
    *,
    site: SiteSpec | None = None,
    tool_groups: Sequence[ToolGroup] = (),
    px_per_m: float = 40.0,
    margin_m: float = 5.0,
    tags: bool = True,
    clutter: Clutter | None = None,
) -> np.ndarray:
    """Draws a layout as a black line drawing (an RGB array) to the convention
    :func:`read_scan` reads: wall, bay and tool outlines, each tool's id
    written inside it, bay names behind the bays, and the ``clutter`` asked for."""
    np, cv2 = _deps()
    left = min((b.x_m for b in layout.bays), default=0.0) - margin_m
    front = min((b.y_m for b in layout.bays), default=0.0) - margin_m
    if site is not None:
        width, length = site.cleanroom_width_m, site.cleanroom_length_m
    else:
        width = max((b.x_m + b.width_m for b in layout.bays), default=0.0) + margin_m - left
        length = max((b.y_m + b.length_m for b in layout.bays), default=0.0) + margin_m - front
    cl = clutter or Clutter()
    pad = 30 + (int(3.5 * px_per_m) if cl.axes_m or cl.frame or cl.doors else 0)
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

    def line(x0: float, y0: float, x1: float, y1: float, t: int = cl.line_px, color: tuple = black) -> None:
        cv2.line(img, px(x0, y0), px(x1, y1), color, t, cv2.LINE_AA if x0 != x1 and y0 != y1 else cv2.LINE_8)

    def dimension(x0: float, y0: float, x1: float, y1: float, off: float) -> None:
        # from (x0, y0) to (x1, y1), axis-parallel, drawn `off` to its right (along y) or below (along x)
        up = x0 == x1
        dx, dy = (off, 0.0) if up else (0.0, -off)
        sx, sy = (0.1, 0.0) if up else (0.0, -0.1)
        for x, y in ((x0, y0), (x1, y1)):
            line(x + sx, y + sy, x + dx + sx, y + dy + sy)
        line(x0 + dx, y0 + dy, x1 + dx, y1 + dy)
        for x, y, d in ((x0 + dx, y0 + dy, 1), (x1 + dx, y1 + dy, -1)):
            a = (0.0, 0.2 * d) if up else (0.2 * d, 0.0)
            n = (0.05, 0.0) if up else (0.0, 0.05)
            tip = [px(x, y), px(x + a[0] + n[0], y + a[1] + n[1]), px(x + a[0] - n[0], y + a[1] - n[1])]
            cv2.fillPoly(img, [np.array(tip)], black)
        cx, cy = px((x0 + x1) / 2 + dx, (y0 + y1) / 2 + dy)
        figure = f"{abs(x1 - x0) + abs(y1 - y0):.2f}"
        text(figure, cx + (20 if up else 0), cy - (0 if up else 10), 1.2 * px_per_m, 0.9 * px_per_m)

    rect(left, front, left + width, front + length, 4)
    if cl.doors:
        for x in (left + 0.15 * width, left + 0.6 * width):  # in the front wall, opening outwards
            line(x, front, x + 1.5, front, 6, (255, 255, 255))
            line(x, front, x, front - 1.5, 2)
            cv2.ellipse(img, px(x, front), (int(1.5 * px_per_m),) * 2, 0, 0, 90, black, 1, cv2.LINE_AA)
    if cl.frame:
        h_px, w_px = img.shape[:2]
        cv2.rectangle(img, (12, 12), (w_px - 13, h_px - 13), black, 3)
        bw, bh = int(8 * px_per_m), int(2 * px_per_m)
        for k in range(2):
            y1 = h_px - 13 - k * bh // 2
            cv2.rectangle(img, (w_px - 13 - bw, y1 - bh // 2), (w_px - 13, y1), black, 2)
            text(("SCALE 1:100", "FLOOR PLAN LEVEL-02")[k], w_px - 13 - bw // 2, y1 - bh // 4, bw, bh)
    for b in layout.bays:
        rect(b.x_m, b.y_m, b.x_m + b.width_m, b.y_m + b.length_m, 2)
        c, r = px(b.x_m + b.width_m / 2, b.y_m + b.length_m + 0.6)
        text(b.id, c, r, b.width_m * px_per_m, 0.8 * px_per_m / 0.35)
    type_of = {g.id: g.equipment_type for g in tool_groups}
    for p in layout.placements:
        w, d = equipment[type_of.get(p.tool_group, p.tool_group)].footprint_m
        ex, ey = (d, w) if p.rotation_deg % 180 == 90 else (w, d)
        if cl.hatch_m:
            etype = type_of.get(p.tool_group, p.tool_group)
            deg = cl.hatch_deg if list(equipment).index(etype) % 2 == 0 else 180 - cl.hatch_deg
            (a0, b0), (a1, b1) = px(p.x_m - ex / 2, p.y_m + ey / 2), px(p.x_m + ex / 2, p.y_m - ey / 2)
            cell = np.full((b1 - b0 + 1, a1 - a0 + 1, 3), 255, np.uint8)
            ux, uy = math.cos(math.radians(deg)), -math.sin(math.radians(deg))
            far, step = float(sum(cell.shape[:2])), cl.hatch_m * px_per_m
            for k in range(-int(far / step), int(far / step) + 1):
                mx, my = -uy * k * step, ux * k * step
                ends = [(int(round(16 * (mx + q * ux))), int(round(16 * (my + q * uy)))) for q in (-far, far)]
                cv2.line(cell, ends[0], ends[1], black, 1, cv2.LINE_AA, 4)
            if tags and cl.hatch_clear:
                blank = np.zeros_like(cell)
                full, img = img, blank + 255
                text(p.tool_id, (a1 - a0) // 2, (b1 - b0) // 2, ex * px_per_m, ey * px_per_m)
                ys, xs = np.nonzero(img[:, :, 0] < 255)
                img = full
                cell[max(ys.min() - 4, 0) : ys.max() + 5, max(xs.min() - 4, 0) : xs.max() + 5] = 255
            shape = _shape(cl.outline, list(equipment).index(etype), ex, ey)
            inside = np.zeros(cell.shape[:2], np.uint8)
            cv2.fillPoly(inside, [np.array([px(p.x_m + u, p.y_m + v) for u, v in shape]) - (a0, b0)], 1)
            cell[inside == 0] = 255
            img[b0 : b1 + 1, a0 : a1 + 1] = np.minimum(img[b0 : b1 + 1, a0 : a1 + 1], cell)
        shape = _shape(cl.outline, list(equipment).index(type_of.get(p.tool_group, p.tool_group)), ex, ey)
        corners = np.array([px(p.x_m + u, p.y_m + v) for u, v in shape])
        cv2.polylines(img, [corners], True, black, 2)
        if tags:
            c, r = px(p.x_m, p.y_m)
            text(p.tool_id, c, r, ex * px_per_m, ey * px_per_m)
        if cl.dimensions:
            dimension(p.x_m + ex / 2, p.y_m - ey / 2, p.x_m + ex / 2, p.y_m + ey / 2, 0.5)
    if cl.dimensions:
        for b in layout.bays:
            dimension(b.x_m, b.y_m, b.x_m + b.width_m, b.y_m, 1.2)
            dimension(b.x_m + b.width_m, b.y_m, b.x_m + b.width_m, b.y_m + b.length_m, 1.2)
    if cl.axes_m:
        nx, ny = int(width / cl.axes_m), int(length / cl.axes_m)
        xs_m = [left + (k + 0.5) * cl.axes_m for k in range(nx)]
        ys_m = [front + (k + 0.5) * cl.axes_m for k in range(ny)]
        pattern = ((0.0, 1.2), (1.4, 1.5), (1.7, 2.9), (3.1, 3.2))  # dash, dot, dash, dot of each 3.4 m

        def axis(at: float, lo: float, hi: float, up: bool) -> None:
            q = lo
            while q < hi:
                for u, v in pattern:
                    a, b = min(q + u, hi), min(q + v, hi)
                    line(*((at, a, at, b) if up else (a, at, b, at)))
                q += 3.4

        for k, x in enumerate(xs_m):
            axis(x, front - 1.0, front + length + 1.5, True)
            c, r = px(x, front + length + 2.1)
            cv2.circle(img, (c, r), int(0.6 * px_per_m), black, 1, cv2.LINE_AA)
            text(str(k + 1), c, r, 0.8 * px_per_m, 1.6 * px_per_m)
        for k, y in enumerate(ys_m):
            axis(y, left - 1.5, left + width + 1.0, False)
            c, r = px(left - 2.1, y)
            cv2.circle(img, (c, r), int(0.6 * px_per_m), black, 1, cv2.LINE_AA)
            text(chr(65 + k), c, r, 0.8 * px_per_m, 1.6 * px_per_m)
        if cl.columns:
            boxes = []
            for p in layout.placements:
                w, d = equipment[type_of.get(p.tool_group, p.tool_group)].footprint_m
                half = max(w, d) / 2 + 0.3
                boxes.append((p.x_m, p.y_m, half))
            for x in xs_m:
                for y in ys_m:
                    if not any(abs(x - bx) < h and abs(y - by) < h for bx, by, h in boxes):
                        rect(x - 0.3, y - 0.3, x + 0.3, y + 0.3, 2)
                        line(x - 0.3, y - 0.3, x + 0.3, y + 0.3)
                        line(x - 0.3, y + 0.3, x + 0.3, y - 0.3)
    return img


__all__ = ["Clutter", "Ocr", "parse_tag", "rapid_ocr", "read_scan", "render_scan"]
