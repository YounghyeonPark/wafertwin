"""Tools in a plotted or hand-drawn plan, for :mod:`.scan`.

Such plans draw the tools in thinner, often broken lines than the walls, have no
outline around the bays and write names on the tools, without numbers. So the
text comes first: a rectangle of a footprint counts when its sides are partly
inked, and the name in it, or beside it, says which footprint it must be.
"""

from __future__ import annotations

import difflib
import re
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from functools import lru_cache
from typing import TYPE_CHECKING, NamedTuple

from ._lines import Lines, Rect
from .floorplan import FOOTPRINT_TOLERANCE, _deps

if TYPE_CHECKING:
    import numpy as np

    from ..core import EquipmentType

#: Ink is this much darker than the paper around it (0-255).
DARKER = 25
#: Least inked share of each side of a tool with its name in it.
NAMED_COVER = 0.5
#: The same with its name beside it.
LABELLED_COVER = 0.6
#: The same when no name says that there is a tool.
PLAIN_COVER = 0.75
#: All sides drawn at least this share as heavily as the walls: a pier.
WALL = 0.65
#: Least likeness (0-1) of a text and a type's name.
ALIKE = 0.75
#: How far from a tool its name is written at most, metres.
BESIDE_M = 1.0


class Word(NamedTuple):
    """A line of text on the page; its box in pixels."""

    text: str
    score: float
    x0: float
    y0: float
    x1: float
    y1: float
    #: Runs along x; else along y, read from the bottom up or the top down.
    level: bool = True


#: Reads a page: all its lines of text.
PageOcr = Callable[["np.ndarray"], list[Word]]


def faint_ink(gray: np.ndarray) -> np.ndarray:
    """What is darker than the paper around it, thin grey lines too."""
    np, cv2 = _deps()
    paper = cv2.medianBlur(cv2.dilate(gray, np.ones((15, 15), np.uint8)), 31)
    ink = (paper.astype(np.int16) - gray > DARKER).astype(np.uint8)
    return cv2.morphologyEx(ink, cv2.MORPH_CLOSE, np.ones((3, 3), np.uint8)) > 0


def _plain(text: str) -> str:
    return re.sub(r"[^A-Z0-9]", "", text.upper())


@lru_cache(maxsize=20_000)
def _alike(a: str, b: str) -> float:
    return difflib.SequenceMatcher(None, a, b, autojunk=False).ratio()


def types_named(text: str, equipment: dict[str, EquipmentType]) -> tuple[list[str], float]:
    """The types whose name or id is most like the text (several may share a
    name), and how alike."""
    t = _plain(text)
    if sum(c.isalpha() for c in t) < 2:  # a number alone names nothing
        return [], 0.0
    like = {
        k: max(_alike(t, n) for n in {_plain(eq.name), _plain(k)} if n)
        for k, eq in equipment.items()
        if _plain(eq.name) or _plain(k)
    }
    best = max(like.values(), default=0.0)
    return ([k for k, v in like.items() if v >= best - 1e-9], best) if best >= ALIKE else ([], best)


@dataclass
class Block:
    """Lines of text that stand together: a name."""

    words: list[Word]

    @property
    def text(self) -> str:
        return " ".join(w.text for w in _in_order(self.words))

    @property
    def box(self) -> tuple[float, float, float, float]:
        return (
            min(w.x0 for w in self.words), min(w.y0 for w in self.words),
            max(w.x1 for w in self.words), max(w.y1 for w in self.words),
        )  # fmt: skip


def _in_order(words: Sequence[Word]) -> list[Word]:
    """As read: line by line, and along each line."""
    if not words[0].level:  # which way up is not known: along y, then across
        return sorted(words, key=lambda w: (w.x0, -w.y0))
    lines: list[list[Word]] = []
    for w in sorted(words, key=lambda w: w.y0 + w.y1):
        if lines and (w.y0 + w.y1) / 2 < lines[-1][0].y1:
            lines[-1].append(w)
        else:
            lines.append([w])
    return [w for line in lines for w in sorted(line, key=lambda w: w.x0)]


def _named(words: Sequence[Word], equipment: dict[str, EquipmentType]) -> tuple[list[str], float, Block]:
    """The types named in lines of text that stand together, which may hold
    more than the name (a heading above it), and the lines that do."""
    words = _in_order(words)
    best: tuple[list[str], float, Block] = ([], 0.0, Block(list(words)))
    for n in range(len(words), 0, -1):
        for i in range(len(words) - n + 1):
            part = Block(list(words[i : i + n]))
            types, like = types_named(part.text, equipment)
            if types and like > best[1]:
                best = (types, like, part)
    return best


def _blocks(words: Sequence[Word]) -> list[Block]:
    """Lines under each other, closer than a line is high, of one direction."""
    blocks: list[Block] = []
    for w in sorted(words, key=lambda w: (w.y0, w.x0)):
        for b in blocks:
            o = b.words[-1]
            if o.level != w.level:
                continue
            high = min(w.y1 - w.y0, o.y1 - o.y0) if w.level else min(w.x1 - w.x0, o.x1 - o.x0)
            gap, shared = (
                (w.y0 - o.y1, min(w.x1, o.x1) - max(w.x0, o.x0))
                if w.level
                else (max(w.x0 - o.x1, o.x0 - w.x1), min(w.y1, o.y1) - max(w.y0, o.y0))
            )
            if gap < 0.6 * high and shared > 0:
                b.words.append(w)
                break
        else:
            blocks.append(Block([w]))
    return blocks


@dataclass
class Plotted:
    """A tool found: where, its type, and what said so."""

    rect: Rect
    etype: str
    text: str | None
    alike: float
    inside: bool
    #: Other types of this size.
    others: list[str]


def _side_weights(dark: np.ndarray, q: Rect) -> list[float]:
    """Ink across each side where it is drawn, in pixels of black."""
    np, _ = _deps()
    x0, y0, x1, y1 = (int(round(v)) for v in q[:4])
    e = 4
    out = []
    sides = (
        dark[max(y0 - e, 0) : y0 + e + 1, x0 + e : x1 - e].T, dark[y1 - e : y1 + e + 1, x0 + e : x1 - e].T,
        dark[y0 + e : y1 - e, max(x0 - e, 0) : x0 + e + 1], dark[y0 + e : y1 - e, x1 - e : x1 + e + 1],
    )  # fmt: skip
    for a in sides:
        across = a.sum(axis=1)
        across = across[across > DARKER / 255]
        out.append(float(np.median(across)) if len(across) else 0.0)
    return out


def _wall_weight(lines: Lines, dark: np.ndarray, length: float) -> float:
    """Ink across the heavier of the lines longer than ``length`` pixels: the walls. Infinite
    when there are none."""
    np, _ = _deps()
    weights: list[float] = []
    for axis, image in ((lines.h, dark), (lines.v, dark.T)):
        for k in np.flatnonzero(axis.hi - axis.lo >= length):
            y = int(round(axis.at[k]))
            on = np.flatnonzero(axis.inked[k])
            if len(on) >= length:
                weights.append(float(np.median(image[max(y - 4, 0) : y + 5][:, on].sum(axis=0))))
    return float(np.quantile(weights, 0.75)) if weights else float("inf")


def find_tools(
    gray: np.ndarray, equipment: dict[str, EquipmentType], s: float, words: Sequence[Word]
) -> tuple[list[Plotted], list[Block]]:
    """The tools at ``s`` metres per pixel, those without a name too, and the
    names of types with no tool found."""
    np, _ = _deps()
    ink, paper = faint_ink(gray), float(np.median(gray))
    dark = np.clip(paper - gray, 0, None) / 255
    sides = [v for eq in equipment.values() for v in eq.footprint_m]
    lines = Lines(ink, max(int(0.4 * min(sides) / s), 12))
    sizes = sorted({(a / s, b / s) for eq in equipment.values() for a, b in (eq.footprint_m, eq.footprint_m[::-1])})
    rects = lines.sized(sizes, FOOTPRINT_TOLERANCE, NAMED_COVER)

    def off(q: Rect, k: str) -> float:
        w, d = (q.x1 - q.x0) * s, (q.y1 - q.y0) * s
        a, b = equipment[k].footprint_m
        return min(max(abs(w - u) / u, abs(d - v) / v) for u, v in ((a, b), (b, a)))

    boxes = np.array([w[2:6] for w in words], float).reshape(-1, 4)
    middle = (boxes[:, :2] + boxes[:, 2:]) / 2
    # a little inside its box, a text of three letters or figures must not be crossed
    long = boxes[[len(_plain(w.text)) >= 3 for w in words]] if words else boxes
    inset = 0.15 * (long[:, 2:] - long[:, :2])
    lo, hi = long[:, :2] + inset, long[:, 2:] - inset

    def inside(q: Rect) -> np.ndarray:
        """The words in it, by number."""
        return np.flatnonzero(((middle > q[:2]) & (middle < q[2:4])).all(axis=1))

    def cuts(q: Rect) -> bool:
        """Whether a side runs through a text."""
        meets = ((hi > q[:2]) & (lo < q[2:4])).all(axis=1)
        return bool((meets & ~((lo >= q[:2]) & (hi <= q[2:4])).all(axis=1)).any())

    rects = [q for q in rects if not cuts(q)]
    blocks = _blocks(words)
    labels = [(b, types, like) for types, like, b in (_named(b.words, equipment) for b in blocks) if types]
    walls = _wall_weight(lines, dark, 3.0 / s)
    # only where tools are drawn thinner than walls does the weight tell them apart
    names = {w for b, *_ in labels for w in b.words}
    tools = [min(_side_weights(dark, q)) for q in rects if any(words[i] in names for i in inside(q))]
    if not tools or walls < 2 * float(np.median(tools)):
        walls = float("inf")

    found: list[tuple[tuple, Plotted]] = []
    for q in rects:
        fits = sorted((k for k in equipment if off(q, k) <= FOOTPRINT_TOLERANCE), key=lambda k: off(q, k))
        if not fits:
            continue
        within = [words[i] for i in inside(q)]
        types, like, part = _named(within, equipment) if within else ([], 0.0, None)
        mine = [k for k in fits if k in types]
        if mine:
            k = mine[0]
            rank = (0, round(off(q, k) / 0.03), -round(q.cover, 1), -q.ends, off(q, k))
            found.append((rank, Plotted(q, k, part.text, like, True, [])))
            continue
        if types or q.cover < LABELLED_COVER:
            continue  # another type's name, or too little ink
        if min(_side_weights(dark, q)) > WALL * walls:
            continue
        if any(len(_plain(w.text)) >= 3 for w in within):
            continue  # a room or a label, not one of the types
        reach = BESIDE_M / s
        near = []
        for b, names, like in labels:
            x0, y0, x1, y1 = b.box
            gap = max(x0 - q.x1, q.x0 - x1, y0 - q.y1, q.y0 - y1, 0.0)
            mine = [k for k in fits if k in names]
            if mine and gap <= reach:
                near.append((gap, mine[0], b.text, like))
        if near:
            gap, k, text, like = min(near)
            rank = (1, round(off(q, k) / 0.03), -round(q.cover, 1), -q.ends, off(q, k))
            found.append((rank, Plotted(q, k, text, like, False, [])))
        elif q.cover >= PLAIN_COVER:
            k = fits[0]
            rank = (2, round(off(q, k) / 0.03), -round(q.cover, 1), -q.ends, off(q, k))
            found.append((rank, Plotted(q, k, None, 0.0, False, fits[1:])))

    kept: list[Plotted] = []
    for _, p in sorted(found, key=lambda f: f[0]):
        if all(p.rect.overlap(o.rect) < 0.05 for o in kept):
            kept.append(p)
    used = {p.text for p in kept if p.text and not p.inside}
    taken = {words[i] for p in kept if p.inside for i in inside(p.rect)}
    left = [b for b, _, _ in labels if b.text not in used and not any(w in taken for w in b.words)]
    return kept, left
