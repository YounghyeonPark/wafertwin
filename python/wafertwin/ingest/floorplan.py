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

from collections import defaultdict
from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path
from statistics import median
from typing import TYPE_CHECKING, Any

from wafertwin.core import Bay, EquipmentType, Layout, Placement, SiteSpec, ToolGroup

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


@dataclass
class FloorPlan:
    site: SiteSpec
    tool_groups: list[ToolGroup]
    layout: Layout
    metres_per_px: float
    issues: list[str] = field(default_factory=list)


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

    # Bays: the regions their frames enclose, left to right.
    bays_px = sorted(_interiors(bays_mask, min_px), key=lambda b: (b[0], b[1]))
    if not bays_px:
        issues.append("no bays found")
    x0 = min((b[0] for b in bays_px), default=room[0])
    front = max((b[1] + b[3] for b in bays_px), default=room[1] + room[3])

    def xm(px: float) -> float:
        return _snap((px - x0) * s, snap_m)

    def ym(py: float) -> float:
        return _snap((front - py) * s, snap_m)

    # Tools: connected regions of each tool colour.
    tools: list[tuple[str, float, float, float, float, int | None]] = []  # type, x, y, ex, ey, bay
    for k, etype in enumerate(legend.tools, start=3):
        solid = _morph(cls == k, cv2.MORPH_OPEN)  # drops fringes, text strokes and noise
        n, _, stats, _ = cv2.connectedComponentsWithStats(solid.astype(np.uint8), connectivity=8)
        if equipment is not None and etype not in equipment and n > 1:
            issues.append(f"legend type {etype} is not in the equipment catalogue")
        for i in range(1, n):
            x, y, w, h, area = (int(v) for v in stats[i])
            if area < min_px:
                continue
            cx, cy = x + w / 2, y + h / 2
            bay = next(
                (j for j, (bx, by, bw, bh) in enumerate(bays_px) if bx <= cx < bx + bw and by <= cy < by + bh), None
            )
            tools.append((etype, xm(cx), ym(cy), _snap(w * s, snap_m), _snap(h * s, snap_m), bay))

    # Unknown colours of tool size (solid areas, not anti-aliased lines or text).
    solid = _morph(cls == -1, cv2.MORPH_OPEN, 5)
    n, labels, stats, _ = cv2.connectedComponentsWithStats(solid.astype(np.uint8), connectivity=8)
    unknown = [(int(stats[i][4]), i) for i in range(1, n) if stats[i][4] >= min_px]
    for _, i in sorted(unknown, reverse=True)[:5]:
        x, y, w, h, _ = stats[i]
        cx, cy = x + w / 2, y + h / 2
        r, g, b = (int(v) for v in np.median(img[labels == i], axis=0))
        issues.append(f"unknown colour ({r}, {g}, {b}) at x {xm(cx):g} m, y {ym(cy):g} m")

    # Bay ids: bay-{type} when a bay holds one type only.
    types_in: dict[int, set[str]] = defaultdict(set)
    for etype, *_, bay in tools:
        if bay is not None:
            types_in[bay].add(etype)
    bay_ids = []
    for j, (bx, *_) in enumerate(bays_px):
        held = types_in.get(j, set())
        bay_ids.append(f"bay-{next(iter(held))}" if len(held) == 1 else f"bay-{j + 1}")
        if not held:
            issues.append(f"{bay_ids[-1]} at x {xm(bx):g} m holds no tools")
    if len(set(bay_ids)) < len(bay_ids):  # one type in several bays: number them all
        bay_ids = [f"bay-{j + 1}" for j in range(len(bays_px))]
    bays = [
        Bay(id=bay_ids[j], x_m=xm(bx), y_m=ym(by + bh), width_m=_snap(bw * s, snap_m), length_m=_snap(bh * s, snap_m))
        for j, (bx, by, bw, bh) in enumerate(bays_px)
    ]

    # Placements, grouped by type, numbered along x then y as bay-grid does.
    by_type: dict[str, list[tuple[float, float, float, float, int | None]]] = defaultdict(list)
    for etype, *rest in tools:
        by_type[etype].append(tuple(rest))  # type: ignore[arg-type]
    placements: list[Placement] = []
    order: dict[str, float] = {}
    for etype, items in by_type.items():
        items.sort(key=lambda t: (t[0], t[1]))
        order[etype] = min(t[0] for t in items)
        fp = equipment[etype].footprint_m if equipment and etype in equipment else None
        used_bays = []
        for n_, (x, y, ex, ey, bay) in enumerate(items, start=1):
            tool_id = f"{etype}-{n_:02}"
            rot = 0.0
            if fp is not None:
                fw, fd = fp
                along_y = abs(ex - fd) + abs(ey - fw) < abs(ex - fw) + abs(ey - fd)
                want = (fd, fw) if along_y else (fw, fd)
                if (
                    abs(ex - want[0]) > FOOTPRINT_TOLERANCE * want[0]
                    or abs(ey - want[1]) > FOOTPRINT_TOLERANCE * want[1]
                ):
                    many = ex * ey / (fw * fd)
                    hint = f"; {many:.1f} footprints: touching tools?" if many > 1.5 else ""
                    issues.append(f"{tool_id}: drawn {ex:g} x {ey:g} m, footprint {fw:g} x {fd:g} m{hint}")
                if along_y:
                    rot = 90.0
                    if bay is not None:
                        b = bays[bay]
                        rot = 90.0 if x < b.x_m + b.width_m / 2 else 270.0
            if bay is None:
                issues.append(f"{tool_id} at x {x:g} m, y {y:g} m is in no bay")
                bay_id = f"bay-{etype}"
            else:
                bay_id = bays[bay].id
            if bay_id not in used_bays:
                used_bays.append(bay_id)
            placements.append(Placement(tool_id=tool_id, tool_group=etype, bay=bay_id, x_m=x, y_m=y, rotation_deg=rot))
        if len(used_bays) > 1:
            issues.append(f"{etype} stands in {', '.join(used_bays)}; the simulator moves its lots to the last")

    groups = [ToolGroup(id=t, equipment_type=t, count=len(by_type[t])) for t in sorted(by_type, key=order.get)]
    placements.sort(key=lambda p: ([g.id for g in groups].index(p.tool_group), p.tool_id))

    widths = [b.width_m for b in bays]
    gaps = [b.x_m - a.x_m - a.width_m for a, b in zip(bays, bays[1:], strict=False)]
    site = SiteSpec(
        id=site_id,
        cleanroom_width_m=_snap(room[2] * s, snap_m),
        cleanroom_length_m=_snap(room[3] * s, snap_m),
        bay_width_m=_snap(median(widths), snap_m) if widths else 6.0,
        aisle_width_m=_snap(median(gaps), snap_m) if gaps and median(gaps) > 0 else 3.0,
    )
    layout = Layout(id=f"layout-{site_id}", site_id=site_id, bays=bays, placements=placements, issues=[])
    return FloorPlan(site=site, tool_groups=groups, layout=layout, metres_per_px=s, issues=issues)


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


__all__ = ["FloorPlan", "Legend", "read_floorplan", "render_floorplan", "write_png"]
