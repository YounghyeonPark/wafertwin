"""Write a Layout as a plain-text USD (.usda) stage, no USD library needed.

Each tool is an Xform whose prim name is derived from its tool id, holding a
Cube scaled to the equipment footprint, or a reference to ``usd_asset`` when
the catalog gives one. Each designed-in sensor becomes a child Scope with
its unit and limits as ``fab:`` attributes, so live or simulated readings can
be bound to the right prim. Open the result in usdview, Omniverse or Blender.
Runs on the engine (crate ``wafertwin-layout``).
"""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path

from wafertwin.core import AmhsGraph, EquipmentType, Layout, SensorSpec, engine


def export_usda(
    layout: Layout,
    path: Path,
    equipment: dict[str, EquipmentType] | None = None,
    amhs: AmhsGraph | None = None,
    sensors_of: Callable[[EquipmentType], list[SensorSpec]] | None = None,
) -> Path:
    """``sensors_of`` resolves an equipment type's sensors (e.g. ``wafertwin.sensors.sensors_for``,
    which adds templates); by default only ``EquipmentType.sensors`` is written."""
    equipment = equipment or {}
    if sensors_of is not None:
        # resolve here, so any callable works: the engine then writes each type's own sensors
        equipment = {
            k: eq.model_copy(update={"sensors": list(sensors_of(eq)), "sensor_template": None})
            for k, eq in equipment.items()
        }
    e = engine.get()
    rails = engine.js(amhs) if amhs else None
    text = engine.call(e.usda, engine.js(layout), engine.keyed(equipment), rails, False, error=KeyError)
    path.write_text(text, encoding="utf-8")
    return path
