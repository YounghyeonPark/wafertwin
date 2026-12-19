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
    blocked_share: float | None = None
    """Share of tool time BLOCKED by a full port; only for groups whose tools were blocked."""
    reworks: int | None = None
    """Lots sent back for rework after a step run here; only when there were any."""
    queue_time_violations: int | None = None
    """Track-ins here after a critical queue time ran out; only when there were any."""
    condition_alarms: int | None = None
    """Condition monitoring alarms; only when there were any."""
    predictive_maintenances: int | None = None
    """Maintenances after condition alarms (each averted a failure); only when there were any."""
    false_alarm_maintenances: int | None = None
    """Of those, the ones answering a false alarm (the latest alarm had no value); only when there were any."""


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


class Transport(BaseModel):
    """AMHS vehicles with vehicle contention: how long lots wait for one and
    how busy they are."""

    moves: int
    vehicles: int
    mean_wait_min: float | None
    """From ``move_request`` to loading."""
    max_wait_min: float | None
    mean_empty_min: float | None
    """Driving empty to fetch a lot."""
    mean_move_min: float | None
    """From loading to delivery, handling included."""
    mean_blocked_min: float | None = None
    """With rail blocking: waiting on the rail for the vehicles ahead, fetching and carrying."""
    vehicle_utilization: float


class Storage(BaseModel):
    """Bay buffers: lots put into a stocker because their bay was full."""

    stores: int
    mean_stored_min: float | None
    """From ``store`` to ``retrieve``, of the lots retrieved."""
    max_stored_min: float | None
    max_stored_lots: int
    """Most lots in stockers at once."""
    stored_end: int


class Intrabay(BaseModel):
    """Each bay's own vehicles on its intrabay rail: how long lots wait for one."""

    moves: int
    vehicles: int
    mean_wait_min: float
    max_wait_min: float
    mean_blocked_min: float | None = None
    """With intrabay blocking: mean minutes a ride's vehicle waited on the rail for the vehicles ahead."""


class ReleaseHold(BaseModel):
    """Release control: how long planned releases waited to go in."""

    released: int
    held: int
    """Lots that waited."""
    mean_hold_min: float
    """Over all lots released."""
    max_hold_min: float
    mean_lead_time_h: float | None = None
    """Planned release to ship, lots shipped: cycle time plus the wait before release."""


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
    reworks: int | None = None
    """Rework events; only when there were any."""
    queue_time_violations: int | None = None
    """Critical queue time violations; only when there were any."""
    transport: Transport | None = None
    """AMHS vehicles; only with vehicle contention."""
    delivery: Delivery | None = None
    storage: Storage | None = None
    """Lots stored because their bay was full; only with bay buffers."""
    intrabay: Intrabay | None = None
    """Bays' own intrabay vehicles; only with them."""
    release_hold: ReleaseHold | None = None
    """Orders held back by release control; only with it."""

    def model_dump_json(self, **kwargs) -> str:  # type: ignore[override]
        # as the engine writes kpis.json: no "delivery" key without due dates,
        # no "products" key without product ids, and none of the optional counts
        # and shares (setups, rework, queue times) that did not occur
        optional = (
            "setup_share",
            "blocked_share",
            "reworks",
            "queue_time_violations",
            "condition_alarms",
            "predictive_maintenances",
            "false_alarm_maintenances",
        )
        exclude: dict = {k: True for k in ("reworks", "queue_time_violations") if getattr(self, k) is None}
        if self.transport is None:
            exclude["transport"] = True
        if self.storage is None:
            exclude["storage"] = True
        if self.intrabay is None:
            exclude["intrabay"] = True
        if self.release_hold is None:
            exclude["release_hold"] = True
        if self.delivery is None:
            exclude["delivery"] = True
        elif not self.delivery.products:
            exclude["delivery"] = {"products"}
        absent = {i: {k for k in optional if getattr(g, k) is None} for i, g in enumerate(self.groups)}
        absent = {i: ks for i, ks in absent.items() if ks}
        if absent:
            exclude["groups"] = absent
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


class FailureFit(BaseModel):
    """A failure model fitted to the tools of one key: Weibull time to failure
    with imperfect PM by virtual age (Kijima type I), by maximum likelihood.

    A repair and a maintenance after a condition alarm leave the tool as good
    as new; any other PM leaves ``1 - restoration`` of the age it found; the
    clock stands still during a PM. Intervals are profile-likelihood 95 % ones."""

    key: str
    tools: int
    failures: int
    pms: int
    """PMs ended (each restores ``restoration`` of the age)."""
    maintenances: int
    """Maintenances after condition alarms (each renews the tool)."""
    exposure_h: float
    """Hours on the failure clock, summed over the tools."""
    shape: float | None
    """Weibull shape (1: random failures, > 1: wear-out); with 2 or more failures."""
    scale_h: float | None
    restoration: float | None
    """Share of the age a PM takes away; only when PMs were seen."""
    shape_ci95: tuple[float, float] | None
    restoration_ci95: tuple[float, float] | None
    log_likelihood: float | None
    ageing_p: float | None = None
    """One-sided p-value of wear-out (shape > 1) against random failures,
    from the signed root of the likelihood ratio; with a fitted restoration
    too small at shape 1, so pass a known ``restoration`` to test."""


def fit_failures(
    events: Iterable[SimEvent],
    key_of: dict[str, str] | None = None,
    *,
    pm_clock: str = "stops",
    restoration: float | None = None,
) -> list[FailureFit]:
    """Failure models per key, sorted by key: ``key_of`` maps tool id -> key
    (tool group or equipment type); by default the id up to its last ``-``.
    ``pm_clock``: the failure clock during PMs, ``"stops"`` (PMs that
    restore) or ``"runs"`` (PMs without restoration age the tool).
    ``restoration``: a known restoration in [0, 1] (``None``: fitted); at
    shape 1 a fitted one is not identified, which makes the shape interval
    too narrow around 1, so fix it to test for ageing.

    Raises ``KeyError`` for a tool that ``key_of`` does not map, ``ValueError``
    for another ``pm_clock`` or a restoration outside [0, 1]."""
    if pm_clock not in ("stops", "runs"):
        raise ValueError(f"pm_clock: {pm_clock!r} is not stops or runs")
    if restoration is not None and not 0.0 <= restoration <= 1.0:
        raise ValueError(f"restoration {restoration} not in [0, 1]")
    mapping = json.dumps(key_of) if key_of else None
    e = engine.get()
    out = engine.call(e.fit_failures, engine.events_js(events), mapping, pm_clock, restoration, error=KeyError)
    return [FailureFit.model_validate(f) for f in json.loads(out)]


__all__ = ["Delivery", "FailureFit", "GroupKpi", "Kpis", "ProductDelivery", "Transport", "compute", "fit_failures"]
