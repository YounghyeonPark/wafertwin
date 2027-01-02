"""What a reader found, drawn over the image it was read from, to check by eye.

:func:`draw_findings` takes the image given to ``read_floorplan`` or
``read_scan`` and the plan that came back. The drawing turns pale; on it:

- blue: tools without an issue, with their id;
- orange: tools with an issue;
- magenta, dashed: outlines left out of the plan, names no outline was found
  for (underlined), and other places an issue is about (a cross);
- grey, dashed: bays (orange when they have an issue).

Each mark has its id, for a file of corrections (:mod:`.corrections`), and the
pale grid counts the image's pixels for it. The numbers in brackets are those of the list under the drawing: the plan's
issues in their order, from 1. A scan the reader had to turn stays as it is;
the marks are turned instead.

Needs the ``image`` extra (NumPy, OpenCV).
"""

from __future__ import annotations

import textwrap
from collections import Counter
from collections.abc import Sequence
from pathlib import Path
from typing import TYPE_CHECKING

from .corrections import reading_id
from .floorplan import FloorPlan, Mark, Rgb, _deps, _load

if TYPE_CHECKING:
    import numpy as np

READ: Rgb = (0, 90, 200)
CHECK: Rgb = (215, 95, 0)
LEFT_OUT: Rgb = (185, 0, 140)
BAY: Rgb = (110, 110, 110)
TEXT: Rgb = (30, 30, 30)
GRID: Rgb = (222, 228, 222)

#: Width the sizes of text and lines are given for, pixels.
WIDTH = 2400


def _colour(m: Mark) -> Rgb:
    if m.kind in ("tool", "bay"):
        return CHECK if m.issues else READ if m.kind == "tool" else BAY
    return LEFT_OUT


def draw_findings(
    image: str | Path | np.ndarray, plan: FloorPlan, *, issues: Sequence[str] | None = None
) -> np.ndarray:
    """The image with what was read from it, and the numbered issues below (an
    RGB array; ``floorplan.write_png`` writes it). ``issues`` are the lines to
    list, by default ``plan.issues``; ``plan.issues + check_plan(plan, ...)``
    lists those of the check too. A small image is enlarged, so that the
    marks' text is small beside the drawing's own."""
    np, cv2 = _deps()
    img = _load(image)
    if plan.image_px is None:
        raise ValueError("the plan was not read from an image")
    w, h = plan.image_px
    if (img.shape[1], img.shape[0]) != (w, h):
        raise ValueError(f"the plan was read from an image of {w} x {h} pixels, not {img.shape[1]} x {img.shape[0]}")
    lines = list(plan.issues if issues is None else issues)
    number: dict[str, int] = {}
    for n, text in enumerate(lines, start=1):
        number.setdefault(text, n)

    zoom = max(1.0, WIDTH / w)
    gray = cv2.cvtColor(img, cv2.COLOR_RGB2GRAY)
    gray = cv2.resize(gray, None, fx=zoom, fy=zoom, interpolation=cv2.INTER_CUBIC)
    high, wide = gray.shape
    out = cv2.cvtColor((255 - (255 - gray.astype(np.float32)) * 0.55).astype(np.uint8), cv2.COLOR_GRAY2RGB)
    ink = cv2.integral((gray < 0.75 * float(np.median(gray))).astype(np.uint8))

    unit = wide / WIDTH
    thin, thick = max(1, round(1.5 * unit)), max(2, round(3 * unit))
    font, size, stroke = cv2.FONT_HERSHEY_SIMPLEX, 0.42 * unit, max(1, round(unit))
    back = cv2.invertAffineTransform(cv2.getRotationMatrix2D((w / 2, h / 2), plan.turned_deg, 1.0))
    (ox, oy), s = plan.origin_m, plan.metres_per_unit

    def corners(m: Mark) -> np.ndarray:
        """The box in the picture, from its upper left corner clockwise."""
        x0, y0, x1, y1 = ((v + o) / s for v, o in zip(m.box, (ox, oy, ox, oy), strict=True))
        straight = np.array([(x0, -y1, 1), (x1, -y1, 1), (x1, -y0, 1), (x0, -y0, 1)])
        return straight @ back.T * zoom

    def line(a: np.ndarray, b: np.ndarray, colour: Rgb, t: int, dash: float = 0.0) -> None:
        length = float(np.hypot(*(b - a)))
        n = max(1, round(length / (2 * dash))) if dash else 1
        for k in range(n):
            p, q = a + (b - a) * k / n, a + (b - a) * ((k + 0.55) / n if dash else 1.0)
            cv2.line(out, tuple(np.rint(p).astype(int).tolist()), tuple(np.rint(q).astype(int).tolist()), colour, t,
                     cv2.LINE_AA)  # fmt: skip

    # The grid: pixels of the image, as corrections give them.
    step = next(k for k in (10, 20, 50, 100, 200, 500, 1000, 2000, 5000) if k * zoom >= 90 * unit or k == 5000)
    for across in (True, False):
        for v in range(step, w if across else h, step):
            at = round((v + 0.5) * zoom)
            part = out[:, at : at + stroke] if across else out[at : at + stroke]
            part[:] = np.minimum(part, GRID)
            spot = (at + 3 * stroke, round(12 * unit)) if across else (2 * stroke, at - 2 * stroke)
            cv2.putText(out, str(v), spot, font, 0.8 * size, BAY, stroke, cv2.LINE_AA)

    marks = sorted(plan.marks, key=lambda m: ("bay", "outline", "place", "name", "tool").index(m.kind))
    boxes = [(m, corners(m)) for m in marks]
    for m, c in boxes:
        colour = _colour(m)
        if m.kind == "name":
            line(c[3], c[2], colour, thick)
        elif m.kind == "place":
            arm = np.array([8.0, 8.0]) * unit
            line(c[0] - arm, c[0] + arm, colour, thick)
            line(c[0] - arm * (1, -1), c[0] + arm * (1, -1), colour, thick)
        else:
            dash = 0.0 if m.kind == "tool" else (12 if m.kind == "bay" else 7) * unit
            for a, b in zip(c, np.roll(c, -1, axis=0), strict=True):
                line(a, b, colour, thin if m.kind == "bay" or colour == READ else thick, dash)

    # Labels where they cover least of the drawing and no other label; the
    # tools' first, as they stand closest.
    placed: list[tuple[int, int, int, int]] = []
    for m, c in reversed(boxes):
        about = sorted({number[t] for t in m.issues if t in number})
        label = " ".join([m.id or ""] + ([f"[{','.join(map(str, about))}]"] if about else [])).strip()
        label = label.encode("ascii", "replace").decode()  # the font has no more
        if not label:
            continue
        (tw, th), low = cv2.getTextSize(label, font, size, stroke)
        tw, th, gap = tw + 4 * stroke, th + low + 2 * stroke, thick + 1
        (x0, y0), (x1, y1) = (np.rint(v).astype(int).tolist() for v in (c.min(axis=0), c.max(axis=0)))
        places = [
            (x0 + gap, y0 + gap), (x1 - gap - tw, y0 + gap), (x0 + gap, y1 - gap - th), (x1 - gap - tw, y1 - gap - th),
            (x0, y0 - gap - th), (x0, y1 + gap), (x1 + gap, y0), (x0 - gap - tw, y0),
            (x1 - tw, y0 - gap - th), (x1 - tw, y1 + gap), (x1 + gap, y1 - th), (x0 - gap - tw, y1 - th),
        ]  # fmt: skip

        def cost(k: int, at: tuple[int, int], tw: int = tw, th: int = th, inner: bool = x1 - x0 > tw) -> float:
            x, y = at
            if x < 0 or y < 0 or x + tw > wide or y + th > high:
                return 1e9
            covered = int(ink[y + th, x + tw]) - int(ink[y, x + tw]) - int(ink[y + th, x]) + int(ink[y, x])
            others = sum(
                max(0, min(x + tw, c) - max(x, a)) * max(0, min(y + th, d) - max(y, b)) for a, b, c, d in placed
            )
            return covered + 20 * others + 0.002 * tw * th * k + (0 if k < 4 and inner else 0.03 * tw * th)

        k = min(range(len(places)), key=lambda k: cost(k, places[k]))
        x, y = max(0, min(places[k][0], wide - tw)), max(0, min(places[k][1], high - th))
        placed.append((x, y, x + tw, y + th))
        patch = out[y : y + th, x : x + tw]
        patch[:] = (0.25 * patch + 0.75 * 255).astype(np.uint8)
        cv2.putText(out, label, (x + 2 * stroke, y + th - low - stroke), font, size, _colour(m), stroke, cv2.LINE_AA)

    # The key and the list, in columns of about a hundred characters.
    kinds = Counter((m.kind, _colour(m)) for m in marks)
    left = sum(n for (kind, _), n in kinds.items() if kind in ("outline", "name", "place"))
    key = [
        (READ, f"tools without an issue: {kinds['tool', READ]}"),
        (CHECK, f"tools to check: {kinds['tool', CHECK]}"),
        (LEFT_OUT, f"places not in the plan: {left}"),
        (BAY, f"bays: {len(plan.layout.bays)}"),
        (BAY, "corrected" if plan.reading and plan.reading.corrected else f"reading: {reading_id(plan)}"),
    ]
    size, edge = 0.5 * unit, round(24 * unit)
    (char, _), _ = cv2.getTextSize("n" * 100, font, size, stroke)
    row = round(22 * unit)
    columns = 2 if len(lines) > 12 else 1
    width = (wide - edge) // columns - edge
    of_line = {t: _colour(m) for m in reversed(marks) for t in m.issues}
    rows: list[tuple[str, str, Rgb]] = []
    for n, text in enumerate(lines, start=1):
        text = text.encode("ascii", "replace").decode()
        for k, part in enumerate(textwrap.wrap(text, max(20, int((width - 50 * unit) / (char / 100)))) or [""]):
            rows.append((str(n) if k == 0 else "", part, of_line.get(lines[n - 1], TEXT)))
    deep = -(-len(rows) // columns)
    panel = np.full((2 * edge + (deep + 2) * row, wide, 3), 255, np.uint8)
    panel[: max(1, stroke)] = BAY
    x = edge
    for colour, text in key:
        cv2.putText(panel, text, (x, edge + row // 2), font, size, colour, max(stroke, thin), cv2.LINE_AA)
        x += cv2.getTextSize(text, font, size, thin)[0][0] + 2 * edge
    for k, (n, text, colour) in enumerate(rows):
        x, y = edge + k // max(deep, 1) * (width + edge), edge + (2 + k % max(deep, 1)) * row
        cv2.putText(panel, n, (x, y), font, size, colour, stroke, cv2.LINE_AA)
        cv2.putText(panel, text, (x + round(50 * unit), y), font, size, TEXT, stroke, cv2.LINE_AA)
    return np.vstack([out, panel])


__all__ = ["draw_findings"]
