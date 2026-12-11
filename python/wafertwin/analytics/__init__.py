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
    setup_share: float | None = None
    """Share of tool time in SETUP; only for groups whose tools were set up."""


class ProductDelivery(BaseModel):
    """Cycle time and due-date performance of one product's lots."""

    product: str
    lots_shipped: int
    mean_cycle_time_h: float | None
    lots_due: int
    lots_on_time: int
    on_time_share: float | None
    mean_tardiness_h: float | None
    max_lateness_h: float | None


class Delivery(BaseModel):
    """Due-date performance of the lots shipped or past their due date at the
    end of the run (unshipped late lots count, their lateness runs to the end)."""

    lots_due: int
    lots_on_time: int
    lots_late: int
    lots_late_unshipped: int
    on_time_share: float | None
    mean_tardiness_h: float | None
    max_lateness_h: float | None
    products: list[ProductDelivery] = []
    """Per product, sorted by id (lots whose id names one, ``{product}-L{n}``)."""


class Kpis(BaseModel):
    horizon_min: float
    lots_released: int
    lots_shipped: int
    wip_end: int
    mean_cycle_time_h: float | None
    throughput_lots_per_day: float
    groups: list[GroupKpi]
    bottleneck: str | None
    delivery: Delivery | None = None

    def model_dump_json(self, **kwargs) -> str:  # type: ignore[override]
        # as the engine writes kpis.json: no "delivery" key without due dates,
        # no "products" key without product ids, no "setup_share" without setups
        exclude: dict = {}
        if self.delivery is None:
            exclude["delivery"] = True
        elif not self.delivery.products:
            exclude["delivery"] = {"products"}
        no_setup = {i: {"setup_share"} for i, g in enumerate(self.groups) if g.setup_share is None}
        if no_setup:
            exclude["groups"] = no_setup
        if exclude:
            kwargs.setdefault("exclude", exclude)
        return super().model_dump_json(**kwargs)


def compute(
    events: Iterable[SimEvent],
    tool_group_of: dict[str, str] | None = None,
    *,
    due_allowance_min: dict[str, float] | None = None,
) -> Kpis:
    """``tool_group_of`` maps tool id -> group; by default the id up to its last ``-``.
    ``due_allowance_min`` (product -> minutes, see ``sim.due_allowances``) adds
    ``Kpis.delivery``; a lot is due at its release plus its product's allowance.

    Raises ``KeyError`` for a tool that ``tool_group_of`` does not map."""
    mapping = json.dumps(tool_group_of) if tool_group_of else None
    due = json.dumps(due_allowance_min) if due_allowance_min is not None else None
    e = engine.get()
    return Kpis.model_validate_json(engine.call(e.kpis, engine.events_js(events), mapping, due, error=KeyError))


__all__ = ["Delivery", "GroupKpi", "Kpis", "ProductDelivery", "compute"]
