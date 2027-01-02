"""Floor-plan drawings as images: read tool positions, bays and the cleanroom.

A first drawing-recognition reader (M1). It reads a raster floor plan drawn
to a simple convention, the one :func:`render_floorplan` draws:

- the cleanroom is enclosed by a wall line in ``Legend.wall`` colour (black);
- each bay is enclosed by a frame line in ``Legend.bay`` colour, drawn just
  outside the bay; bays stand side by side with their front (the AMHS side)
  at the bottom of the image;
- each tool is a filled rectangle in its equipment type's colour
  (``Legend.tools``), apart from its neighbours;
- anything else (text, dimension lines in wall colour, other colours) is
  ignored; unknown colours of tool size are reported.

The scale comes from ``metres_per_px`` or from the cleanroom's known width.
The result is a :class:`FloorPlan`: a :class:`~wafertwin.core.Layout` in the
coordinates of the ``bay-grid`` solver (x from the left edge of the first
bay, y from the bays' front), the tool groups the drawing fixes (one per
equipment type) and the site. Feed them to ``amhs.build_loop`` and
``sim.run`` instead of ``capacity.plan`` and ``layout.generate``.

Needs the ``image`` extra (NumPy and OpenCV): ``pip install wafertwin[image]``.
"""

from __future__ import annotations

import json
import math
import re
from collections import Counter, defaultdict
from collections.abc import Iterable, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from statistics import median
from typing import TYPE_CHECKING, Any, Literal, NamedTuple

from wafertwin.core import AmhsGraph, Bay, EquipmentType, Layout, Placement, Route, SiteSpec, ToolGroup, engine

if TYPE_CHECKING:
    import numpy as np

Rgb = tuple[int, int, int]

WHITE: Rgb = (255, 255, 255)

#: Footprint mismatch (relative, per side) beyond which a tool is reported.
FOOTPRINT_TOLERANCE = 0.15


@dataclass
class Legend:
    """Colours of the drawing (RGB)."""

    #: Equipment type id -> fill colour of its tools.
    tools: dict[str, Rgb]
    bay: Rgb = (40, 90, 200)
    wall: Rgb = (0, 0, 0)
    #: Largest RGB distance at which a pixel still counts as a legend colour.
    tolerance: float = 60.0


Box = tuple[float, float, float, float]
"""(x0, y0, x1, y1) in metres, y up."""


@dataclass
class Mark:
    """Something a reader found in a drawing, and the issues it has: where to
    look. Metres in the layout's coordinates (y up), not rounded."""

    #: A ``tool`` or ``bay`` of the plan, an ``outline`` left out of it, a
    #: ``name`` no outline was found for, or another ``place`` an issue is about.
    kind: Literal["tool", "bay", "outline", "name", "place"]
    box: Box
    #: The tool's or bay's id in the layout; what is not in it has one too
    #: (``o1`` an outline, ``n1`` a name, ``b1`` a bay's other size, ``p1`` a place).
    id: str | None = None
    #: The lines of :attr:`FloorPlan.issues` about it.
    issues: list[str] = field(default_factory=list)


class Note(NamedTuple):
    """An issue with its place, in world metres. Without a kind it is about the
    tool standing there, if one does."""

    text: str
    x: float
    y: float
    kind: Literal["bay", "outline", "name", "place"] = "place"
    box: Box | None = None
    #: Id of the mark it belongs to (None: a new one).
    id: str | None = None


@dataclass
class Reading:
    """What :func:`assemble` made a plan from, to make it again with corrections.
    World metres, y up."""

    tools: list[_Tool]
    #: Ids that come from a tag.
    tagged: set[str]
    bays: list[tuple[str, Box]]
    room: Box
    notes: list[Note]
    issues: list[str]
    equipment: dict[str, EquipmentType] | None
    site_id: str
    snap_m: float
    scale: float
    numbered: bool
    #: Corrections are in it.
    corrected: bool = False


@dataclass
class FloorPlan:
    site: SiteSpec
    tool_groups: list[ToolGroup]
    layout: Layout
    #: Metres per pixel (images) or per drawing unit (CAD).
    metres_per_unit: float
    issues: list[str] = field(default_factory=list)
    #: Where the layout's (0, 0) lies in the drawing, in metres (y up).
    origin_m: tuple[float, float] = (0.0, 0.0)
    #: The AMHS network drawn with the plan (DXF rails and ports), if any.
    amhs: AmhsGraph | None = None
    #: The tools and bays as drawn and the other places the issues are about;
    #: :func:`wafertwin.ingest.overlay.draw_findings` draws them over an image.
    marks: list[Mark] = field(default_factory=list)
    #: Width and height of the image read, pixels (None: not an image).
    image_px: tuple[int, int] | None = None
    #: How far the image was turned about its middle to be straight, degrees anticlockwise.
    turned_deg: float = 0.0
    #: For :func:`wafertwin.ingest.corrections.apply_corrections`.
    reading: Reading | None = field(default=None, repr=False, compare=False)


def _deps() -> tuple[Any, Any]:
    try:
        import cv2
        import numpy
    except ImportError as e:  # pragma: no cover - depends on the environment
        raise ImportError("floor-plan images need NumPy and OpenCV: pip install wafertwin[image]") from e
    return numpy, cv2


def _load(image: str | Path | np.ndarray) -> np.ndarray:
    np, cv2 = _deps()
    if isinstance(image, (str, Path)):
        data = np.fromfile(str(image), dtype=np.uint8)  # imread cannot open non-ASCII paths on Windows
        bgr = cv2.imdecode(data, cv2.IMREAD_COLOR)
        if bgr is None:
            raise ValueError(f"cannot read image {image}")
        return cv2.cvtColor(bgr, cv2.COLOR_BGR2RGB)
    img = np.asarray(image)
    if img.ndim != 3 or img.shape[2] < 3:
        raise ValueError("expected an RGB image (height x width x 3)")
    return img[:, :, :3]


def _snap(v: float, step: float) -> float:
    return round(round(v / step) * step, 3) if step > 0 else round(v, 3)


def _morph(mask: np.ndarray, op: int, size: int = 3) -> np.ndarray:
    np, cv2 = _deps()
    return cv2.morphologyEx(mask.astype(np.uint8), op, np.ones((size, size), np.uint8)) > 0


def _interiors(mask: np.ndarray, min_area: int) -> list[tuple[int, int, int, int]]:
    """Bounding boxes (x, y, w, h) of the regions a mask's lines enclose; the
    lines are closed first, so that noise does not open them."""
    np, cv2 = _deps()
    mask = _morph(mask, cv2.MORPH_CLOSE, 5)
    n, _, stats, _ = cv2.connectedComponentsWithStats((~mask).astype(np.uint8), connectivity=4)
    h, w = mask.shape
    boxes = []
    for i in range(1, n):
        x, y, bw, bh, area = (int(v) for v in stats[i])
        if area < min_area or x == 0 or y == 0 or x + bw == w or y + bh == h:
            continue  # small (text) or open to the image border
        boxes.append((x, y, bw, bh))
    return boxes


def read_floorplan(
    image: str | Path | np.ndarray,
    legend: Legend,
    *,
    metres_per_px: float | None = None,
    cleanroom_width_m: float | None = None,
    equipment: dict[str, EquipmentType] | None = None,
    site_id: str = "drawing",
    snap_m: float = 0.05,
    min_tool_area_m2: float = 0.5,
) -> FloorPlan:
    """Reads a floor-plan image (a path or an RGB array) drawn to the module's
    convention. Give the scale as ``metres_per_px`` or as the cleanroom's inner
    width ``cleanroom_width_m``. With ``equipment`` the tools' orientation is
    taken from their footprints, which are checked against the drawing.
    Lengths are rounded to ``snap_m``."""
    np, cv2 = _deps()
    img = _load(image).astype(np.float32)
    issues: list[str] = []

    # Each pixel takes the nearest colour: 0 background, 1 wall, 2 bay, 3.. tools, -1 none.
    best = np.full(img.shape[:2], np.inf, dtype=np.float32)
    cls = np.zeros(img.shape[:2], dtype=np.int32)
    for k, colour in enumerate([WHITE, legend.wall, legend.bay, *legend.tools.values()]):
        d = np.sqrt(((img - np.array(colour, dtype=np.float32)) ** 2).sum(axis=2))
        closer = d < best
        best[closer], cls[closer] = d[closer], k
    # Lines (wall, bay frames) are thin, so blur and compression fade them: they
    # take a wider tolerance than filled areas.
    walls_mask = (cls == 1) & (best <= 1.5 * legend.tolerance)
    bays_mask = (cls == 2) & (best <= 1.5 * legend.tolerance)
    cls[best > legend.tolerance] = -1

    # Cleanroom: the largest region the wall encloses.
    walls = _interiors(walls_mask, 100)
    room = max(walls, key=lambda b: b[2] * b[3]) if walls else None
    if room is None:
        issues.append("no cleanroom wall found; the image bounds stand for the cleanroom")
        room = (0, 0, img.shape[1], img.shape[0])
    if metres_per_px is None:
        if cleanroom_width_m is None:
            raise ValueError("give metres_per_px or cleanroom_width_m for the scale")
        metres_per_px = cleanroom_width_m / room[2]
    s = metres_per_px
    min_px = max(4, int(min_tool_area_m2 / (s * s)))

    # Bays: the regions their frames enclose. World metres from here on, y up.
    def box(x: int, y: int, w: int, h: int) -> Box:
        return (x * s, -(y + h) * s, (x + w) * s, -y * s)

    bays = [box(*b) for b in _interiors(bays_mask, min_px)]

    # Tools: connected regions of each tool colour.
    tools: list[_Tool] = []
    for k, etype in enumerate(legend.tools, start=3):
        solid = _morph(cls == k, cv2.MORPH_OPEN)  # drops fringes, text strokes and noise
        n, _, stats, _ = cv2.connectedComponentsWithStats(solid.astype(np.uint8), connectivity=8)
        if equipment is not None and etype not in equipment and n > 1:
            issues.append(f"legend type {etype} is not in the equipment catalogue")
        for i in range(1, n):
            x, y, w, h, area = (int(v) for v in stats[i])
            if area >= min_px:
                tools.append(_Tool(etype, (x + w / 2) * s, -(y + h / 2) * s, w * s, h * s))

    # Unknown colours of tool size (solid areas, not anti-aliased lines or text).
    solid = _morph(cls == -1, cv2.MORPH_OPEN, 5)
    n, labels, stats, _ = cv2.connectedComponentsWithStats(solid.astype(np.uint8), connectivity=8)
    unknown = [(int(stats[i][4]), i) for i in range(1, n) if stats[i][4] >= min_px]
    notes = []
    for _, i in sorted(unknown, reverse=True)[:5]:
        x, y, w, h, _ = stats[i]
        r, g, b = (int(v) for v in np.median(img[labels == i], axis=0))
        text = f"unknown colour ({r}, {g}, {b})"
        notes.append(Note(text, (x + w / 2) * s, -(y + h / 2) * s, "outline", box(x, y, w, h)))

    plan = assemble(
        tools, bays, box(*room), equipment=equipment, site_id=site_id, snap_m=snap_m, scale=s, issues=issues,
        notes=notes,
    )  # fmt: skip
    plan.image_px = (img.shape[1], img.shape[0])
    return plan


@dataclass
class _Tool:
    etype: str
    #: Centre, metres, y away from the bays' front.
    x: float
    y: float
    #: Extent along x and y.
    ex: float
    ey: float
    #: Rotation as drawn (CAD blocks); None: taken from the footprint.
    rot: float | None = None
    #: (width, depth) as drawn, before rotation (CAD blocks).
    size: tuple[float, float] | None = None
    tool_id: str | None = None


def assemble(
    tools: list[_Tool],
    bay_boxes: list[Box],
    room: Box,
    *,
    equipment: dict[str, EquipmentType] | None,
    site_id: str,
    snap_m: float,
    scale: float,
    issues: list[str],
    notes: Sequence[Note] = (),
    numbered: bool = False,
    bay_names: Sequence[str] | None = None,
    checked: Iterable[str] = (),
    known: Iterable[str] = (),
) -> FloorPlan:
    """Tools and bays found in a drawing (world metres, y up, the bays' front
    the lowest y) as a :class:`FloorPlan` in bay-grid coordinates. ``numbered``
    checks the tools' numbers. A corrected plan gives ``bay_names``, the ids of
    tools whose size was ``checked``, and of those whose number is ``known``."""
    given = list(issues)
    tagged = {t.tool_id for t in tools if t.tool_id}
    if bay_names is not None:
        pairs = sorted(zip(bay_boxes, bay_names, strict=True))
        bay_boxes, bay_names = [b for b, _ in pairs], [n for _, n in pairs]
    bay_boxes = sorted(bay_boxes)
    checked, known = set(checked), set(known)
    if not bay_boxes:
        issues.append("no bays found")
    ox = min((b[0] for b in bay_boxes), default=room[0])
    front = min((b[1] for b in bay_boxes), default=room[1])

    def xm(v: float) -> float:
        return _snap(v - ox, snap_m)

    def ym(v: float) -> float:
        return _snap(v - front, snap_m)

    def mark(kind: str, b: Box, name: str | None = None) -> Mark:
        found = Mark(kind, (b[0] - ox, b[1] - front, b[2] - ox, b[3] - front), name)  # type: ignore[arg-type]
        marks.append(found)
        return found

    def issue(text: str, about: Mark | None = None) -> None:
        issues.append(text)
        if about is not None:
            about.issues.append(text)

    marks: list[Mark] = []
    bay_marks = [mark("bay", b) for b in bay_boxes]
    tool_marks = {id(t): mark("tool", _outline(t)) for t in tools}
    by_id: dict[str, Mark] = {}
    about_notes: list[Mark] = []
    for text, x, y, kind, box, name in notes:
        here = [t for t in tools if _gap((x, y), _outline(t)) == 0] if box is None else []
        if name in by_id:
            about = by_id[name]
        elif here:
            about = tool_marks[id(min(here, key=lambda t: math.hypot(t.x - x, t.y - y)))]
        else:
            n = 1 + max((int(k[1:]) for k in by_id if k[0] == kind[0]), default=0)
            about = mark(kind, box or (x, y, x, y), name if name and name[1:].isdigit() else f"{kind[0]}{n}")
            by_id[about.id] = about  # type: ignore[index]
        about_notes.append(about)
        issue(f"{text} at x {xm(x):g} m, y {ym(y):g} m", about)

    def bay_of(t: _Tool) -> int | None:
        return next((j for j, (x0, y0, x1, y1) in enumerate(bay_boxes) if x0 <= t.x < x1 and y0 <= t.y < y1), None)

    in_bay = [bay_of(t) for t in tools]

    # Bay ids: bay-{type} when a bay holds one type only.
    types_in: dict[int, set[str]] = defaultdict(set)
    for t, bay in zip(tools, in_bay, strict=True):
        if bay is not None:
            types_in[bay].add(t.etype)
    bay_ids = []
    for j, (x0, *_) in enumerate(bay_boxes):
        held = types_in.get(j, set())
        own = f"bay-{next(iter(held))}" if len(held) == 1 else f"bay-{j + 1}"
        bay_ids.append(own if bay_names is None else bay_names[j])
        if not held:
            issue(f"{bay_ids[-1]} at x {xm(x0):g} m holds no tools", bay_marks[j])
    if bay_names is None and len(set(bay_ids)) < len(bay_ids):  # one type in several bays: number them all
        bay_ids = [f"bay-{j + 1}" for j in range(len(bay_boxes))]
    for found, name in zip(bay_marks, bay_ids, strict=True):
        found.id = name
    bays = [
        Bay(id=bay_ids[j], x_m=xm(x0), y_m=ym(y0), width_m=_snap(x1 - x0, snap_m), length_m=_snap(y1 - y0, snap_m))
        for j, (x0, y0, x1, y1) in enumerate(bay_boxes)
    ]

    # Placements, grouped by type, numbered along x then y as bay-grid does.
    by_type: dict[str, list[tuple[float, float, _Tool, int | None]]] = defaultdict(list)
    for t, bay in zip(tools, in_bay, strict=True):
        by_type[t.etype].append((xm(t.x), ym(t.y), t, bay))
    placements: list[Placement] = []
    order: dict[str, float] = {}
    for etype, items in by_type.items():
        items.sort(key=lambda i: (i[0], i[1]))
        order[etype] = items[0][0]
        fp = equipment[etype].footprint_m if equipment and etype in equipment else None
        used_bays = []
        for n, (x, y, t, bay) in enumerate(items, start=1):
            tool_id = t.tool_id = t.tool_id or f"{etype}-{n:02}"
            about = tool_marks[id(t)]
            about.id = tool_id
            if t.rot is not None:
                rot = round(t.rot % 360, 3)
                if fp is not None and t.size is not None:
                    w, d = (_snap(v, snap_m) for v in t.size)
                    if abs(w - fp[0]) > FOOTPRINT_TOLERANCE * fp[0] or abs(d - fp[1]) > FOOTPRINT_TOLERANCE * fp[1]:
                        issue(f"{tool_id}: drawn {w:g} x {d:g} m, footprint {fp[0]:g} x {fp[1]:g} m", about)
            else:
                rot = 0.0
                if fp is not None:
                    ex, ey = _snap(t.ex, snap_m), _snap(t.ey, snap_m)
                    fw, fd = fp
                    along_y = abs(ex - fd) + abs(ey - fw) < abs(ex - fw) + abs(ey - fd)
                    want = (fd, fw) if along_y else (fw, fd)
                    if tool_id not in checked and (
                        abs(ex - want[0]) > FOOTPRINT_TOLERANCE * want[0]
                        or abs(ey - want[1]) > FOOTPRINT_TOLERANCE * want[1]
                    ):
                        many = ex * ey / (fw * fd)
                        hint = f"; {many:.1f} footprints: touching tools?" if many > 1.5 else ""
                        issue(f"{tool_id}: drawn {ex:g} x {ey:g} m, footprint {fw:g} x {fd:g} m{hint}", about)
                    if along_y:  # facing the bay's aisle, as bay-grid turns them
                        rot = 90.0
                        if bay is not None:
                            rot = 90.0 if x < bays[bay].x_m + bays[bay].width_m / 2 else 270.0
            if bay is None:
                if bays:  # without bays one line says it all
                    issue(f"{tool_id} at x {x:g} m, y {y:g} m is in no bay", about)
                bay_id = f"bay-{etype}"
            else:
                bay_id = bays[bay].id
            if bay_id not in used_bays:
                used_bays.append(bay_id)
            placements.append(Placement(tool_id=tool_id, tool_group=etype, bay=bay_id, x_m=x, y_m=y, rotation_deg=rot))
        if len(used_bays) > 1:
            issues.append(f"{etype} stands in {', '.join(used_bays)}; the simulator moves its lots to the last")

    groups = [ToolGroup(id=t, equipment_type=t, count=len(by_type[t])) for t in sorted(by_type, key=order.get)]
    rank = {g.id: i for i, g in enumerate(groups)}
    placements.sort(key=lambda p: (rank[p.tool_group], p.x_m, p.y_m))
    seen: set[str] = set()
    for p in placements:
        if p.tool_id in seen:
            text = f"tool id {p.tool_id} is used twice"
            issues.append(text)
            flag(marks, text, [p.tool_id])
        seen.add(p.tool_id)

    widths = [b.width_m for b in bays]
    gaps = [b.x_m - a.x_m - a.width_m for a, b in zip(bays, bays[1:], strict=False)]
    site = SiteSpec(
        id=site_id,
        cleanroom_width_m=_snap(room[2] - room[0], snap_m),
        cleanroom_length_m=_snap(room[3] - room[1], snap_m),
        bay_width_m=_snap(median(widths), snap_m) if widths else 6.0,
        aisle_width_m=_snap(median(gaps), snap_m) if gaps and median(gaps) > 0 else 3.0,
    )
    layout = Layout(id=f"layout-{site_id}", site_id=site_id, bays=bays, placements=placements, issues=[])
    if numbered:
        for text, ids in numbering(placements):
            if not known.issuperset(ids):
                issues.append(text)
                flag(marks, text, ids)
    reading = Reading(
        tools, tagged, list(zip(bay_ids, bay_boxes, strict=True)), room,
        [n._replace(id=m.id) for n, m in zip(notes, about_notes, strict=True)], given,
        equipment, site_id, snap_m, scale, numbered,
    )  # fmt: skip
    return FloorPlan(
        site=site, tool_groups=groups, layout=layout, metres_per_unit=scale, issues=issues, origin_m=(ox, front),
        marks=marks, reading=reading,
    )  # fmt: skip


def flag(marks: Iterable[Mark], text: str, tool_ids: Iterable[str]) -> None:
    """Notes an issue at the tools it names."""
    ids = set(tool_ids)
    for m in marks:
        if m.kind == "tool" and m.id in ids and text not in m.issues:
            m.issues.append(text)


#: How far from a tool's outline a port still belongs to the tool (metres).
PORT_REACH_M = 0.5


def _outline(t: _Tool) -> Box:
    return (t.x - t.ex / 2, t.y - t.ey / 2, t.x + t.ex / 2, t.y + t.ey / 2)


def _gap(p: tuple[float, float], b: Box) -> float:
    """Distance from a point to a box (0 inside)."""
    dx = max(b[0] - p[0], 0.0, p[0] - b[2])
    dy = max(b[1] - p[1], 0.0, p[1] - b[3])
    return math.hypot(dx, dy)


def attach_amhs(
    plan: FloorPlan,
    tools: list[_Tool],
    bay_boxes: list[Box],
    rails: list[tuple[list[tuple[float, float]], bool]],
    points: list[tuple[float, float, bool]],
    tool_ports: list[tuple[int, float, float]],
    *,
    snap_m: float,
    speed_m_s: float,
    vehicles: int,
    issues: list[str],
    what: str = "rails",
) -> None:
    """Sets ``plan.amhs`` from an AMHS drawn with the plan, all in world
    metres (y up): ``rails`` as (points, two way), ``points`` as (x, y,
    stocker), ``tool_ports`` as (tool index, x, y). A point within
    ``PORT_REACH_M`` of a tool is its load port, else the nearest bay's
    port; stockers are ``port-STOCKER``, ``port-STOCKER2``, ...; the network
    is ``wafertwin_amhs::rail_graph``'s."""
    ox, oy = plan.origin_m

    def at(x: float, y: float) -> tuple[float, float]:
        return _snap(x - ox, snap_m), _snap(y - oy, snap_m)

    if not rails:
        if points or tool_ports:
            issues.append(f"ports but no {what}")
        return
    ports: list[dict[str, Any]] = []
    for k, x, y in tool_ports:
        tid = tools[k].tool_id
        ports.append({"id": f"tool-{tid}", "x_m": at(x, y)[0], "y_m": at(x, y)[1], "tool_id": tid})
    bay_ids = [b.id for b in plan.layout.bays]
    boxes = sorted(bay_boxes)
    stockers = 0
    for x, y, is_stocker in points:
        if is_stocker:
            stockers += 1
            sid = "port-STOCKER" if stockers == 1 else f"port-STOCKER{stockers}"
            ports.append({"id": sid, "x_m": at(x, y)[0], "y_m": at(x, y)[1], "kind": "stocker"})
            continue
        near = [k for k, t in enumerate(tools) if _gap((x, y), _outline(t)) <= PORT_REACH_M]
        if near:
            tid = tools[min(near, key=lambda k: _gap((x, y), _outline(tools[k])))].tool_id
            ports.append({"id": f"tool-{tid}", "x_m": at(x, y)[0], "y_m": at(x, y)[1], "tool_id": tid})
            continue
        if not boxes:
            issues.append(f"port at x {at(x, y)[0]:g} m, y {at(x, y)[1]:g} m: no bay")
            continue
        j = min(range(len(boxes)), key=lambda j: _gap((x, y), boxes[j]))
        ports.append({"id": f"port-{bay_ids[j]}", "x_m": at(x, y)[0], "y_m": at(x, y)[1]})
    lines = [{"points": [at(*p) for p in pts], "two_way": two_way} for pts, two_way in rails]
    out = json.loads(
        engine.call(
            engine.get().rail_graph, json.dumps(lines), json.dumps(ports), f"amhs-{plan.layout.id}", speed_m_s, vehicles
        )
    )
    plan.amhs = AmhsGraph.model_validate(out["graph"])
    issues.extend(f"amhs: {i}" for i in out["issues"])
    have = {n.id for n in plan.amhs.nodes}
    for b in plan.layout.bays:
        if f"port-{b.id}" not in have:
            issues.append(f"amhs: {b.id} has no port")


def render_floorplan(
    layout: Layout,
    equipment: dict[str, EquipmentType],
    legend: Legend,
    *,
    site: SiteSpec | None = None,
    tool_groups: Sequence[ToolGroup] = (),
    px_per_m: float = 20.0,
    margin_m: float = 5.0,
    labels: bool = True,
) -> np.ndarray:
    """Draws a layout to the convention :func:`read_floorplan` reads (an RGB
    array): wall, bay frames, tools filled in their type's colour, and bay
    names behind the bays. A placement's group is its equipment type unless
    ``tool_groups`` says otherwise. The cleanroom is ``site``'s size, its inner left
    and front edges ``margin_m`` from the bays, else the bays plus
    ``margin_m`` on every side."""
    np, cv2 = _deps()
    type_of = {g.id: g.equipment_type for g in tool_groups}
    left = min((b.x_m for b in layout.bays), default=0.0) - margin_m
    front = min((b.y_m for b in layout.bays), default=0.0) - margin_m
    if site is not None:
        width, length = site.cleanroom_width_m, site.cleanroom_length_m
    else:
        width = max((b.x_m + b.width_m for b in layout.bays), default=0.0) + margin_m - left
        length = max((b.y_m + b.length_m for b in layout.bays), default=0.0) + margin_m - front
    pad = 20
    ox, oy = pad - left * px_per_m, pad + (front + length) * px_per_m  # pixel of (0, 0)
    w_px, h_px = int(round(width * px_per_m)) + 2 * pad, int(round(length * px_per_m)) + 2 * pad
    img = np.full((h_px, w_px, 3), WHITE, dtype=np.uint8)

    def box(x0: float, y0: float, x1: float, y1: float) -> tuple[int, int, int, int]:
        """Pixel rows/columns [r0, r1) x [c0, c1) of a rectangle in metres."""
        return (int(round(oy - y1 * px_per_m)), int(round(oy - y0 * px_per_m)), int(round(ox + x0 * px_per_m)),
                int(round(ox + x1 * px_per_m)))  # fmt: skip

    def frame(r0: int, r1: int, c0: int, c1: int, t: int, colour: Rgb) -> None:
        img[r0 - t : r1 + t, c0 - t : c1 + t] = colour
        img[r0:r1, c0:c1] = WHITE

    frame(*box(left, front, left + width, front + length), 4, legend.wall)
    for b in layout.bays:
        frame(*box(b.x_m, b.y_m, b.x_m + b.width_m, b.y_m + b.length_m), 3, legend.bay)
        if labels:
            r0, _, c0, _ = box(b.x_m, b.y_m, b.x_m, b.y_m + b.length_m)
            cv2.putText(img, b.id, (c0, r0 - 8), cv2.FONT_HERSHEY_SIMPLEX, 0.35, legend.wall, 1, cv2.LINE_AA)
    for p in layout.placements:
        etype = type_of.get(p.tool_group, p.tool_group)
        w, d = equipment[etype].footprint_m
        ex, ey = (d, w) if p.rotation_deg % 180 == 90 else (w, d)
        r0, r1, c0, c1 = box(p.x_m - ex / 2, p.y_m - ey / 2, p.x_m + ex / 2, p.y_m + ey / 2)
        img[r0:r1, c0:c1] = legend.tools[etype]
    return img


def write_png(image: np.ndarray, path: str | Path) -> None:
    """Writes an RGB array as PNG."""
    np, cv2 = _deps()
    ok, data = cv2.imencode(".png", cv2.cvtColor(np.asarray(image), cv2.COLOR_RGB2BGR))
    if not ok:  # pragma: no cover
        raise ValueError("PNG encoding failed")
    Path(path).write_bytes(data.tobytes())


_NUMBERED = re.compile(r"^(.*?)[-_ ]?(\d+)$")


def check_numbers(placements: Sequence[Placement]) -> list[str]:
    """Tool ids that break their type's numbering: a tag read wrongly leaves a
    number out and gives another one twice or beyond the count. One line per
    type, with the place of each tool to look at. Types start at 1 when most
    do, else at their lowest number."""
    return [line for line, _ in numbering(placements)]


def numbering(placements: Sequence[Placement]) -> list[tuple[str, list[str]]]:
    """The lines of :func:`check_numbers`, each with the ids of the tools to look at."""
    series: dict[str, list[tuple[int, Placement]]] = defaultdict(list)
    for p in placements:
        if m := _NUMBERED.match(p.tool_id):
            series[m[1]].append((int(m[2]), p))
    from_one = 2 * sum(any(n == 1 for n, _ in s) for s in series.values()) > len(series)
    found = []
    for name, tools in series.items():
        have = Counter(n for n, _ in tools)
        start = 1 if from_one else min(have)
        want = range(start, start + len(tools))
        missing = [n for n in want if n not in have]
        if not missing:
            continue
        digits = Counter(len(p.tool_id) - len(p.tool_id.rstrip("0123456789")) for _, p in tools).most_common(1)[0][0]
        sep = Counter(p.tool_id[len(name) :].rstrip("0123456789") for _, p in tools).most_common(1)[0][0]
        lost = ", ".join(f"{name}{sep}{n:0{digits}}" for n in missing)
        odd = [p for n, p in tools if n not in want or have[n] > 1]
        places = ", ".join(f"{p.tool_id} at x {p.x_m:g} m, y {p.y_m:g} m" for p in odd)
        found.append((f"{len(tools)} {name} tools but no {lost}; check {places}", [p.tool_id for p in odd]))
    return found


def check_plan(
    plan: FloorPlan,
    *,
    tool_groups: Sequence[ToolGroup] = (),
    routes: dict[str, Route] | None = None,
    tool_ids: Iterable[str] = (),
) -> list[str]:
    """What a drawing's tools and a fab spec say differently, one line each:
    the tools' numbering (:func:`check_numbers`), the number of tools per
    equipment type against ``tool_groups``, types ``routes`` need and the
    drawing lacks, and the ids against ``tool_ids``, the line's full list
    (given, it takes the numbering's place)."""
    placements = plan.layout.placements
    found: list[str] = []
    if known := set(tool_ids):
        drawn = {p.tool_id for p in placements}
        if lost := sorted(known - drawn):
            found.append(f"not in the drawing: {', '.join(lost)}")
        found += [
            f"{p.tool_id} at x {p.x_m:g} m, y {p.y_m:g} m is not in the list of tools"
            for p in placements
            if p.tool_id not in known
        ]
    else:
        found += check_numbers(placements)
    have: Counter[str] = Counter()
    for g in plan.tool_groups:
        have[g.equipment_type] += g.count
    if tool_groups:
        want: Counter[str] = Counter()
        for g in tool_groups:
            want[g.equipment_type] += g.count
        for t in sorted(want.keys() | have.keys()):
            if want[t] != have[t]:
                found.append(f"{t}: {have[t]} tools drawn, {want[t]} in the spec")
    needed = {s.tool_group for r in (routes or {}).values() for s in r.steps}
    there = have.keys() | {g.id for g in plan.tool_groups}
    counted = {v for g in tool_groups for v in (g.id, g.equipment_type)}
    found += [f"no {t} drawn, but the routes need it" for t in sorted(needed - there - counted)]
    return found


__all__ = [
    "FloorPlan",
    "Legend",
    "Mark",
    "check_numbers",
    "check_plan",
    "read_floorplan",
    "render_floorplan",
    "write_png",
]
