"""fabtwin-capacity (M4): static capacity model -> tool counts per group."""

from __future__ import annotations

import json
import math
from collections import defaultdict

from fabtwin.core import EquipmentType, ProductSpec, Route, ToolGroup, engine
from fabtwin.equipment import availability

MINUTES_PER_MONTH = 30 * 24 * 60


def plan(
    products: list[ProductSpec],
    routes: dict[str, Route],
    equipment: dict[str, EquipmentType],
    target_utilization: float = 0.85,
) -> list[ToolGroup]:
    """Tools needed so planned utilization stays at or under ``target_utilization``."""
    e = engine.get()
    if e and (rs := engine.by_id(routes)) is not None and (eq := engine.by_id(equipment)) is not None:
        try:
            out = e.plan(engine.js(products), rs, eq, target_utilization)
        except ValueError as err:
            raise ValueError(str(err).removeprefix("capacity: ")) from None
        return [ToolGroup.model_validate(g) for g in json.loads(out)]
    return _plan(products, routes, equipment, target_utilization)


def _plan(
    products: list[ProductSpec],
    routes: dict[str, Route],
    equipment: dict[str, EquipmentType],
    target_utilization: float,
) -> list[ToolGroup]:
    if not 0 < target_utilization <= 1:
        raise ValueError("target_utilization must be in (0, 1]")
    load_min: dict[str, float] = defaultdict(float)
    for p in products:
        lots_per_month = p.wafer_starts_per_month / p.lot_size
        for s in routes[p.route_id].steps:
            load_min[s.tool_group] += lots_per_month * s.process_time_min / s.batch_size_lots

    groups = []
    for tg, load in load_min.items():
        avail = availability(equipment[tg]) if tg in equipment else 1.0
        capacity_per_tool = MINUTES_PER_MONTH * avail * target_utilization
        count = max(1, math.ceil(load / capacity_per_tool))
        util = load / (count * MINUTES_PER_MONTH * avail)
        groups.append(ToolGroup(id=tg, equipment_type=tg, count=count, utilization_planned=round(util, 3)))
    return groups


__all__ = ["MINUTES_PER_MONTH", "plan"]
