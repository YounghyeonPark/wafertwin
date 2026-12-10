"""Write a Layout as a plain-text USD (.usda) stage, no USD library needed.

Each tool is an Xform whose prim name is derived from its tool id, holding a
Cube scaled to the equipment footprint, or a reference to ``usd_asset`` when
the catalog gives one. Each designed-in sensor becomes a child Scope with
its unit and limits as ``fab:`` attributes, so live or simulated readings can
be bound to the right prim. Open the result in usdview, Omniverse or Blender.
"""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path

from fabtwin.core import AmhsGraph, EquipmentType, Layout, SensorSpec, engine
from fabtwin.core.ids import usd_name


def export_usda(
    layout: Layout,
    path: Path,
    equipment: dict[str, EquipmentType] | None = None,
    amhs: AmhsGraph | None = None,
    sensors_of: Callable[[EquipmentType], list[SensorSpec]] | None = None,
) -> Path:
    """``sensors_of`` resolves an equipment type's sensors (e.g. ``fabtwin.sensors.sensors_for``,
    which adds templates); by default only ``EquipmentType.sensors`` is written."""
    equipment = equipment or {}
    e = engine.get()
    templates = _is_sensors_for(sensors_of)
    if e and (sensors_of is None or templates) and (eq := engine.by_id(equipment)) is not None:
        rails = engine.js(amhs) if amhs else None
        try:
            text = e.usda(engine.js(layout), eq, rails, templates)
        except ValueError as err:
            raise KeyError(str(err).removeprefix("usd: ")) from None
        path.write_text(text, encoding="utf-8")
        return path
    sensors_of = sensors_of or (lambda eq: list(eq.sensors))
    lines = [
        "#usda 1.0",
        "(",
        '    defaultPrim = "Fab"',
        "    metersPerUnit = 1",
        '    upAxis = "Z"',
        ")",
        "",
        'def Xform "Fab"',
        "{",
        '    def Xform "Bays"',
        "    {",
    ]
    for b in layout.bays:
        lines += [
            f'        def Cube "{usd_name(b.id)}"',
            "        {",
            "            double size = 1",
            f"            double3 xformOp:translate = ({b.x_m + b.width_m / 2}, {b.y_m + b.length_m / 2}, 0.005)",
            f"            float3 xformOp:scale = ({b.width_m}, {b.length_m}, 0.01)",
            '            uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]',
            "            color3f[] primvars:displayColor = [(0.85, 0.87, 0.9)]",
            "        }",
        ]
    lines += ["    }", '    def Xform "Tools"', "    {"]
    for p in layout.placements:
        eq = equipment.get(p.tool_group)
        w, d = eq.footprint_m if eq else (2.0, 3.0)
        h = eq.height_m if eq else 2.5
        lines += [
            f'        def Xform "{usd_name(p.tool_id)}" (',
            f'            customData = {{ string fabId = "fab://tool/{p.tool_id}" }}',
            "        )",
            "        {",
            f"            double3 xformOp:translate = ({p.x_m}, {p.y_m}, 0)",
            f"            float xformOp:rotateZ = {p.rotation_deg}",
            '            uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:rotateZ"]',
        ]
        if eq and eq.usd_asset:
            lines += [f'            def "Asset" ( prepend references = @{eq.usd_asset}@ ) {{}}']
        else:
            lines += [
                '            def Cube "Body"',
                "            {",
                "                double size = 1",
                f"                double3 xformOp:translate = (0, 0, {h / 2})",
                f"                float3 xformOp:scale = ({d}, {w}, {h})",
                '                uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:scale"]',
                "                color3f[] primvars:displayColor = [(0.35, 0.55, 0.8)]",
                "            }",
            ]
        specs = sensors_of(eq) if eq else []
        if specs:
            lines += ['            def Scope "Sensors"', "            {"]
            for sp in specs:
                lines += [f'                def Scope "{usd_name(sp.id)}"', "                {"]
                lines += [f'                    custom string fab:name = "{sp.name}"']
                lines += [f'                    custom string fab:unit = "{sp.unit}"']
                lines += [f'                    custom string fab:sensorId = "fab://sensor/{p.tool_id}/{sp.id}"']
                if sp.low_limit is not None:
                    lines += [f"                    custom double fab:lowLimit = {sp.low_limit}"]
                if sp.high_limit is not None:
                    lines += [f"                    custom double fab:highLimit = {sp.high_limit}"]
                lines += ["                }"]
            lines += ["            }"]
        lines += ["        }"]
    lines += ["    }"]
    if amhs:
        pts = {n.id: n for n in amhs.nodes}
        lines += ['    def Xform "AMHS"', "    {"]
        for i, e in enumerate(amhs.edges):
            a, b = pts[e.src], pts[e.dst]
            lines += [
                f'        def BasisCurves "rail_{i}"',
                "        {",
                '            uniform token type = "linear"',
                "            int[] curveVertexCounts = [2]",
                f"            point3f[] points = [({a.x_m}, {a.y_m}, 3.5), ({b.x_m}, {b.y_m}, 3.5)]",
                "            float[] widths = [0.15, 0.15]",
                "            color3f[] primvars:displayColor = [(0.9, 0.5, 0.2)]",
                "        }",
            ]
        lines += ["    }"]
    lines += ["}", ""]
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines), encoding="utf-8")
    return path


def _is_sensors_for(f: object) -> bool:
    """``fabtwin.sensors.sensors_for``, whose templates the engine knows (layout must not import sensors)."""
    return getattr(f, "__module__", None) == "fabtwin.sensors" and getattr(f, "__qualname__", None) == "sensors_for"
