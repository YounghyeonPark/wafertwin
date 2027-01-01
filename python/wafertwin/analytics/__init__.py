"""wafertwin-analytics (M9): KPIs from a SimEvent stream (sim or live).

Runs on the engine (crate ``wafertwin-analytics``).
"""

from __future__ import annotations

import json
import math
from collections.abc import Iterable, Mapping, Sequence
from typing import Literal

from pydantic import BaseModel

from wafertwin.core import EquipmentType, SimEvent, engine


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
    lots_scrapped: int | None = None
    """Lots scrapped by failures here; only when there were any."""
    major_failures: int | None = None
    """Failures that damaged the tool (``major_failure``); only when there were any."""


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
    lots_scrapped: int | None = None
    """Lots scrapped by failures (``scrap_on_failure``); only when there were any."""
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
            "lots_scrapped",
            "major_failures",
        )
        totals = ("reworks", "lots_scrapped", "queue_time_violations")
        exclude: dict = {k: True for k in totals if getattr(self, k) is None}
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


class RepairAge(BaseModel):
    """The repairs of one key against the tool's (virtual) age at the failure.
    Long repairs that come with age are damage by wear, which PMs prevent."""

    repairs: int
    """Repairs seen to their end."""
    younger_h: float
    """Mean repair hours of the younger half of the failures."""
    older_h: float
    """Mean repair hours of the older half."""
    split_h: float
    """Age from which the older half starts, hours."""
    oldest_h: float
    """Highest age at a failure: the data say nothing about older tools."""
    p: float
    """One-sided p-value of "older failures take longer to repair" against no
    relation (random orders of the repair times)."""


class MajorFit(BaseModel):
    """Failures that damage the tool, as ``EquipmentType.major_failure`` has them."""

    failures: float
    """Major failures seen (their expected number; can be 0 with ``major_mttr_h``)."""
    probability: float
    """Probability that a failure at or past ``from_age_h`` is a major one."""
    probability_ci95: tuple[float, float]
    mttr_h: float
    """Mean hours of a major repair."""
    mttr_ci95: tuple[float, float]
    """Both ends ``mttr_h`` when that was given."""
    from_age_h: float
    """Age from which failures are major ones; 0 when the failures do not show one."""
    from_age_ci95: tuple[float, float] | None
    from_age_p: float
    """Likelihood of damage at any age relative to the best start age's
    (about a p-value of the start age)."""


class RepairFit(BaseModel):
    """The repair times of one key: one usual kind, or a second, much longer
    one after failures that damage the tool (chosen by BIC)."""

    dist: str
    """``lognormal``, ``exponential`` or ``fixed``; the major repairs' too."""
    mttr_h: float
    """Mean hours of a repair, without the major ones."""
    cv: float
    """Coefficient of variation, the major repairs' too."""
    major: MajorFit | None
    """``None`` when one kind of repair explains the hours."""


class LogShare(BaseModel):
    """One log's part in a key's fit."""

    log: int
    """Which log: 0 is ``events``, then those of ``more_logs`` in order."""
    tools: int
    failures: int
    expected_failures: float
    """Failures the model fitted to all logs expects in it."""
    repairs: int
    mttr_h: float | None
    """Mean repair hours in it."""
    majors: int | None = None
    """Repairs long enough to be of a major failure; when the fit has them."""
    youngest_major_h: float | None = None
    """Least age of a tool at one of these."""


class LogAgreement(BaseModel):
    """Whether the logs fitted together tell the same story."""

    logs: list[LogShare]
    failures_p: float | None
    """p-value of "the tools fail alike in all logs" (chi-square of failures
    against expected ones; ``None`` unless two logs expect at least one)."""
    repairs_p: float | None
    """p-value of "repairs take as long in all logs"; with 8 or more repairs."""
    majors_p: float | None = None
    """p-value of "failures damage the tool as often, from the same age, in all
    logs"; when the fit has major failures and two or more were seen."""


class ToolShare(BaseModel):
    """One tool's part in a key's fit."""

    tool: str
    log: int
    """Which log it is in: 0 is ``events``, then those of ``more_logs`` in order."""
    failures: int
    expected_failures: float
    """Failures expected at its ages if it failed like the key's tools together."""
    times: float | None
    """Its failure rate over that of the key's other tools; ``None`` when those did not fail."""
    p: float
    """One-sided p-value of "it fails no more often than the others"."""


class ToolSpread(BaseModel):
    """Whether the tools of a key fail alike (their rates vary by a gamma factor per tool)."""

    p: float
    """p-value of "all tools fail alike", a likelihood ratio."""
    spread: float
    """Standard deviation of the tools' failure rates as a share of their mean."""
    shape: float
    """Weibull shape of a single tool; the fit's own ``shape`` is lower when the tools differ."""
    shape_ci95: tuple[float, float]
    restoration: float
    """Share of the age a PM takes away, fitted along unless it is known; 0 without PMs."""
    tools: list[ToolShare]


class FrequentFailer(ToolShare):
    """A tool that fails more often than the others of its key (see ``frequent_failers``)."""

    key: str


class FailureFit(BaseModel):
    """A failure model fitted to the tools of one key: Weibull time to failure
    with imperfect PM by virtual age (Kijima type I), by maximum likelihood.

    A repair and a maintenance after a condition alarm leave the tool as good
    as new; any other PM leaves ``1 - restoration`` of the age it found; the
    clock stands still during a PM. Intervals are profile-likelihood 95 % ones."""

    key: str
    tools: int
    failures: int
    failures_left_out: int = 0
    """Failures left out of the fit: the tool's age was not known (its first event, or ``in_use``),
    or it had not run since a repair."""
    failures_in_pm: int = 0
    """Failures shown at the end of a PM (due somewhere in it)."""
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
    start_p: float | None = None
    """p-value of "the tools were new where the log begins", for tools taken as new for want of an
    age: below, their first failures do not fit new tools (see ``combined_start_p``). With 8
    failures or more."""
    repair_age: RepairAge | None = None
    """Whether repairs take longer the older the tool failed; with 8 or more repairs."""
    repairs: RepairFit | None = None
    """The repair times and the failures that damage the tool; with 8 or more repairs."""
    agreement: LogAgreement | None = None
    """Whether the logs agree; with two logs or more that have tools of the key."""
    tool_spread: ToolSpread | None = None
    """Whether the tools fail alike; with 8 failures or more and two tools or more."""
    apart: FrequentFailer | None = None
    """The one tool of the key, set apart from those of the key it names (``set_apart``)."""


_ServiceTimes = (
    Mapping[str, tuple[float | None, float | None]] | Sequence[Mapping[str, tuple[float | None, float | None]]]
)


def _service(times: _ServiceTimes) -> str | None:
    """Service times as a JSON array of dicts, each start checked to lie below its end."""
    maps = [times] if isinstance(times, Mapping) else list(times)
    for tool, (a, b) in (x for m in maps for x in m.items()):
        if any(h is not None and not math.isfinite(h) for h in (a, b)) or (a is not None and b is not None and a >= b):
            raise ValueError(f"service of {tool}: the start must be below the end")
    out = [{t: {"from_h": a, "to_h": b} for t, (a, b) in m.items()} for m in maps]
    return json.dumps(out) if out else None


def fit_failures(
    events: Iterable[SimEvent],
    key_of: dict[str, str] | None = None,
    *,
    pm_clock: str = "stops",
    restoration: float | None = None,
    restorations: dict[str, float] | None = None,
    major_mttr_h: dict[str, float] | None = None,
    more_logs: Sequence[Iterable[SimEvent]] = (),
    carry_on: Sequence[int] = (),
    start_ages: dict[str, float] | Sequence[dict[str, float]] = (),
    in_use: bool = False,
    service: _ServiceTimes = (),
    set_apart: float | None = None,
) -> list[FailureFit]:
    """Failure models per key, sorted by key: ``key_of`` maps tool id -> key
    (tool group or equipment type); by default the id up to its last ``-``.
    ``pm_clock``: the failure clock during PMs, ``"stops"`` (PMs that
    restore) or ``"runs"`` (PMs without restoration age the tool).
    ``restoration``: a known restoration in [0, 1] (``None``: fitted); at
    shape 1 a fitted one is not identified, which makes the shape interval
    too narrow around 1, so fix it to test for ageing. ``restorations``:
    known restorations per key, over ``restoration``. ``major_mttr_h``: known
    mean hours of a repair after a failure that damages the tool, per key:
    ``repairs.major`` then has only its probability (0 and an upper bound
    when the log shows none) and start age fitted. ``more_logs``: further
    logs (other years, other fabs with the same types) fitted together with
    ``events``, one model per key; a tool belongs to its log and counts as new
    at its first event there, and ``agreement`` says whether the logs fit one
    model. ``carry_on``: the numbers of the logs (1: the first of
    ``more_logs``) that each carry on the one before, as the next year of the
    same fab: their tools keep their age, and a repair or PM under way goes on.
    Such a log's minutes go on or count from 0 again; it must not overlap the
    other or start long after its end. ``start_ages``: hours each tool had run
    since its last repair where its log begins (tool id -> hours, one dict for
    all logs or one per log); a tool without one is new at its first event, or
    of unknown age with ``in_use``: what it did up to its first repair, or PM
    given a restoration of 1, is then left out. ``service``: when tools were in
    service, tool id -> (hour installed as new, hour taken out) on the log's
    clock, either ``None`` (one dict for all logs or one per log); without it a
    tool counts as running from its first event to the end of its log (see
    ``silent_tools``). ``set_apart``: gives each tool that ``frequent_failers`` names at this
    level (0.05, say) a key of its own, ``KEY/TOOL`` (``KEY/TOOL#LOG`` with several logs; see
    ``FailureFit.apart``), and fits the others without it; what its PMs restore is taken from
    the others.

    Raises ``KeyError`` for a tool that ``key_of`` does not map or a key of
    ``restorations`` or ``major_mttr_h`` or a tool of ``start_ages`` or ``service`` that is not
    there, ``ValueError`` for a negative age, a service that ends before it starts, another ``pm_clock``,
    a restoration outside [0, 1], hours not above 0 or
    a log in ``carry_on`` that does not start where the one before ends."""
    if pm_clock not in ("stops", "runs"):
        raise ValueError(f"pm_clock: {pm_clock!r} is not stops or runs")
    if restoration is not None and not 0.0 <= restoration <= 1.0:
        raise ValueError(f"restoration {restoration} not in [0, 1]")
    mapping = json.dumps(key_of) if key_of else None
    known = _restorations(restorations)
    major = _major_mttr(major_mttr_h)
    e = engine.get()
    out = engine.call(
        e.fit_failures,
        engine.events_js(events),
        mapping,
        pm_clock,
        restoration,
        known,
        major,
        [engine.events_js(m) for m in more_logs],
        list(carry_on),
        _start_ages(start_ages),
        in_use,
        _service(service),
        set_apart,
    )
    return [FailureFit.model_validate(f) for f in json.loads(out)]


def frequent_failers(fits: Iterable[FailureFit], alpha: float = 0.05) -> list[FrequentFailer]:
    """The tools of ``fits`` that fail more often than the others of their key, the surest first.
    ``alpha`` is the chance to name any tool when all fail alike (Holm's method over all tools)."""
    found = engine.call(engine.get().frequent_failers, engine.js(fits), alpha)
    return [FrequentFailer.model_validate(f) for f in json.loads(found)]


def combined_start_p(fits: Iterable[FailureFit]) -> float | None:
    """p-value of "the tools were new where the logs begin" over all ``fits`` (their ``start_p``
    combined by Fisher's method); ``None`` without any. Below 0.05, say, give ``fit_failures`` their
    ``start_ages`` or pass ``in_use=True``: taken as new, tools that wear out get too small a shape."""
    return engine.call(engine.get().combined_start_p, engine.js(fits))


class ModelChoice(BaseModel):
    """One reading of a key's PMs and how well it fits (see ``select_failure_models``)."""

    pm_clock: str
    """``"stops"`` or ``"runs"``: the failure clock during PMs."""
    fixed_restoration: float | None
    """The restoration it was fixed at (``None``: fitted)."""
    log_likelihood: float | None
    aic: float | None
    """Akaike's criterion (lower is better); ``None`` without a fit, or for a
    stopped clock when failures were due during PMs."""
    bic: float | None = None
    """Schwarz's criterion, parameters x ln(failures) - 2 log-likelihood, on
    the same terms."""


class SelectedFit(BaseModel):
    """The fit of the reading chosen for one key, and all readings compared."""

    fit: FailureFit
    chosen: ModelChoice
    candidates: list[ModelChoice]
    criterion: str = "aic"
    """``"aic"`` or ``"bic"``: what it was chosen by."""


def _restorations(restorations: dict[str, float] | None) -> str | None:
    """``restorations`` as JSON, each checked to lie in [0, 1]."""
    if not restorations:
        return None
    for k, r in restorations.items():
        if not 0.0 <= r <= 1.0:
            raise ValueError(f"restoration of {k}: {r} not in [0, 1]")
    return json.dumps(restorations)


def _start_ages(ages: dict[str, float] | Sequence[dict[str, float]]) -> str | None:
    """Ages as a JSON array of dicts, each age checked to be 0 or more."""
    maps = [ages] if isinstance(ages, dict) else list(ages)
    for tool, a in (x for m in maps for x in m.items()):
        if not 0.0 <= a < float("inf"):
            raise ValueError(f"start age of {tool}: {a} h")
    return json.dumps(maps) if maps else None


def _major_mttr(hours: dict[str, float] | None) -> str | None:
    """Known hours of a major repair as JSON, each checked to be above 0."""
    if not hours:
        return None
    for k, h in hours.items():
        if not 0.0 < h < float("inf"):
            raise ValueError(f"major_mttr_h of {k}: {h} hours")
    return json.dumps(hours)


def select_failure_models(
    events: Iterable[SimEvent],
    key_of: dict[str, str] | None = None,
    criterion: str = "aic",
    restorations: dict[str, float] | None = None,
    major_mttr_h: dict[str, float] | None = None,
    more_logs: Sequence[Iterable[SimEvent]] = (),
    carry_on: Sequence[int] = (),
    start_ages: dict[str, float] | Sequence[dict[str, float]] = (),
    in_use: bool = False,
    service: _ServiceTimes = (),
    set_apart: float | None = None,
) -> list[SelectedFit]:
    """Failure models per key (``key_of`` as for ``fit_failures``) with the
    PM reading chosen by ``criterion`` (``"aic"`` or ``"bic"``) among: the clock stopping in PMs with a fitted
    restoration or restoration 0, and running through them with a fitted
    restoration or restoration 0. A key with failures due during PMs gets no
    stopped reading (it cannot produce them); a key without a fit keeps the
    first. A key in ``restorations`` compares only the two clocks at its
    known restoration. ``major_mttr_h``, ``more_logs``, ``carry_on``, ``start_ages``,
    ``in_use``, ``service`` and ``set_apart`` as for ``fit_failures``.

    Raises ``KeyError`` for a tool that ``key_of`` does not map or a key of
    ``restorations`` or ``major_mttr_h`` without tools, ``ValueError`` for
    another criterion, a restoration outside [0, 1], hours not above 0 or a log in
    ``carry_on`` that does not start where the one before ends."""
    if criterion not in ("aic", "bic"):
        raise ValueError(f"criterion: aic or bic, not {criterion}")
    mapping = json.dumps(key_of) if key_of else None
    known = _restorations(restorations)
    major = _major_mttr(major_mttr_h)
    e = engine.get()
    out = engine.call(
        e.select_failure_models,
        engine.events_js(events),
        mapping,
        criterion,
        known,
        major,
        [engine.events_js(m) for m in more_logs],
        list(carry_on),
        _start_ages(start_ages),
        in_use,
        _service(service),
        set_apart,
    )
    return [SelectedFit.model_validate(s) for s in json.loads(out)]


class DownTimes(BaseModel):
    """How long failures and PMs kept the tools of one key down (see ``down_times``)."""

    key: str
    tools: int
    repairs: int
    """Repairs seen (failure to repair)."""
    mttr_h: float | None
    """Mean hours from a failure to its repair."""
    pms: int
    """PMs ended (maintenances after condition alarms left out)."""
    pm_h: float | None
    """Mean hours of a PM."""
    logs: int = 0
    """Logs with such tools (joined ones count one)."""
    load: float | None = None
    """Share of the time they were seen that the tools were at work (states PROD, SETUP, LOAD)."""
    job_h: float | None = None
    """Mean hours at work per job (a batch is one job)."""
    variation: float | None = None
    """How unevenly their jobs come: variance over mean of their number in 8 hours, from one 8 hours
    to the next; 1 at random, 0 in step. ``None`` without 10 shifts of the lots' ``queue`` events."""


def down_times(
    events: Iterable[SimEvent],
    key_of: dict[str, str] | None = None,
    more_logs: Sequence[Iterable[SimEvent]] = (),
    carry_on: Sequence[int] = (),
    service: _ServiceTimes = (),
    fits: Iterable[FailureFit] = (),
) -> list[DownTimes]:
    """Mean repair and PM hours per key, sorted by key (``key_of``,
    ``more_logs``, ``carry_on`` and ``service`` as for ``fit_failures``):
    what ``plan_pm`` wants as ``mttr_h`` and ``pm_h``. A PM lasts from
    the tool entering state PM to its next state; back-to-back
    PMs count one each, a maintenance after a condition alarm none. ``fits``: the tools that
    ``fit_failures`` or ``select_failure_models`` set apart in them get their own keys here, too.

    Raises ``KeyError`` for a tool that ``key_of`` does not map."""
    mapping = json.dumps(key_of) if key_of else None
    e = engine.get()
    out = engine.call(
        e.down_times,
        engine.events_js(events),
        mapping,
        [engine.events_js(m) for m in more_logs],
        list(carry_on),
        _service(service),
        engine.js(fits),
    )
    return [DownTimes.model_validate(d) for d in json.loads(out)]


class PmGroup(BaseModel):
    """The tool group a PM is planned for (``plan_pm(group=..)``): ``tools``, ``load`` and ``job_h``
    and ``variation`` as
    ``down_times`` finds them (its ``tools`` over its ``logs``)."""

    tools: int
    """Tools that share the work."""
    load: float
    """Share of the tools' calendar time their work takes, the same with any PM."""
    job_h: float
    """Mean hours of a job."""
    together: bool = False
    """The tools do their PMs at the same time; else spread over the interval."""
    variation: float = 1.0
    """How unevenly the jobs come (``DownTimes.variation``): 1 at random."""


class PmPlan(BaseModel):
    """A PM interval planned from a failure fit (see ``plan_pm``)."""

    key: str
    advice: Literal["pm", "no_gain", "no_ageing", "no_fit"]
    """``pm``: PM every ``every_h``; ``no_gain``: the tools age but no
    interval beats running to failure; ``no_ageing``: ``ageing_p`` at or
    above alpha; ``no_fit``: fewer than 2 failures."""
    every_h: float | None
    restoration: float
    """The restoration planned with."""
    availability: float | None
    """Availability with the PM (without PM when there is none)."""
    availability_without: float | None
    failures_per_kh: float | None
    """Failures per 1,000 up hours with the PM."""
    failures_per_kh_without: float | None
    curve: list[tuple[float, float]]
    """The searched intervals: (hours, availability)."""
    group: PmGroup | None = None
    """The group planned for."""
    wait_h: float | None = None
    """Estimated mean hours the group's work waits with the PM (without PM when there is none);
    ``None``: the tools cannot keep up with it."""
    wait_h_without: float | None = None
    wait_curve: list[tuple[float, float | None]] = []
    """The searched intervals with a group: (hours, wait)."""


def plan_pm(
    fit: FailureFit,
    mttr_h: float,
    pm_h: float,
    *,
    restoration: float | None = None,
    pm_clock: str = "stops",
    alpha: float = 0.05,
    cycles: int = 20_000,
    seed: int = 0,
    group: PmGroup | None = None,
) -> PmPlan:
    """The PM interval with the highest availability for a fitted key: one
    tool's failure clock run on as the simulator runs it (PMs every T
    calendar hours, ``pm_h`` down, taking ``restoration`` of the virtual age;
    failures from the fitted Weibull, ``mttr_h`` down and as good as new
    after). ``restoration``: the planned PM's (``None``: the fit's, else 1).
    Plans a PM only when ``fit.ageing_p`` < ``alpha``; ``cycles`` failure
    scales are run per interval, every interval on the same random numbers.
    ``group``: plan for the shortest wait of its work instead, as tools down at
    the same time cost more than one after another and a long repair more than
    short PMs of the same hours.

    Raises ``ValueError`` for another ``pm_clock``, a restoration outside
    [0, 1], negative hours or a group without tools or job hours."""
    e = engine.get()
    out = engine.call(
        e.plan_pm,
        fit.model_dump_json(),
        mttr_h,
        pm_h,
        restoration,
        pm_clock,
        alpha,
        cycles,
        seed,
        group and group.model_dump_json(),
        error=ValueError,
    )
    return PmPlan.model_validate_json(out)


def apply_fit(
    equipment: EquipmentType,
    fit: FailureFit,
    *,
    alpha: float = 0.05,
    bound: str = "fitted",
    apart: Iterable[FailureFit] = (),
) -> EquipmentType:
    """``equipment`` failing and repaired as ``fit`` found it, for the simulator.

    Failures: Weibull with the fitted shape and scale and every PM plan
    restoring the fitted restoration when the tools age (``ageing_p`` below
    ``alpha``); else random ones at the rate seen, the plans as they are.
    Repairs (8 or more seen): distribution, mean, coefficient of variation
    and ``major_failure`` (``None`` when none was found).

    ``bound`` ``"low"`` or ``"high"`` takes the major failures' probability
    and repair hours at that end of the 95 % interval of their product, the
    hours of major repair a failure costs on average.

    ``fit`` speaks for all tools of the type: its ``tools`` go. Those of
    ``apart`` (fits ``set_apart`` from ``fit``'s key) get models of their own
    there; ``ValueError`` for another fit."""
    e = engine.get()
    out = engine.call(
        e.apply_fit,
        equipment.model_dump_json(),
        fit.model_dump_json(),
        alpha,
        bound,
        [f.model_dump_json() for f in apart],
        error=ValueError,
    )
    return EquipmentType.model_validate_json(out)


__all__ = [
    "Delivery",
    "DownTimes",
    "FailureFit",
    "GroupKpi",
    "Kpis",
    "LogAgreement",
    "LogShare",
    "MajorFit",
    "ModelChoice",
    "PmGroup",
    "PmPlan",
    "ProductDelivery",
    "RepairAge",
    "RepairFit",
    "SelectedFit",
    "Transport",
    "apply_fit",
    "compute",
    "down_times",
    "fit_failures",
    "plan_pm",
    "select_failure_models",
]


class SilentTool(BaseModel):
    """A tool without an event for longer before the end of its log than it ever was (see ``silent_tools``)."""

    log: int
    """The log, from 0 in the order given (joined ones count one)."""
    tool: str
    last_h: float
    """Its last event, hours on the log's clock."""
    to_h: float
    """The hour to give ``service`` as its end if it was taken out: its last event, rounded up."""
    silent_h: float
    """Hours from there to the end of the log."""
    longest_h: float
    """Longest time between two of its events before."""
    p: float
    """Probability of such a silence if its events came at random at a constant rate."""


def silent_tools(
    events: Iterable[SimEvent],
    *,
    alpha: float = 0.05,
    more_logs: Sequence[Iterable[SimEvent]] = (),
    carry_on: Sequence[int] = (),
    service: _ServiceTimes = (),
) -> list[SilentTool]:
    """Tools that may have been taken out of service, the longest silent first: up and without an
    event for a day or more before the end of their log, at least twice as long as they ever were,
    and less likely than ``alpha`` over all tools if their events came at random. ``fit_failures``
    takes them as running without a failure to the end; pass the hour they were taken out at as
    ``service``: ``{s.tool: (None, s.to_h) for s in silent}``, without those that only stood idle,
    which the log cannot tell. The logs are given as for ``fit_failures``."""
    more = [engine.events_js(m) for m in more_logs]
    out = engine.call(
        engine.get().silent_tools, engine.events_js(events), alpha, more, list(carry_on), _service(service)
    )
    return [SilentTool.model_validate(s) for s in json.loads(out)]


class PmOverlap(BaseModel):
    """How much the PMs of one key's tools fall together (see ``pm_overlaps``)."""

    key: str
    tools: int
    pms: int
    most: int
    """Most tools of one log in a PM at the same time."""
    together: float
    """Mean share of a tool's fellows in a PM too while it is in one (1: all at the same time)."""
    expected: float
    """That share if each tool did its PMs at times of its own."""
    p: float | None
    """p-value of "each tool's PMs come at times of their own" (None: ``together`` is below a
    quarter or twice ``expected``, not worth a test)."""
    clustered: bool
    """Whether the PMs come together (``p`` below 0.01)."""


def pm_overlaps(
    events: Iterable[SimEvent],
    key_of: dict[str, str] | None = None,
    *,
    more_logs: Sequence[Iterable[SimEvent]] = (),
    carry_on: Sequence[int] = (),
    service: _ServiceTimes = (),
) -> list[PmOverlap]:
    """Whether the tools of a key do their PMs at the same time, per key with two tools or more
    and a PM (the arguments as for ``fit_failures``). A group then loses many tools at once, which
    ``plan_pm``, planning one tool, does not count; ``Scenario.pm_stagger`` spreads the PMs.

    Raises ``KeyError`` for a tool that ``key_of`` does not map."""
    out = engine.call(
        engine.get().pm_overlaps,
        engine.events_js(events),
        json.dumps(key_of) if key_of else None,
        [engine.events_js(m) for m in more_logs],
        list(carry_on),
        _service(service),
    )
    return [PmOverlap.model_validate(o) for o in json.loads(out)]
