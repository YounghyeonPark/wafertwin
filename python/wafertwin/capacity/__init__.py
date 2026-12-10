"""wafertwin-capacity (M4): static capacity model -> tool counts per group.

Runs on the engine (crate ``wafertwin-capacity``).
"""

from __future__ import annotations

import json

from wafertwin.core import EquipmentType, ProductSpec, Route, ToolGroup, engine

MINUTES_PER_MONTH = 30 * 24 * 60


def plan(
    products: list[ProductSpec],
    routes: dict[str, Route],
    equipment: dict[str, EquipmentType],
    target_utilization: float = 0.85,
) -> list[ToolGroup]:
    """Tools needed so planned utilization stays at or under ``target_utilization``.

    Raises ``ValueError`` for a ``target_utilization`` outside (0, 1] and
    ``KeyError`` for a product whose route is missing.
    """
    if not 0 < target_utilization <= 1:
        raise ValueError("target_utilization must be in (0, 1]")
    e = engine.get()
    out = engine.call(
        e.plan, engine.js(products), engine.keyed(routes), engine.keyed(equipment), target_utilization, error=KeyError
    )
    return [ToolGroup.model_validate(g) for g in json.loads(out)]


__all__ = ["MINUTES_PER_MONTH", "plan"]
