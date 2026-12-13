"""Floor plans from BIM models (IFC): read tools, bays and the cleanroom.

Building models come as IFC (ISO 16739; IFC2X3, IFC4 and IFC4X3 alike).
:func:`read_ifc` reads one to this convention:

- each tool is an ``IfcBuildingElementProxy``, ``IfcFurnishingElement`` or
  ``IfcDistributionElement`` (and their subtypes, e.g.
  ``IfcFlowTerminal``); its equipment type is its ``ObjectType``, else the
  name of its type object (``IfcRelDefinesByType``), mapped by ``types``
  when given; ``Tag`` (else ``Name``) is the tool id; its footprint is the
  extent of its body in its own x and y, its rotation that of its placement
  about z;
- each bay is an ``IfcSpace`` whose ``Name``, ``LongName`` or ``ObjectType``
  starts with ``BAY`` (``bay_prefix``); the bays' front (the AMHS side) is at
  their lowest y;
- the cleanroom is the ``IfcSpace`` named ``CLEANROOM`` (``cleanroom``),
  else the largest other space, else the model's extent;
- lengths in metres whatever the model's units (``metres_per_unit`` reports
  them);
- optionally the AMHS: elements of any class whose ``ObjectType`` (else type
  object name) is ``RAIL`` (one way, in the order of its points) or
  ``RAIL2`` (both ways), with an ``Axis`` representation (``IfcPolyline`` or
  ``IfcIndexedPolyCurve``); ``PORT`` and ``STOCKER`` elements at their
  placement's origin (a port within 0.5 m of a tool is its load port, else
  the nearest bay's). ``FloorPlan.amhs`` is then the network, as from a DXF
  (:func:`~.cad.read_dxf`). Names in :class:`IfcAmhs`.

Elements of other types (proxies for columns, pumps) are listed in the issues
and skipped. The result is the :class:`~.floorplan.FloorPlan` the image and
DXF readers give. :func:`write_ifc` writes a layout to this convention
(IFC4, millimetres, extruded rectangles; the AMHS as ``IfcTransportElement``
with ``USERDEFINED`` type).

Needs the ``cad`` extra (ifcopenshell): ``pip install wafertwin[cad]``.
"""

from __future__ import annotations

import math
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from wafertwin.core import AmhsGraph, EquipmentType, Layout, SiteSpec, ToolGroup

from .floorplan import Box, FloorPlan, _Tool, assemble, attach_amhs

#: IFC classes (with their subtypes) that stand for tools.
TOOL_CLASSES = ("IfcBuildingElementProxy", "IfcFurnishingElement", "IfcDistributionElement")


@dataclass(frozen=True)
class IfcAmhs:
    """``ObjectType`` values (case ignored) of the AMHS elements."""

    rail: str = "RAIL"
    rail_two_way: str = "RAIL2"
    port: str = "PORT"
    stocker: str = "STOCKER"


def _ifc() -> Any:
    try:
        import ifcopenshell
        import ifcopenshell.geom
        import ifcopenshell.util.element
        import ifcopenshell.util.placement
        import ifcopenshell.util.shape
        import ifcopenshell.util.unit
    except ImportError as e:  # pragma: no cover - depends on the environment
        raise ImportError("IFC models need ifcopenshell: pip install wafertwin[cad]") from e
    return ifcopenshell


def _shape(ifc: Any, settings: Any, element: Any) -> tuple[list[tuple[float, float]], Any] | None:
    """The body's vertices in the element's own x, y (metres) and its 4 x 4
    placement matrix, or None without geometry."""
    if element.Representation is None:
        return None
    try:
        shape = ifc.geom.create_shape(settings, element)
    except RuntimeError:
        return None
    v = shape.geometry.verts
    if not v:
        return None
    local = [(v[i], v[i + 1]) for i in range(0, len(v), 3)]
    return local, ifc.util.shape.get_shape_matrix(shape)


def _world(m: Any, x: float, y: float) -> tuple[float, float]:
    return (
        float(m[0][0] * x + m[0][1] * y + m[0][3]),
        float(m[1][0] * x + m[1][1] * y + m[1][3]),
    )


def _extent(points: Sequence[tuple[float, float]]) -> Box:
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    return (min(xs), min(ys), max(xs), max(ys))


def _axis(element: Any) -> list[tuple[float, float]] | None:
    """The points of the element's ``Axis`` curve in its own x, y (model
    units), or None."""
    if element.Representation is None:
        return None
    for rep in element.Representation.Representations:
        if (rep.RepresentationIdentifier or "").upper() != "AXIS":
            continue
        for item in rep.Items:
            if item.is_a("IfcPolyline"):
                return [(p.Coordinates[0], p.Coordinates[1]) for p in item.Points]
            if item.is_a("IfcIndexedPolyCurve"):
                return [(c[0], c[1]) for c in item.Points.CoordList]
    return None


def _label(element: Any) -> str:
    return " ".join(str(getattr(element, a, None) or "") for a in ("Name", "LongName", "ObjectType")).strip()


def read_ifc(
    path: str | Path,
    *,
    equipment: dict[str, EquipmentType] | None = None,
    types: dict[str, str] | None = None,
    bay_prefix: str = "BAY",
    cleanroom: str = "CLEANROOM",
    site_id: str = "model",
    snap_m: float = 0.001,
    amhs: IfcAmhs | None = None,
    speed_m_s: float = 3.0,
    vehicles: int = 10,
) -> FloorPlan:
    """Reads an IFC model drawn to the module's convention. ``types`` maps
    the model's type names to equipment types (default: a name of a type in
    ``equipment``, or any name without ``equipment``). Lengths are rounded to
    ``snap_m``. Drawn rails become ``FloorPlan.amhs`` (vehicles at
    ``speed_m_s``, ``vehicles`` of them)."""
    ifc = _ifc()
    try:
        model = ifc.open(str(path))
    except (OSError, RuntimeError) as e:
        raise ValueError(f"cannot read IFC {path}: {e}") from e
    issues: list[str] = []
    settings = ifc.geom.settings()

    def is_named(element: Any, name: str) -> bool:
        return any(
            str(getattr(element, a, None) or "").upper().startswith(name.upper())
            for a in ("Name", "LongName", "ObjectType")
        )

    # Spaces: bays and the cleanroom, as world boxes.
    bays: list[Box] = []
    rooms: list[tuple[bool, Box]] = []
    for space in model.by_type("IfcSpace"):
        got = _shape(ifc, settings, space)
        if got is None:
            issues.append(f"space {_label(space) or space.GlobalId} has no geometry")
            continue
        local, m = got
        box = _extent([_world(m, x, y) for x, y in local])
        if is_named(space, bay_prefix):
            bays.append(box)
        else:
            rooms.append((is_named(space, cleanroom), box))

    def etype_of(name: str) -> str | None:
        if types is not None:
            return types.get(name)
        return name if equipment is None or name in equipment else None

    def kind_of(element: Any) -> str:
        type_obj = ifc.util.element.get_type(element)
        return str(element.ObjectType or (type_obj.Name if type_obj is not None else None) or "").upper()

    # The AMHS elements (world metres), kept out of the tools.
    names = amhs or IfcAmhs()
    scale = ifc.util.unit.calculate_unit_scale(model)
    rails: list[tuple[list[tuple[float, float]], bool]] = []
    points: list[tuple[float, float, bool]] = []
    seen: set[int] = set()
    for el in model.by_type("IfcElement"):
        kind = kind_of(el)
        if kind not in {n.upper() for n in (names.rail, names.rail_two_way, names.port, names.stocker)}:
            continue
        seen.add(el.id())
        m = ifc.util.placement.get_local_placement(el.ObjectPlacement) if el.ObjectPlacement else None
        if m is None:
            issues.append(f"{kind} {el.Name or el.GlobalId} has no placement; skipped")
            continue
        if kind in (names.port.upper(), names.stocker.upper()):
            points.append((float(m[0][3]) * scale, float(m[1][3]) * scale, kind == names.stocker.upper()))
            continue
        axis = _axis(el)
        if not axis or len(axis) < 2:
            issues.append(f"{kind} {el.Name or el.GlobalId} has no Axis polyline; skipped")
            continue
        world = [(_world(m, x, y)[0] * scale, _world(m, x, y)[1] * scale) for x, y in axis]
        rails.append((world, kind == names.rail_two_way.upper()))

    tools: list[_Tool] = []
    skipped: Counter[str] = Counter()
    extent: list[tuple[float, float]] = []
    for cls in TOOL_CLASSES:
        for el in model.by_type(cls):
            if el.id() in seen:
                continue
            seen.add(el.id())
            type_obj = ifc.util.element.get_type(el)
            name = el.ObjectType or (type_obj.Name if type_obj is not None else None) or el.is_a()
            etype = etype_of(name)
            if etype is None:
                skipped[name] += 1
                continue
            got = _shape(ifc, settings, el)
            tid = (getattr(el, "Tag", None) or el.Name or "").strip() or None
            if got is None:
                issues.append(f"{tid or name} has no geometry; skipped")
                continue
            local, m = got
            x0, y0, x1, y1 = _extent(local)
            corners = [_world(m, x, y) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
            extent.extend(corners)
            wx0, wy0, wx1, wy1 = _extent(corners)
            cx, cy = _world(m, (x0 + x1) / 2, (y0 + y1) / 2)
            rot = math.degrees(math.atan2(float(m[1][0]), float(m[0][0])))
            tools.append(
                _Tool(etype, cx, cy, wx1 - wx0, wy1 - wy0, rot=round(rot, 6), size=(x1 - x0, y1 - y0), tool_id=tid)
            )
    for name, n in sorted(skipped.items()):
        issues.append(f"type {name} ({n} elements) is no equipment type; skipped")
    if equipment is not None:
        for t in sorted({t.etype for t in tools} - set(equipment)):
            issues.append(f"type {t} is not in the equipment catalogue")

    named = [b for is_room, b in rooms if is_room]
    others = [b for _, b in rooms]
    area = lambda b: (b[2] - b[0]) * (b[3] - b[1])  # noqa: E731
    if named or others:
        room = max(named or others, key=area)
    else:
        issues.append("no cleanroom space; the model's extent stands for it")
        pts = extent + [(b[0], b[1]) for b in bays] + [(b[2], b[3]) for b in bays]
        room = _extent(pts) if pts else (0.0, 0.0, 1.0, 1.0)
    plan = assemble(tools, bays, room, equipment=equipment, site_id=site_id, snap_m=snap_m, scale=scale, issues=issues)
    attach_amhs(
        plan, tools, bays, rails, points, [],
        snap_m=snap_m, speed_m_s=speed_m_s, vehicles=vehicles, issues=issues, what=f"{names.rail} elements",
    )  # fmt: skip
    return plan


def write_ifc(
    layout: Layout,
    equipment: dict[str, EquipmentType],
    path: str | Path,
    *,
    site: SiteSpec | None = None,
    tool_groups: Sequence[ToolGroup] = (),
    margin_m: float = 5.0,
    amhs: AmhsGraph | None = None,
) -> None:
    """Writes a layout as an IFC4 model in millimetres to the convention
    :func:`read_ifc` reads: a storey with the cleanroom (``site``'s size,
    else the bays plus ``margin_m``) and the bays as ``IfcSpace``, each tool
    an ``IfcBuildingElementProxy`` (``ObjectType`` and a type object named
    after its equipment type, ``Tag`` and ``Name`` its id) extruded from its
    footprint to its height. With ``amhs``, each rail edge an
    ``IfcTransportElement`` ``RAIL`` (``RAIL2`` where it runs both ways) with
    an ``Axis`` polyline, and each port or stocker one at its point (``Name``
    the node id)."""
    ifc = _ifc()
    import ifcopenshell.guid

    mm = 1000.0
    f = ifc.file(schema="IFC4")
    new_id = ifcopenshell.guid.new

    def point(x: float, y: float, z: float = 0.0) -> Any:
        return f.createIfcCartesianPoint((x, y, z))

    def axis(x: float = 0.0, y: float = 0.0, deg: float = 0.0) -> Any:
        r = math.radians(deg)
        return f.createIfcAxis2Placement3D(
            point(x, y),
            f.createIfcDirection((0.0, 0.0, 1.0)),
            f.createIfcDirection((math.cos(r), math.sin(r), 0.0)),
        )

    def placed(parent: Any, x: float = 0.0, y: float = 0.0, deg: float = 0.0) -> Any:
        return f.createIfcLocalPlacement(parent, axis(x, y, deg))

    units = f.createIfcUnitAssignment(
        [
            f.createIfcSIUnit(None, "LENGTHUNIT", "MILLI", "METRE"),
            f.createIfcSIUnit(None, "AREAUNIT", None, "SQUARE_METRE"),
            f.createIfcSIUnit(None, "PLANEANGLEUNIT", None, "RADIAN"),
        ]
    )
    context = f.createIfcGeometricRepresentationContext(None, "Model", 3, 1e-5, axis(), None)
    body = f.create_entity(
        "IfcGeometricRepresentationSubContext",
        ContextIdentifier="Body",
        ContextType="Model",
        ParentContext=context,
        TargetView="MODEL_VIEW",
    )
    project = f.create_entity(
        "IfcProject", GlobalId=new_id(), Name=layout.id, RepresentationContexts=[context], UnitsInContext=units
    )
    site_place = placed(None)
    ifc_site = f.create_entity("IfcSite", GlobalId=new_id(), Name=layout.site_id, ObjectPlacement=site_place)
    building_place = placed(site_place)
    building = f.create_entity("IfcBuilding", GlobalId=new_id(), Name="fab", ObjectPlacement=building_place)
    storey_place = placed(building_place)
    storey = f.create_entity("IfcBuildingStorey", GlobalId=new_id(), Name="cleanroom", ObjectPlacement=storey_place)
    for whole, parts in ((project, [ifc_site]), (ifc_site, [building]), (building, [storey])):
        f.create_entity("IfcRelAggregates", GlobalId=new_id(), RelatingObject=whole, RelatedObjects=parts)

    def box(x0: float, y0: float, w: float, d: float, h: float) -> Any:
        """A w x d x h block, its corner at (x0, y0) of its placement (metres)."""
        corner = f.createIfcAxis2Placement2D(f.createIfcCartesianPoint((x0 * mm, y0 * mm)), None)
        profile = f.createIfcRectangleProfileDef("AREA", None, corner, w * mm, d * mm)
        solid = f.createIfcExtrudedAreaSolid(profile, axis(), f.createIfcDirection((0.0, 0.0, 1.0)), h * mm)
        rep = f.createIfcShapeRepresentation(body, "Body", "SweptSolid", [solid])
        return f.createIfcProductDefinitionShape(None, None, [rep])

    left = min((b.x_m for b in layout.bays), default=0.0) - margin_m
    front = min((b.y_m for b in layout.bays), default=0.0) - margin_m
    if site is not None:
        width, length = site.cleanroom_width_m, site.cleanroom_length_m
    else:
        width = max((b.x_m + b.width_m for b in layout.bays), default=0.0) + margin_m - left
        length = max((b.y_m + b.length_m for b in layout.bays), default=0.0) + margin_m - front
    spaces = [
        f.create_entity(
            "IfcSpace",
            GlobalId=new_id(),
            Name="CLEANROOM",
            ObjectPlacement=placed(storey_place, left * mm, front * mm),
            Representation=box(width / 2, length / 2, width, length, 3.0),
            CompositionType="ELEMENT",
        )
    ]
    for b in layout.bays:
        spaces.append(
            f.create_entity(
                "IfcSpace",
                GlobalId=new_id(),
                Name=f"BAY {b.id}",
                LongName=b.id,
                ObjectPlacement=placed(storey_place, b.x_m * mm, b.y_m * mm),
                Representation=box(b.width_m / 2, b.length_m / 2, b.width_m, b.length_m, 3.0),
                CompositionType="ELEMENT",
            )
        )
    f.create_entity("IfcRelAggregates", GlobalId=new_id(), RelatingObject=storey, RelatedObjects=spaces)

    type_of = {g.id: g.equipment_type for g in tool_groups}
    type_objects: dict[str, Any] = {}
    typed: dict[str, list[Any]] = {}
    tools = []
    for p in layout.placements:
        etype = type_of.get(p.tool_group, p.tool_group)
        e = equipment[etype]
        w, d = e.footprint_m
        if etype not in type_objects:
            type_objects[etype] = f.create_entity(
                "IfcBuildingElementProxyType",
                GlobalId=new_id(),
                Name=etype,
                PredefinedType="USERDEFINED",
                ElementType=etype,
            )
        tool = f.create_entity(
            "IfcBuildingElementProxy",
            GlobalId=new_id(),
            Name=p.tool_id,
            ObjectType=etype,
            Tag=p.tool_id,
            ObjectPlacement=placed(storey_place, p.x_m * mm, p.y_m * mm, p.rotation_deg),
            Representation=box(0.0, 0.0, w, d, e.height_m),
        )
        typed.setdefault(etype, []).append(tool)
        tools.append(tool)
    for etype, members in typed.items():
        f.create_entity(
            "IfcRelDefinesByType", GlobalId=new_id(), RelatedObjects=members, RelatingType=type_objects[etype]
        )
    if amhs is not None:
        axis_context = f.create_entity(
            "IfcGeometricRepresentationSubContext",
            ContextIdentifier="Axis",
            ContextType="Model",
            ParentContext=context,
            TargetView="GRAPH_VIEW",
        )
        at = {n.id: n for n in amhs.nodes}
        pairs = {(e.src, e.dst) for e in amhs.edges}

        def transport(kind: str, name: str, x: float, y: float, shape: Any = None) -> None:
            tools.append(
                f.create_entity(
                    "IfcTransportElement",
                    GlobalId=new_id(),
                    Name=name,
                    ObjectType=kind,
                    ObjectPlacement=placed(storey_place, x * mm, y * mm),
                    Representation=shape,
                    PredefinedType="USERDEFINED",
                )
            )

        for e in amhs.edges:
            back = (e.dst, e.src) in pairs
            if (back and e.dst < e.src) or e.length_m < 0.001:
                continue  # drawn once, as RAIL2; a port on the rail needs no spur
            a, b = at[e.src], at[e.dst]
            line = f.createIfcPolyline(
                [
                    f.createIfcCartesianPoint((0.0, 0.0)),
                    f.createIfcCartesianPoint(((b.x_m - a.x_m) * mm, (b.y_m - a.y_m) * mm)),
                ]
            )
            rep = f.createIfcShapeRepresentation(axis_context, "Axis", "Curve2D", [line])
            shape = f.createIfcProductDefinitionShape(None, None, [rep])
            transport("RAIL2" if back else "RAIL", f"{e.src} {e.dst}", a.x_m, a.y_m, shape)
        for n in amhs.nodes:
            if n.kind != "junction":
                transport("STOCKER" if n.kind == "stocker" else "PORT", n.id, n.x_m, n.y_m)
    if tools:
        f.create_entity(
            "IfcRelContainedInSpatialStructure", GlobalId=new_id(), RelatedElements=tools, RelatingStructure=storey
        )
    f.write(str(path))


__all__ = ["TOOL_CLASSES", "IfcAmhs", "read_ifc", "write_ifc"]
