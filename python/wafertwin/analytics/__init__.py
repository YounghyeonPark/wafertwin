"""wafertwin-analytics (M9): KPIs from a SimEvent stream (sim or live).

Runs on the engine (crate ``wafertwin-analytics``).
"""

from __future__ import annotations

import json
from collections.abc import Iterable

from pydantic import BaseModel

from wafertwin.core import SimEvent, engine


class GroupKpi(BaseModel):
    tool_group: str
    tools: int
    utilization: float
    availability: float
    failures: int
    mean_repair_h: float | None
    alarms: int
    mean_queue_min: float


class Kpis(BaseModel):
    horizon_min: float
    lots_released: int
    lots_shipped: int
    wip_end: int
    mean_cycle_time_h: float | None
    throughput_lots_per_day: float
    groups: list[GroupKpi]
    bottleneck: str | None


def compute(events: Iterable[SimEvent], tool_group_of: dict[str, str] | None = None) -> Kpis:
    """``tool_group_of`` maps tool id -> group; by default the id up to its last ``-``.

    Raises ``KeyError`` for a tool that ``tool_group_of`` does not map."""
    mapping = json.dumps(tool_group_of) if tool_group_of else None
    e = engine.get()
    return Kpis.model_validate_json(engine.call(e.kpis, engine.events_js(events), mapping, error=KeyError))


__all__ = ["GroupKpi", "Kpis", "compute"]
