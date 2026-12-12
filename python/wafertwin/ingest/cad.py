"""Floor plans as CAD drawings (DXF): read tools, bays and the cleanroom.

Fab layouts are drawn in CAD with one block per tool type. :func:`read_dxf`
reads a DXF drawing (export DWG to DXF first):

- each tool is an INSERT of a block whose name is its equipment type, or is
  mapped to one by ``blocks``; the block's extent is the tool's footprint
  (width along the block's x, depth along its y), the insert's rotation is
  the tool's; an attribute ``ID`` (or ``TAG``, ``TOOL_ID``) names the tool;
- each bay is a closed polyline on layer ``BAY``, the bays' front (the AMHS
  side) at their lowest y;
- the cleanroom is the largest closed polyline on layer ``WALL``;
- units from the drawing's ``$INSUNITS`` (millimetres when unset) or
  ``units_m``;
- optionally the AMHS: rails as lines or polylines on layer ``RAIL`` (one
  way, in drawing direction) or ``RAIL2`` (both ways), ports as points on
  layer ``PORT`` (in a tool block or in the plan: within 0.5 m of a tool's
  outline its load port, else the nearest bay's port) and stockers as points
  on ``STOCKER``. ``FloorPlan.amhs`` is then the network
  (``wafertwin_amhs::rail_graph``), the simulator carries lots on its
  intrabay rails.

Blocks that are no equipment type (doors, columns, title blocks) are listed
in the issues and skipped. The result is the :class:`~.floorplan.FloorPlan`
the image reader gives. :func:`write_dxf` draws a layout to this convention.

Needs the ``cad`` extra (ezdxf): ``pip install wafertwin[cad]``.
"""

from __future__ import annotations

import json
import math
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from wafertwin.core import AmhsGraph, EquipmentType, Layout, SiteSpec, ToolGroup, engine

from .floorplan import Box, FloorPlan, _snap, _Tool, assemble

ID_TAGS = ("ID", "TAG", "TOOL_ID")


@dataclass
class DxfLayers:
    wall: str = "WALL"
    bay: str = "BAY"
    rail: str = "RAIL"
    rail_two_way: str = "RAIL2"
    port: str = "PORT"
    stocker: str = "STOCKER"


#: A port this close to a tool's outline (metres) is the tool's load port.
PORT_REACH_M = 0.5


def _ezdxf() -> Any:
    try:
        import ezdxf
    except ImportError as e:  # pragma: no cover - depends on the environment
        raise ImportError("DXF drawings need ezdxf: pip install wafertwin[cad]") from e
    return ezdxf


def _box(entities: Any, scale: float) -> Box | None:
    from ezdxf import bbox

    ext = bbox.extents(entities)
    if not ext.has_data:
        return None
    return (ext.extmin.x * scale, ext.extmin.y * scale, ext.extmax.x * scale, ext.extmax.y * scale)


def read_dxf(
    path: str | Path,
    *,
    equipment: dict[str, EquipmentType] | None = None,
    blocks: dict[str, str] | None = None,
    layers: DxfLayers | None = None,
    units_m: float | None = None,
    site_id: str = "drawing",
    snap_m: float = 0.001,
    speed_m_s: float = 3.0,
    vehicles: int = 10,
) -> FloorPlan:
    """Reads a DXF floor plan drawn to the module's convention. ``blocks``
    maps block names to equipment types (default: a block named like a type
    in ``equipment``, or any block without ``equipment``). Lengths are
    rounded to ``snap_m``."""
    ezdxf = _ezdxf()
    from ezdxf import units

    layers = layers or DxfLayers()
    try:
        doc = ezdxf.readfile(str(path))
    except (OSError, ezdxf.DXFError) as e:
        raise ValueError(f"cannot read DXF {path}: {e}") from e
    msp = doc.modelspace()
    issues: list[str] = []
    if units_m is None:
        code = doc.header.get("$INSUNITS", 0)
        if code == 0:
            issues.append("the drawing has no units ($INSUNITS); millimetres assumed")
            code = units.MM
        units_m = units.conversion_factor(code, units.M)
    s = units_m

    def closed_on(layer: str) -> list[Box]:
        found = []
        for e in msp.query("LWPOLYLINE POLYLINE"):
            if e.dxf.layer.upper() == layer.upper() and e.is_closed and (b := _box([e], s)) is not None:
                found.append(b)
        return found

    walls = closed_on(layers.wall)
    room = max(walls, key=lambda b: (b[2] - b[0]) * (b[3] - b[1])) if walls else None
    if room is None:
        issues.append(f"no closed polyline on layer {layers.wall}; the drawing's extent stands for the cleanroom")
        room = _box(msp, s) or (0.0, 0.0, 1.0, 1.0)
    bays = closed_on(layers.bay)

    def etype_of(name: str) -> str | None:
        if blocks is not None:
            return blocks.get(name)
        return name if equipment is None or name in equipment else None

    def on(e: Any, layer: str) -> bool:
        return e.dxf.layer.upper() == layer.upper()

    tools: list[_Tool] = []
    tool_ports: list[tuple[int, float, float]] = []  # tool index, world x, y
    skipped: Counter[str] = Counter()
    sizes: dict[str, tuple[float, float, float, float] | None] = {}
    for ins in msp.query("INSERT"):
        name = ins.dxf.name
        etype = etype_of(name)
        if etype is None:
            skipped[name] += 1
            continue
        if name not in sizes:  # the block's own extent, without attribute definitions
            geometry = [e for e in doc.blocks[name] if e.dxftype() not in ("ATTDEF",)]
            sizes[name] = _box(geometry, 1.0)
        local = sizes[name]
        if local is None:
            issues.append(f"block {name} has no geometry")
            continue
        x0, y0, x1, y1 = local
        m = ins.matrix44()
        corners = [m.transform((x, y, 0)) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        xs, ys = [c.x * s for c in corners], [c.y * s for c in corners]
        centre = m.transform(((x0 + x1) / 2, (y0 + y1) / 2, 0))
        sx, sy = abs(ins.dxf.xscale), abs(ins.dxf.yscale)
        tool_id = next((ins.get_attrib_text(t).strip() for t in ID_TAGS if ins.has_attrib(t)), None) or None
        for e in doc.blocks[name]:
            if e.dxftype() == "POINT" and on(e, layers.port):
                p = m.transform(e.dxf.location)
                tool_ports.append((len(tools), p.x * s, p.y * s))
        tools.append(
            _Tool(
                etype,
                centre.x * s,
                centre.y * s,
                max(xs) - min(xs),
                max(ys) - min(ys),
                rot=ins.dxf.rotation,
                size=((x1 - x0) * sx * s, (y1 - y0) * sy * s),
                tool_id=tool_id,
            )
        )
    for name, n in sorted(skipped.items()):
        issues.append(f"block {name} ({n} inserts) is no equipment type; skipped")
    if equipment is not None:
        for t in sorted({t.etype for t in tools} - set(equipment)):
            issues.append(f"type {t} is not in the equipment catalogue")

    plan = assemble(tools, bays, room, equipment=equipment, site_id=site_id, snap_m=snap_m, scale=s, issues=issues)

    # The AMHS: rails and ports, in the layout's coordinates.
    ox, oy = plan.origin_m

    def at(x: float, y: float) -> tuple[float, float]:
        return _snap(x - ox, snap_m), _snap(y - oy, snap_m)

    rails = []
    for e in msp.query("LINE LWPOLYLINE POLYLINE"):
        two_way = on(e, layers.rail_two_way)
        if not (two_way or on(e, layers.rail)):
            continue
        if e.dxftype() == "LINE":
            pts = [e.dxf.start, e.dxf.end]
        else:
            pts = list(e.get_points("xy") if e.dxftype() == "LWPOLYLINE" else e.points())
            if e.is_closed:
                pts.append(pts[0])
        rails.append({"points": [at(p[0] * s, p[1] * s) for p in pts], "two_way": two_way})
    points = [(e, on(e, layers.stocker)) for e in msp.query("POINT") if on(e, layers.port) or on(e, layers.stocker)]
    if not rails:
        if points or tool_ports:
            issues.append("ports but no rails on layer " + layers.rail)
        return plan

    ports: list[dict[str, Any]] = []
    for k, x, y in tool_ports:
        tid = tools[k].tool_id
        ports.append({"id": f"tool-{tid}", "x_m": at(x, y)[0], "y_m": at(x, y)[1], "tool_id": tid})
    bay_ids = [b.id for b in plan.layout.bays]
    stockers = 0
    for e, is_stocker in points:
        x, y = e.dxf.location.x * s, e.dxf.location.y * s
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
        boxes = sorted(bays)
        if not boxes:
            issues.append(f"port at x {at(x, y)[0]:g} m, y {at(x, y)[1]:g} m: no bay")
            continue
        j = min(range(len(boxes)), key=lambda j: _gap((x, y), boxes[j]))
        ports.append({"id": f"port-{bay_ids[j]}", "x_m": at(x, y)[0], "y_m": at(x, y)[1]})
    out = json.loads(
        engine.call(
            engine.get().rail_graph, json.dumps(rails), json.dumps(ports), f"amhs-{plan.layout.id}", speed_m_s, vehicles
        )
    )
    plan.amhs = AmhsGraph.model_validate(out["graph"])
    issues.extend(f"amhs: {i}" for i in out["issues"])
    have = {n.id for n in plan.amhs.nodes}
    for b in plan.layout.bays:
        if f"port-{b.id}" not in have:
            issues.append(f"amhs: {b.id} has no port")
    return plan


def _outline(t: _Tool) -> Box:
    return (t.x - t.ex / 2, t.y - t.ey / 2, t.x + t.ex / 2, t.y + t.ey / 2)


def _gap(p: tuple[float, float], b: Box) -> float:
    """Distance from a point to a box (0 inside)."""
    dx = max(b[0] - p[0], 0.0, p[0] - b[2])
    dy = max(b[1] - p[1], 0.0, p[1] - b[3])
    return math.hypot(dx, dy)


def write_dxf(
    layout: Layout,
    equipment: dict[str, EquipmentType],
    path: str | Path,
    *,
    site: SiteSpec | None = None,
    tool_groups: Sequence[ToolGroup] = (),
    margin_m: float = 5.0,
    amhs: AmhsGraph | None = None,
) -> None:
    """Draws a layout as a DXF in millimetres to the convention
    :func:`read_dxf` reads: one block per equipment type (its footprint, base
    point at a corner, attribute ``ID``), bays on ``BAY``, the cleanroom on
    ``WALL`` (``site``'s size, else the bays plus ``margin_m``), bay names
    on ``TEXT``; with ``amhs`` its edges as lines on ``RAIL`` (``RAIL2``
    where they run both ways), its ports on ``PORT`` and stockers on
    ``STOCKER``."""
    ezdxf = _ezdxf()
    from ezdxf import units
    from ezdxf.math import Vec2

    mm = 1000.0
    doc = ezdxf.new("R2010")
    doc.units = units.MM
    for name, colour in (("WALL", 7), ("BAY", 5), ("TOOLS", 3), ("TEXT", 7)):
        doc.layers.add(name, color=colour)
    msp = doc.modelspace()

    def rect(x0: float, y0: float, x1: float, y1: float, layer: str) -> None:
        pts = [(x0 * mm, y0 * mm), (x1 * mm, y0 * mm), (x1 * mm, y1 * mm), (x0 * mm, y1 * mm)]
        msp.add_lwpolyline(pts, close=True, dxfattribs={"layer": layer})

    left = min((b.x_m for b in layout.bays), default=0.0) - margin_m
    front = min((b.y_m for b in layout.bays), default=0.0) - margin_m
    if site is not None:
        width, length = site.cleanroom_width_m, site.cleanroom_length_m
    else:
        width = max((b.x_m + b.width_m for b in layout.bays), default=0.0) + margin_m - left
        length = max((b.y_m + b.length_m for b in layout.bays), default=0.0) + margin_m - front
    rect(left, front, left + width, front + length, "WALL")
    for b in layout.bays:
        rect(b.x_m, b.y_m, b.x_m + b.width_m, b.y_m + b.length_m, "BAY")
        text = msp.add_text(b.id, height=300, dxfattribs={"layer": "TEXT"})
        text.set_placement((b.x_m * mm, (b.y_m + b.length_m + 0.3) * mm))

    type_of = {g.id: g.equipment_type for g in tool_groups}
    for p in layout.placements:
        etype = type_of.get(p.tool_group, p.tool_group)
        w, d = equipment[etype].footprint_m
        if etype not in doc.blocks:
            block = doc.blocks.new(etype)
            block.add_lwpolyline([(0, 0), (w * mm, 0), (w * mm, d * mm), (0, d * mm)], close=True)
            block.add_attdef("ID", (100, 100), dxfattribs={"height": 250})
        # the block's centre (w/2, d/2), turned by the rotation, lands on the placement
        offset = Vec2(w * mm / 2, d * mm / 2).rotate_deg(p.rotation_deg)
        insert = Vec2(p.x_m * mm, p.y_m * mm) - offset
        ref = msp.add_blockref(etype, insert, dxfattribs={"layer": "TOOLS", "rotation": p.rotation_deg})
        ref.add_auto_attribs({"ID": p.tool_id})
    if amhs is not None:
        for name, colour in (("RAIL", 1), ("RAIL2", 1), ("PORT", 6), ("STOCKER", 6)):
            doc.layers.add(name, color=colour)
        at = {n.id: (n.x_m * mm, n.y_m * mm) for n in amhs.nodes}
        pairs = {(e.src, e.dst) for e in amhs.edges}
        for e in amhs.edges:
            back = (e.dst, e.src) in pairs
            if (back and e.dst < e.src) or e.length_m < 0.001:
                continue  # drawn once, on RAIL2; a port on the rail needs no spur
            msp.add_line(at[e.src], at[e.dst], dxfattribs={"layer": "RAIL2" if back else "RAIL"})
        for n in amhs.nodes:
            if n.kind != "junction":
                msp.add_point(at[n.id], dxfattribs={"layer": "STOCKER" if n.kind == "stocker" else "PORT"})
    doc.saveas(str(path))


__all__ = ["DxfLayers", "read_dxf", "write_dxf"]
