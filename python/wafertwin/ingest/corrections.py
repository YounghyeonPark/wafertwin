"""What a person found wrong in a drawing's reading, kept in a file.

The picture of :func:`.overlay.draw_findings` gives each tool, bay and place
an id and has a grid of the image's pixels. A JSON file says by these what to
change, and :func:`apply_corrections` makes the plan again with it::

    {
      "reading": "9c1f03aa",
      "ok": ["T26-*"],
      "remove": ["T00-01", "o*"],
      "tools": [
        {"of": "o4", "type": "EVAPORATOR"},
        {"of": "T03-02", "type": "BENCH", "id": "BENCH-07"},
        {"of": "n1", "type": "IMPLANTER", "box_px": [1920, 550, 2230, 705]},
        {"type": "PUMP", "at_px": [2300, 850], "turned": true}
      ],
      "bays": [
        {"id": "FURNACE", "around": ["T00-*", "T04-01"]},
        {"box_px": [2710, 480, 3120, 800]}
      ],
      "room_px": [40, 30, 3130, 1060]
    }

Ids are always those of the plan as read, never those a correction gave, so
entries can be added one after the other. Tools keep their ids; a tool that is new or has a new type
gets the next free number. Boxes are two opposite corners in the image as it
is, turned or not.
"""

from __future__ import annotations

import fnmatch
import json
import zlib
from collections import Counter
from collections.abc import Iterable, Sequence
from dataclasses import replace
from pathlib import Path
from typing import Any

from pydantic import BaseModel, ConfigDict

from .floorplan import Box, FloorPlan, _deps, _outline, _Tool, assemble

Pixels = tuple[float, float]
PixelBox = tuple[float, float, float, float]


class _Strict(BaseModel):
    model_config = ConfigDict(extra="forbid")


class ToolCorrection(_Strict):
    """A tool added (``of`` an outline, a name or nothing) or changed (``of`` a tool)."""

    of: str | None = None
    #: Equipment type; may be left out for a tool that keeps its own.
    type: str | None = None
    id: str | None = None
    #: Its outline, or its centre with the type's footprint, width along x
    #: unless ``turned``. Without either it stands where ``of`` does.
    box_px: PixelBox | None = None
    at_px: Pixels | None = None
    turned: bool = False


class BayCorrection(_Strict):
    """A bay added, or changed (``of`` a bay): its box, or the one around some tools."""

    of: str | None = None
    id: str | None = None
    box_px: PixelBox | None = None
    #: Ids of tools (``*`` stands for any characters), as read, and of marks
    #: and with ids the tool corrections made tools.
    around: list[str] | None = None


class Corrections(_Strict):
    #: :func:`reading_id` of the plan they were written for: another one is refused.
    reading: str | None = None
    #: Looked at and right: their issues go. ``*`` stands for any characters.
    ok: list[str] = []
    #: Tools and bays to take out, and marks to forget. With a ``*``, those the
    #: other entries name stay.
    remove: list[str] = []
    tools: list[ToolCorrection] = []
    bays: list[BayCorrection] = []
    #: The cleanroom.
    room_px: PixelBox | None = None


def reading_id(plan: FloorPlan) -> str:
    """Changes when the reader finds something else in the drawing (to 0.1 m)."""
    (ox, oy), marks = plan.origin_m, []
    for m in plan.marks:
        x0, y0, x1, y1 = m.box
        marks.append(f"{m.id} {(x0 + x1) / 2 + ox:.1f} {(y0 + y1) / 2 + oy:.1f}")
    return f"{zlib.crc32(chr(10).join(sorted(marks)).encode()):08x}"


def _hull(boxes: Iterable[Box]) -> Box:
    x0, y0, x1, y1 = zip(*boxes, strict=True)
    return min(x0), min(y0), max(x1), max(y1)


def apply_corrections(plan: FloorPlan, corrections: str | Path | dict[str, Any] | Corrections) -> FloorPlan:
    """The plan made again with the corrections (a JSON file, its content or the model).
    The plan given stays as it is. An id the plan does not have, an unknown
    type or a file written for another reading is a ValueError."""
    if isinstance(corrections, (str, Path)):
        corrections = json.loads(Path(corrections).read_text(encoding="utf-8"))
    c = corrections if isinstance(corrections, Corrections) else Corrections.model_validate(corrections)
    r = plan.reading
    if r is None or plan.image_px is None:
        raise ValueError("only a plan read from an image takes corrections; change the DXF or IFC itself")
    if r.corrected:
        raise ValueError("the plan is corrected already: put all corrections in one file, for the plan as read")
    if c.reading is not None and c.reading != reading_id(plan):
        raise ValueError(
            f"the corrections were written for reading {c.reading}, this is {reading_id(plan)}: "
            "check their ids on a new picture"
        )
    np, cv2 = _deps()
    w, h = plan.image_px
    turn = cv2.getRotationMatrix2D((w / 2, h / 2), plan.turned_deg, 1.0)
    (ox, oy), s = plan.origin_m, r.scale

    def world(x: float, y: float) -> Pixels:
        if not (0 <= x <= w and 0 <= y <= h):
            raise ValueError(f"({x:g}, {y:g}) lies outside the image of {w} x {h} pixels")
        u, v = (turn @ np.array([x, y, 1.0])).tolist()
        return u * s, -v * s

    def box_of(px: PixelBox) -> Box:
        b = _hull([world(*px[:2]) * 2, world(*px[2:]) * 2])
        if b[2] - b[0] < s or b[3] - b[1] < s:
            raise ValueError(f"box_px {list(px)} is empty")
        return b

    marks = {m.id: m for m in plan.marks if m.id is not None}
    boxes = {k: (m.box[0] + ox, m.box[1] + oy, m.box[2] + ox, m.box[3] + oy) for k, m in marks.items()}
    unsure = {k for k, n in Counter(m.id for m in plan.marks).items() if n > 1}

    def known(name: str) -> str:
        if name not in marks:
            raise ValueError(f"the drawing as read has no {name!r}")
        if name in unsure:
            raise ValueError(f"{name!r} is there twice: give the tool a box_px and remove both")
        return name

    named = {known(t.of) for t in c.tools if t.of} | {known(b.of) for b in c.bays if b.of}

    def chosen(patterns: Sequence[str], among: Iterable[str]) -> list[str]:
        found: list[str] = []
        among = list(among)
        for p in patterns:
            hits = [k for k in among if fnmatch.fnmatchcase(k, p)] if "*" in p else [p] if p in among else []
            if not hits:
                raise ValueError(f"nothing in the drawing as read matches {p!r}")
            found += [k for k in hits if k not in found]
        return found

    removed = set()
    for p in c.remove:
        hits = chosen([p], marks)
        if "*" not in p and p in named:
            raise ValueError(f"{p!r} is both removed and changed")
        removed.update(k for k in hits if k not in named)
    fine = set(chosen(c.ok, marks))
    if both := sorted(k for k in c.ok if k in removed):
        raise ValueError(f"{both[0]!r} is both ok and removed")

    # tools
    taken = {t.tool_id for t in r.tools} | {t.id for t in c.tools if t.id}

    def free(etype: str) -> str:
        n = 1
        while f"{etype}-{n:02}" in taken:
            n += 1
        taken.add(f"{etype}-{n:02}")
        return f"{etype}-{n:02}"

    tools = [replace(t) for t in r.tools if t.tool_id not in removed]
    where = {str(t.tool_id): i for i, t in enumerate(tools)}  # by the ids corrections may use
    given: set[str] = set()
    for t in c.tools:
        old = tools[where[t.of]] if t.of in where else None
        what = f"{t.type or 'tool'} {f'of {t.of!r}' if t.of else 'added'}"
        etype = t.type or (old.etype if old else None)
        if etype is None:
            raise ValueError(f"the {what} needs a type")
        if r.equipment is not None and etype not in r.equipment:
            raise ValueError(f"{etype!r} is not in the equipment catalogue")
        if t.box_px is not None:
            b = box_of(t.box_px)
        elif t.at_px is not None:
            if r.equipment is None:
                raise ValueError("at_px needs the equipment catalogue: give a box_px")
            ex, ey = r.equipment[etype].footprint_m[:: -1 if t.turned else 1]
            x, y = world(*t.at_px)
            b = (x - ex / 2, y - ey / 2, x + ex / 2, y + ey / 2)
        elif t.of is not None and marks[t.of].kind in ("tool", "outline"):
            b = boxes[t.of]
        else:
            raise ValueError(f"the {what} needs a box_px or an at_px")
        name = t.id or (old.tool_id if old and old.etype == etype else free(etype))
        new = _Tool(etype, (b[0] + b[2]) / 2, (b[1] + b[3]) / 2, b[2] - b[0], b[3] - b[1], tool_id=name)
        if old is None:
            tools.append(new)
        else:
            tools[where[t.of]] = new  # type: ignore[index]
        if t.of:
            where.setdefault(t.of, len(tools) - 1)
        if t.id:
            given.add(t.id)
            where.setdefault(t.id, len(tools) - 1 if old is None else where[t.of])  # type: ignore[index]

    # bays
    bays = {name: b for name, b in r.bays if name not in removed}
    names = {name for name, _ in r.bays} | {b.id for b in c.bays if b.id}
    for b in c.bays:
        if b.box_px is not None:
            box = box_of(b.box_px)
        elif b.around is not None:
            box = _hull(_outline(tools[where[k]]) for k in chosen(b.around, where))
        elif b.of is not None and marks[b.of].kind in ("bay", "outline"):
            box = boxes[b.of]
        else:
            raise ValueError("a bay needs a box_px or the tools it is around")
        name = b.id or (b.of if b.of in bays else None)
        if name is None:
            n = 1
            while f"bay-{n}" in names:
                n += 1
            name = f"bay-{n}"
            names.add(name)
        if b.of in bays:
            del bays[b.of]
        if name in bays:
            raise ValueError(f"there are two bays {name!r}")
        bays[name] = box

    settled = named | removed | fine
    notes = [n for n in r.notes if n.id not in settled]
    issues = list(r.issues)
    room, extent = r.room, [i for i in issues if i.endswith("extent stands for the cleanroom")]
    if c.room_px is not None:
        room, issues = box_of(c.room_px), [i for i in issues if i not in extent]
    elif extent and tools:
        room = _hull([*map(_outline, tools), *bays.values()])
    order = sorted(bays.items(), key=lambda b: b[1])
    for i, (one, a) in enumerate(order):
        for other, b in order[i + 1 :]:
            if min(a[2], b[2]) - max(a[0], b[0]) > r.snap_m and min(a[3], b[3]) - max(a[1], b[1]) > r.snap_m:
                issues.append(f"{one} and {other} overlap; a tool in both is taken to be in {one}")
    out = assemble(
        tools, list(bays.values()), room, equipment=r.equipment, site_id=r.site_id, snap_m=r.snap_m,
        scale=s, issues=issues, notes=notes, numbered=r.numbered and bool(r.tagged), bay_names=list(bays),
        checked=fine, known=fine | given,
    )  # fmt: skip
    out.reading.corrected = True  # type: ignore[union-attr]
    out.image_px, out.turned_deg = plan.image_px, plan.turned_deg
    return out


__all__ = ["BayCorrection", "Corrections", "ToolCorrection", "apply_corrections", "reading_id"]
