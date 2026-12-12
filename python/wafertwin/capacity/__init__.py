"""wafertwin-capacity (M4): static capacity model -> tool counts per group.

Runs on the engine (crate ``wafertwin-capacity``).
"""

from __future__ import annotations

import json

from wafertwin.core import EquipmentType, ProductSpec, Recipe, Route, ToolGroup, engine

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


def group_flows(products: list[ProductSpec], routes: dict[str, Route]) -> list[tuple[str, str, float]]:
    """Lot moves a month between tool groups, ``(from, to, lots)``: consecutive
    steps of each route on different groups (rework loops by their visits),
    summed over products. The ``bay-rows`` layout solver orders bays by them."""
    out = engine.call(engine.get().group_flows, engine.js(products), engine.keyed(routes), error=KeyError)
    return [(a, b, f) for a, b, f in json.loads(out)]


def recipe_time_issues(products: list[ProductSpec], routes: dict[str, Route], recipes: dict[str, Recipe]) -> list[str]:
    """Steps whose planned ``process_time_min`` differs by more than 10 % from
    the time their timed recipe gives a full batch of the product's lots.

    The simulator runs the recipe's time; the capacity plan, due dates and
    dispatchers use ``process_time_min``.
    """
    out = engine.get().recipe_time_issues(engine.js(products), engine.keyed(routes), engine.js(list(recipes.values())))
    return json.loads(out)


__all__ = ["MINUTES_PER_MONTH", "plan", "recipe_time_issues"]
