"""Rectangles in a cluttered line drawing, for :mod:`.scan`.

Outlines are axis-parallel and long. Opening the ink with long thin kernels
keeps them and drops text, hatching, arcs and arrowheads. Dimension lines and
solid axes stay; they are told from outlines by their weight (walls are drawn
heavier) and by how the lines end: an outline's sides end at its corners, a
line that only crosses goes on. Dashed axes do not cover a side.
"""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property
from typing import TYPE_CHECKING, NamedTuple

from .floorplan import _deps

if TYPE_CHECKING:
    import numpy as np

#: Share of a side that must be inked.
COVER = 0.93
#: The same for the cleanroom, whose wall has doors.
WALL_COVER = 0.7
#: Least share of a side that a tool with cut, rounded or stepped corners keeps.
LOOSE = 0.5
#: Largest share of the footprint one missing corner takes.
CORNER = 0.2
#: Pixels a line may lie off its mean position (a rest of skew, noise).
BAND = 2

#: A side below this share of another rectangle's line weight is no outline beside it.
THINNER = 0.75


class Rect(NamedTuple):
    """Sides at the middle of their lines, pixels."""

    x0: float
    y0: float
    x1: float
    y1: float
    #: How many of the eight side ends stop at the corner.
    ends: int
    #: The least inked side's share.
    cover: float

    @property
    def area(self) -> float:
        return (self.x1 - self.x0) * (self.y1 - self.y0)

    def other_side(self, o: Rect) -> int:
        """Which side (0-3: x0, y0, x1, y1) lies farthest from ``o``'s."""
        return max(range(4), key=lambda k: abs(self[k] - o[k]))

    def beside(self, o: Rect) -> float:
        """How far the side they do not share lies apart."""
        return max(abs(a - b) for a, b in zip(self[:4], o[:4], strict=True))

    def holds(self, o: Rect, tol: float = 3.0) -> bool:
        return (
            o.x0 >= self.x0 - tol and o.y0 >= self.y0 - tol and o.x1 <= self.x1 + tol and o.y1 <= self.y1 + tol
        )  # fmt: skip

    def extends(self, o: Rect, tol: float = 3.0) -> bool:
        """Holds ``o`` and shares three of its sides: ``o`` and the dimension
        line beside it."""
        return self.holds(o, tol) and sum(abs(a - b) <= tol for a, b in zip(self[:4], o[:4], strict=True)) == 3

    def overlap(self, o: Rect) -> float:
        """Shared area over the smaller one's."""
        w, h = min(self.x1, o.x1) - max(self.x0, o.x0), min(self.y1, o.y1) - max(self.y0, o.y0)
        return max(w, 0.0) * max(h, 0.0) / min(self.area, o.area)


@dataclass
class _Axis:
    """The lines of one direction: positions across, and how far each is
    inked along, as running sums."""

    at: np.ndarray
    lo: np.ndarray
    hi: np.ndarray
    sums: np.ndarray

    def cover(self, k: np.ndarray, a: float | np.ndarray, b: float | np.ndarray) -> np.ndarray:
        """Inked share of the lines k between a and b."""
        np, _ = _deps()
        n = self.sums.shape[1] - 1
        i, j = np.clip(np.rint([a, b]).astype(int), 0, n)
        return (self.sums[k, j] - self.sums[k, i]) / np.maximum(j - i, 1)

    @cached_property
    def inked(self) -> np.ndarray:
        np, _ = _deps()
        return np.diff(self.sums, axis=1) > 0

    def middle(self, k: int, a: float, b: float) -> tuple[int, int] | None:
        """The longest stretch of line k inked between a and b, if it is at
        least LOOSE of it. What an axis in line with the side inks apart from it
        does not count."""
        np, _ = _deps()
        start = int(round(a))
        on = np.flatnonzero(self.inked[k, start : int(round(b)) + 1])
        if not len(on):
            return None
        cuts = np.flatnonzero(np.diff(on) > BAND + 1)
        first, last = on[np.r_[0, cuts + 1]], on[np.r_[cuts, len(on) - 1]]
        i = int(np.argmax(last - first))
        if last[i] - first[i] < LOOSE * (b - a):
            return None
        return start + int(first[i]), start + int(last[i]) + 1

    def stops(self, k: int, a: float, b: float, reach: int) -> int:
        """How many of the ends a, b the line does not run beyond: it breaks off
        within ``reach`` (an extension line leaves a gap to what it measures)."""
        np, _ = _deps()
        inked = np.diff(self.sums[k])
        i, j = int(round(a)), int(round(b))
        before, after = inked[max(i - BAND - reach, 0) : i], inked[j + 1 : j + 1 + BAND + reach]
        return int(len(before) < BAND + reach or not before.all()) + int(len(after) < BAND + reach or not after.all())


def _axis(mask: np.ndarray) -> _Axis:
    """Lines of a mask of horizontal strokes."""
    np, cv2 = _deps()
    n, labels, stats, centres = cv2.connectedComponentsWithStats(mask.astype(np.uint8), connectivity=8)
    strokes = sorted((centres[i][1], int(stats[i][0]), int(stats[i][0] + stats[i][2])) for i in range(1, n))
    # strokes at the same height are one line: what lies between counts as not inked
    lines: list[list[float]] = []
    for y, a, b in strokes:
        if lines and y - lines[-1][0] / lines[-1][1] <= BAND - 0.5:
            last = lines[-1]
            last[0] += y * (b - a)
            last[1] += b - a
            last[2], last[3] = min(last[2], a), max(last[3], b)
        else:
            lines.append([y * (b - a), b - a, a, b])
    at = np.array([ln[0] / ln[1] for ln in lines])
    sums = np.zeros((len(lines), mask.shape[1] + 1), np.int32)
    for k, y in enumerate(at):
        r = int(round(y))
        sums[k, 1:] = np.cumsum(mask[max(r - BAND, 0) : r + BAND + 1].any(axis=0))
    return _Axis(at, np.array([ln[2] for ln in lines]), np.array([ln[3] for ln in lines]), sums)


#: The inked part of the top, bottom, left and right side.
Spans = tuple[tuple[int, int], tuple[int, int], tuple[int, int], tuple[int, int]]


class Lines:
    """The long axis-parallel lines of a drawing."""

    def __init__(self, ink: np.ndarray, length: int) -> None:
        """``length``: shortest line kept, pixels."""
        np, cv2 = _deps()
        u = ink.astype(np.uint8)
        self.ink, self.length = ink, length
        # a line a little askew steps to the next row: thicken it across before opening
        h = cv2.morphologyEx(cv2.dilate(u, np.ones((3, 1), np.uint8)), cv2.MORPH_OPEN, np.ones((1, length), np.uint8))
        v = cv2.morphologyEx(cv2.dilate(u, np.ones((1, 3), np.uint8)), cv2.MORPH_OPEN, np.ones((length, 1), np.uint8))
        self.h_mask, self.v_mask = (h & u) > 0, (v & u) > 0
        self.h, self.v = _axis(self.h_mask), _axis(self.v_mask.T)

    @cached_property
    def rest(self) -> np.ndarray:
        """The ink without the long lines (text, hatching, symbols). Longer ones
        than elsewhere: the bars of neighbouring letters can run together."""
        np, cv2 = _deps()
        n = int(1.4 * self.length)
        h = cv2.morphologyEx(self.h_mask.astype(np.uint8), cv2.MORPH_OPEN, np.ones((1, n), np.uint8))
        v = cv2.morphologyEx(self.v_mask.astype(np.uint8), cv2.MORPH_OPEN, np.ones((n, 1), np.uint8))
        return self.ink & (cv2.dilate(h | v, np.ones((3, 3), np.uint8)) == 0)

    def rect(self, t: int, b: int, le: int, r: int, cover: float) -> Rect | None:
        """The rectangle of two h lines and two v lines, if its sides are inked."""
        x0, x1, y0, y1 = self.v.at[le], self.v.at[r], self.h.at[t], self.h.at[b]
        sides = (
            self.h.cover(t, x0, x1), self.h.cover(b, x0, x1),
            self.v.cover(le, y0, y1), self.v.cover(r, y0, y1),
        )  # fmt: skip
        if min(sides) < cover:
            return None
        reach = max(self.length // 4, 4)
        ends = self.h.stops(t, x0, x1, reach) + self.h.stops(b, x0, x1, reach)
        ends += self.v.stops(le, y0, y1, reach) + self.v.stops(r, y0, y1, reach)
        return Rect(float(x0), float(y0), float(x1), float(y1), ends, float(min(sides)))

    def weight(self, gray: np.ndarray, r: Rect, spans: Spans | None = None) -> float:
        """Ink across the thinnest side, in pixels of black: blur and grey
        edges do not change it. Over nine tenths of the side: an axis can run on
        from a tool's edge. ``spans``: the inked part of each side (top, bottom,
        left, right) of an outline without its corners. Dimension lines are drawn
        thinner than walls."""
        np, _ = _deps()
        x0, y0, x1, y1 = (int(round(v)) for v in r[:4])
        e = BAND + 1
        top, bottom, left, right = spans or ((x0, x1), (x0, x1), (y0, y1), (y0, y1))
        across = (
            gray[max(y0 - e, 0) : y0 + e + 1, top[0] + e : top[1] - e].T,
            gray[y1 - e : y1 + e + 1, bottom[0] + e : bottom[1] - e].T,
            gray[left[0] + e : left[1] - e, max(x0 - e, 0) : x0 + e + 1],
            gray[right[0] + e : right[1] - e, x1 - e : x1 + e + 1],
        )
        return min(
            float(np.quantile((255.0 - a).sum(axis=1), 0.4 if spans else 0.1)) / 255 if a.size else 0.0 for a in across
        )

    def cornerless(self, sizes: list[tuple[float, float]], tolerance: float) -> list[tuple[Rect, Spans]]:
        """Outlines of the sizes with corners rounded, cut off or stepped back:
        every side has one inked stretch of at least half its length, and
        where a corner is missing, other lines close the outline."""
        np, _ = _deps()
        found: dict[tuple[int, int, int, int], tuple[Rect, Spans]] = {}
        if not len(self.h.at) or not len(self.v.at):
            return []
        dy = self.h.at[None, :] - self.h.at[:, None]
        dx = self.v.at[None, :] - self.v.at[:, None]
        for w, d in sizes:
            vs = np.argwhere(np.abs(dx - w) <= tolerance * w)
            for t, b in np.argwhere(np.abs(dy - d) <= tolerance * d):
                y0, y1 = self.h.at[t], self.h.at[b]
                le, r = vs[:, 0], vs[:, 1]
                x0, x1 = self.v.at[le], self.v.at[r]
                ok = (self.v.cover(le, y0, y1) >= LOOSE) & (self.v.cover(r, y0, y1) >= LOOSE)
                ok &= (self.h.cover(t, x0, x1) >= LOOSE) & (self.h.cover(b, x0, x1) >= LOOSE)
                for i, j in zip(le[ok], r[ok], strict=True):
                    key = (int(t), int(b), int(i), int(j))
                    if key in found or not (q := self.rect(*key, 0.0)):
                        continue
                    spans = (
                        self.h.middle(key[0], q.x0, q.x1), self.h.middle(key[1], q.x0, q.x1),
                        self.v.middle(key[2], q.y0, q.y1), self.v.middle(key[3], q.y0, q.y1),
                    )  # fmt: skip
                    if None not in spans and self._closed(q, spans):  # type: ignore[arg-type]
                        found[key] = (q, spans)  # type: ignore[assignment]
        return list(found.values())

    def _closed(self, q: Rect, spans: Spans) -> bool:
        """Whether nothing but small corners can be entered from outside."""
        np, cv2 = _deps()
        x0, y0, x1, y1 = (int(round(v)) for v in q[:4])
        e = BAND + 1
        # 2 where there is ink; the frame around is the sides' own ink only
        room = np.where(self.ink[y0 : y1 + 1, x0 : x1 + 1], 2, 0).astype(np.uint8)
        room[:e], room[-e:], room[:, :e], room[:, -e:] = 2, 2, 2, 2
        h, w = room.shape
        near = (slice(e, e + 1), slice(h - e - 1, h - e), slice(e, e + 1), slice(w - e - 1, w - e))
        gaps = []  # where the sides are not inked, just inside them
        for k, (a, b) in enumerate(spans):
            start, n = (x0, w) if k < 2 else (y0, h)
            for part in (slice(e, max(a - start, e)), slice(min(b - start, n - e), n - e)):
                gaps.append((near[k], part) if k < 2 else (part, near[k]))
        for part in gaps:
            ys, xs = np.nonzero(room[part] == 0)
            for y, x in zip(ys + part[0].start, xs + part[1].start, strict=True):
                if room[y, x] == 0:
                    area = cv2.floodFill(room, None, (int(x), int(y)), 1, flags=4)[0]
                    if area > CORNER * h * w:
                        return False
        return float((room == 1).sum()) <= 2 * CORNER * h * w

    def sized(self, sizes: list[tuple[float, float]], tolerance: float, cover: float = COVER) -> list[Rect]:
        """Rectangles of the sizes (along x, along y; pixels)."""
        np, _ = _deps()
        found: dict[tuple[int, int, int, int], Rect] = {}
        if not len(self.h.at) or not len(self.v.at):
            return []
        dy = self.h.at[None, :] - self.h.at[:, None]
        dx = self.v.at[None, :] - self.v.at[:, None]
        every, inked = np.arange(len(self.v.at)), {}
        for w, d in sizes:
            vs = np.argwhere(np.abs(dx - w) <= tolerance * w)
            for t, b in np.argwhere(np.abs(dy - d) <= tolerance * d):
                upright = inked.get((int(t), int(b)))  # the v lines that could be a side, once for all sizes
                if upright is None:
                    upright = self.v.cover(every, self.h.at[t], self.h.at[b]) >= cover
                    inked[int(t), int(b)] = upright
                le, r = vs[:, 0], vs[:, 1]
                ok = upright[le] & upright[r]
                le, r = le[ok], r[ok]
                if not len(le):
                    continue
                x0, x1 = self.v.at[le], self.v.at[r]
                ok = (self.h.cover(t, x0, x1) >= cover) & (self.h.cover(b, x0, x1) >= cover)
                for i, j in zip(le[ok], r[ok], strict=True):
                    key = (int(t), int(b), int(i), int(j))
                    if key not in found and (q := self.rect(*key, cover)):
                        found[key] = q
        return list(found.values())

    def around(self, o: Rect, cover: float, tol: float = 3.0, longest: bool = False) -> list[Rect]:
        """Rectangles that hold ``o``. ``longest``: of lines at least half as
        long as their image side's longest only (walls)."""
        np, _ = _deps()

        def near(axis: _Axis, before: float, after: float, a: float, b: float) -> tuple[np.ndarray, np.ndarray]:
            span = axis.hi - axis.lo
            ok = (axis.lo <= a + tol) & (axis.hi >= b - tol)
            if longest:
                ok &= span >= 0.3 * span.max()
            else:
                ok &= axis.cover(np.arange(len(axis.at)), a, b) >= cover
            return np.flatnonzero(ok & (axis.at <= before + tol)), np.flatnonzero(ok & (axis.at >= after - tol))

        if not len(self.h.at) or not len(self.v.at):
            return []
        tops, bottoms = near(self.h, o.y0, o.y1, o.x0, o.x1)
        lefts, rights = near(self.v, o.x0, o.x1, o.y0, o.y1)
        out = []
        for t in tops:
            for b in bottoms:
                y0, y1 = self.h.at[t], self.h.at[b]
                ls = lefts[self.v.cover(lefts, y0, y1) >= cover]
                rs = rights[self.v.cover(rights, y0, y1) >= cover]
                le, r = (k.ravel() for k in np.meshgrid(ls, rs, indexing="ij"))
                x0, x1 = self.v.at[le], self.v.at[r]
                ok = (self.h.cover(t, x0, x1) >= cover) & (self.h.cover(b, x0, x1) >= cover)
                out += [q for i, j in zip(le[ok], r[ok], strict=True) if (q := self.rect(t, b, i, j, cover))]
        return out


def skew(ink: np.ndarray, most: float = 10.0) -> float:
    """Degrees the long lines are turned off the axes (-most to most): the turn
    at which the ink gathers in the fewest rows and columns."""
    np, _ = _deps()
    ys, xs = np.nonzero(ink)
    if len(xs) < 100:
        return 0.0
    if len(xs) > 120_000:
        pick = np.random.default_rng(0).choice(len(xs), 120_000, replace=False)
        ys, xs = ys[pick], xs[pick]
    x, y = xs - xs.mean(), ys - ys.mean()
    size = float(max(ink.shape))

    def gathered(deg: float, bin_px: float) -> float:
        c, s = np.cos(np.radians(deg)), np.sin(np.radians(deg))
        total = 0.0
        for v in (y * c - x * s, x * c + y * s):
            n = np.bincount(((v + size) / bin_px).astype(np.int64))
            total += float((n.astype(float) ** 2).sum())
        return total

    best, step = 0.0, most
    for bin_px in (size / 200, size / 800, 2.0):
        # half a bin over the drawing's length
        fine = float(np.degrees(0.5 * bin_px / size)) * 1.5
        tries = np.arange(-step, step + fine / 2, fine) + best
        best = float(tries[int(np.argmax([gathered(d, bin_px) for d in tries]))])
        step = 3 * fine
    return best


def _hatching(rest: np.ndarray, length: int) -> np.ndarray:
    """Parallel strokes longer than letters, and what else lies on their lines
    without leaving them (the short ends beside a tag)."""
    np, cv2 = _deps()
    hatch = np.zeros_like(rest)
    found = cv2.HoughLinesP(rest, 1, np.pi / 180, threshold=length // 2, minLineLength=length, maxLineGap=2)
    if found is None:
        return hatch
    p = found.reshape(-1, 4).astype(float)
    deg = np.degrees(np.arctan2(p[:, 3] - p[:, 1], p[:, 2] - p[:, 0])) % 180
    square = np.ones((3, 3), np.uint8)
    fat = cv2.dilate(rest, square)
    for d in sorted({int(5 * round(v / 5)) % 180 for v in deg}):
        near = (deg - d + 90) % 180 - 90
        near = near[np.abs(near) <= 5]
        if len(near) < 3:
            continue
        turn = float(np.median(near)) + d
        # longer than the strokes of letters in the same direction
        r = int(0.7 * length)
        tip = (int(round(r * np.cos(np.radians(turn)))), int(round(r * np.sin(np.radians(turn)))))
        kernel = np.zeros((2 * r + 1, 2 * r + 1), np.uint8)
        cv2.line(kernel, (r - tip[0], r - tip[1]), (r + tip[0], r + tip[1]), 1, 1)
        long = cv2.dilate(cv2.morphologyEx(fat, cv2.MORPH_OPEN, kernel), square) & rest
        ys, xs = np.nonzero(long)
        if len(xs) < length:
            continue

        # the lines' places across, half a pixel fine, at the angle that gathers them best
        far = float(sum(rest.shape))

        def across(x: np.ndarray, y: np.ndarray, a: float, far: float = far) -> np.ndarray:
            return (y * np.cos(np.radians(a)) - x * np.sin(np.radians(a)) + far) * 2

        def places(a: float, n: int = int(4 * far) + 2, xs: np.ndarray = xs, ys: np.ndarray = ys) -> np.ndarray:
            return np.convolve(np.bincount(across(xs, ys, a).astype(int), minlength=n), np.ones(3), "same")

        turn = max((turn + k / 10 for k in range(-15, 16)), key=lambda a: float((places(a) ** 2).sum()))
        count = places(turn)
        on = np.zeros(len(count), bool)
        for k in np.argsort(-count, kind="stable"):
            if count[k] < 0.7 * length:
                break
            if not on[max(k - 3, 0) : k + 4].any():
                on[k] = True
        on = np.convolve(on, np.ones(7), "same") > 0  # 1.5 px either side
        ys, xs = np.nonzero(rest)
        lies = np.zeros_like(rest)
        lies[ys, xs] = on[across(xs, ys, turn).astype(int)]
        here = long & lies
        n, labels = cv2.connectedComponents(rest & (1 - here), connectivity=8)
        size, size_on = np.bincount(labels.ravel()), np.bincount(labels.ravel(), lies.ravel())
        ends = (size_on >= 0.9 * size)[labels] & (labels > 0)
        hatch |= here | ends.astype(np.uint8)
    return hatch


def tag_crops(gray: np.ndarray, lines: Lines, r: Rect, length: int) -> list[np.ndarray]:
    """The line of text in a rectangle, freed from hatching and crossing lines,
    and the same place as drawn; turned upright when it runs along y.
    ``length``: of the shortest hatch stroke looked for, pixels."""
    np, cv2 = _deps()
    m = 4
    x0, y0, x1, y1 = int(r.x0) + m, int(r.y0) + m, int(r.x1) - m, int(r.y1) - m
    if x1 - x0 < 10 or y1 - y0 < 10:
        return []
    square = np.ones((3, 3), np.uint8)
    rest = lines.rest[y0:y1, x0:x1].astype(np.uint8)
    text = rest & (1 - _hatching(rest, length))
    # where a hatch line crosses a letter, the letter has ink on both sides
    text |= cv2.morphologyEx(text, cv2.MORPH_CLOSE, np.ones((5, 5), np.uint8)) & rest
    best, score = None, 0.0
    for kernel, upright in ((np.ones((3, 17), np.uint8), True), (np.ones((17, 3), np.uint8), False)):
        n, labels, stats, _ = cv2.connectedComponentsWithStats(cv2.dilate(text, kernel), connectivity=8)
        for i in range(1, n):
            x, y, w, h = (int(v) for v in stats[i][:4])
            if (w < 1.5 * h) if upright else (h < 1.5 * w):
                continue
            # a tag stands near the middle
            off = (
                abs(x + w / 2 - text.shape[1] / 2) / text.shape[1] + abs(y + h / 2 - text.shape[0] / 2) / text.shape[0]
            )
            if (s := float(text[labels == i].sum()) * (1 - off)) > score:
                best, score = (text * (labels == i), upright), s
    if best is None or score < 20:
        return []
    text, upright = best
    plain = gray[y0:y1, x0:x1]
    if not upright:
        text, plain = cv2.rotate(text, cv2.ROTATE_90_CLOCKWISE), cv2.rotate(plain, cv2.ROTATE_90_CLOCKWISE)
    # the letters are about equally tall; strokes before the first and after the last go
    n, labels, stats, _ = cv2.connectedComponentsWithStats(text, connectivity=8)
    boxes = stats[1:]
    tall = np.sort(boxes[:, 3])[-max(len(boxes) // 2, 1) :]
    letters = boxes[boxes[:, 3] >= 0.6 * np.median(tall)]
    x, y = int(letters[:, 0].min()), int(letters[:, 1].min())
    xe, ye = int((letters[:, 0] + letters[:, 2]).max()), int((letters[:, 1] + letters[:, 3]).max())
    # letters keep their grey edges, everything else goes
    clean = plain.copy()
    clean[cv2.dilate(text, square) == 0] = 255
    clean[:, : max(x - 1, 0)] = 255
    clean[:, xe + 1 :] = 255
    pad = 4
    cut = (slice(max(y - pad, 0), ye + pad), slice(max(x - pad, 0), xe + pad))
    return [cv2.cvtColor(c[cut], cv2.COLOR_GRAY2BGR) for c in (clean, plain)]
