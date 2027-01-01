"""Canonical data model shared by every wafertwin module.

Modules talk to each other only through these objects. Keep changes
backwards compatible and bump ``SCHEMA_VERSION`` (semver) when they are not.
"""

from __future__ import annotations

import math
from typing import Any, Literal

from pydantic import BaseModel, ConfigDict, Field, SerializerFunctionWrapHandler, model_serializer, model_validator

SCHEMA_VERSION = "0.60.0"


class _Model(BaseModel):
    model_config = ConfigDict(extra="forbid", frozen=False)


# ---------------------------------------------------------------- inputs (M1)


class ProductSpec(_Model):
    """What the customer wants to build."""

    id: str
    name: str
    route_id: str
    wafer_starts_per_month: float = Field(gt=0, description="Target WSPM")
    lot_size: int = Field(default=25, gt=0, description="Wafers per lot")
    due_flow_factor: float = Field(
        default=3.0,
        gt=0,
        description="Due date of a lot = release + this x the route's raw process time "
        "(EDD and critical-ratio dispatching)",
    )
    priority: int = Field(
        default=0,
        ge=0,
        description="Dispatch priority of its lots: a tool group runs lots of the highest priority first, "
        "by its dispatch rule among them",
    )
    super_hot: bool = Field(
        default=False,
        description="Super hot lots: they go before every other lot, never wait for a batch, "
        "and hold a free tool at their next step while in transit",
    )
    release_dist: Literal["constant", "exponential"] = Field(
        default="constant",
        description="How lots are released: at a steady interval, or with exponential intervals of the same mean",
    )


class SiteSpec(_Model):
    """Building / cleanroom envelope the line must fit into (metres)."""

    id: str
    cleanroom_width_m: float = Field(gt=0)
    cleanroom_length_m: float = Field(gt=0)
    bay_width_m: float = Field(default=6.0, gt=0)
    aisle_width_m: float = Field(default=3.0, gt=0)


# ----------------------------------------------------------- process (M2)


class QueueTimeLimit(_Model):
    """A critical queue time: a lot that tracks out of the step holding it must
    track in at `to_step` within `max_min`, else the simulator records a
    `queue_time_violation`. With `max_lots` the simulator also controls the
    window's start."""

    to_step: str = Field(description="Step that ends the window: a later step of the same route")
    max_min: float = Field(gt=0, description="Longest allowed time in minutes")
    max_lots: int | None = Field(
        default=None,
        ge=1,
        description="Start control: at most this many lots between joining the queue of the step holding"
        " the limit and tracking in at `to_step`; later lots wait in front of that queue, before the window"
        " opens",
    )


class Step(_Model):
    id: str
    name: str
    tool_group: str = Field(description="ToolGroup / EquipmentType id that runs this step")
    process_time_min: float = Field(
        gt=0, description="Minutes per batch (the mean when process_time_offset_min is set)"
    )
    process_time_offset_min: float = Field(
        default=0.0,
        ge=0,
        description="Random process times: each job takes a uniform time within process_time_min +/- this",
    )
    batch_size_lots: int = Field(default=1, gt=0)
    recipe_id: str | None = Field(default=None, description="Recipe the tool runs for this step")
    sampling_probability: float = Field(
        default=1.0,
        gt=0,
        le=1,
        description="Share of lots that run this step (sampling, e.g. metrology); the others skip it",
    )
    setup: str | None = Field(
        default=None,
        description="Setup state a tool needs for this step (e.g. a reticle or an implant species); "
        "a tool in another state is set up first",
    )
    setup_min: float = Field(default=0.0, ge=0, description="Minutes to set a tool up for this step")
    setup_always: bool = Field(
        default=False, description="Set up before every job, even on a tool already in this setup state"
    )
    rework_probability: float = Field(
        default=0.0, ge=0, lt=1, description="Share of lots sent back for rework after this step"
    )
    rework_to: str | None = Field(
        default=None, description="Step a reworked lot goes back to: this step or an earlier one of the route"
    )
    queue_time_limit: QueueTimeLimit | None = Field(
        default=None, description="Critical queue time from this step's track-out to a later step's track-in"
    )
    dedicated_to: str | None = Field(
        default=None,
        description="LTL dedication: run on the tool that ran this earlier step of the route (same tool group);"
        " a lot that skipped it runs on any tool",
    )

    @model_validator(mode="after")
    def _setup_named(self) -> Step:
        if self.setup is None and (self.setup_min > 0 or self.setup_always):
            raise ValueError("setup_min and setup_always need a setup state")
        if self.rework_probability > 0 and self.rework_to is None:
            raise ValueError("rework_probability needs rework_to")
        if 0 < self.process_time_min <= self.process_time_offset_min:
            raise ValueError(
                f"process_time_offset_min must be < {self.process_time_min}, got {self.process_time_offset_min}"
            )
        return self

    def expected_min(self) -> float:
        """Expected minutes per batch: ``process_time_min`` x ``sampling_probability``."""
        return self.process_time_min * self.sampling_probability


class RecipePhase(_Model):
    """One phase of a recipe, e.g. stabilise, main etch, over-etch."""

    name: str
    duration: float = Field(gt=0, description="Relative length; phases are scaled to the step's process time")
    setpoints: dict[str, float] = Field(default_factory=dict, description="Sensor id -> target value during this phase")
    tolerance: dict[str, float] = Field(
        default_factory=dict, description="Sensor id -> allowed +/- deviation from the setpoint (FDC band)"
    )


class Recipe(_Model):
    """Process settings for one equipment type. Sensors not set here keep their ``level['PROD']``."""

    id: str
    equipment_type: str
    phases: list[RecipePhase] = Field(min_length=1)
    time_min: float | None = Field(
        default=None,
        ge=0,
        description="Minutes per job whatever its wafers; with it or wafer_time_min the simulator times the steps"
        " running this recipe",
    )
    wafer_time_min: float | None = Field(
        default=None, ge=0, description="Minutes per wafer of the job (all lots of a batch)"
    )

    @model_validator(mode="after")
    def _timed(self) -> Recipe:
        if (self.time_min is not None or self.wafer_time_min is not None) and not (
            (self.time_min or 0.0) + (self.wafer_time_min or 0.0) > 0
        ):
            raise ValueError("time_min + wafer_time_min must be positive")
        return self

    def job_min(self, wafers: int) -> float | None:
        """Minutes of a job of ``wafers`` wafers; ``None`` when the recipe sets no time."""
        if self.time_min is None and self.wafer_time_min is None:
            return None
        return (self.time_min or 0.0) + (self.wafer_time_min or 0.0) * wafers


class Route(_Model):
    id: str
    steps: list[Step]

    @model_validator(mode="after")
    def _steps_exist(self) -> Route:
        at = {s.id: i for i, s in reversed(list(enumerate(self.steps)))}
        for i, s in enumerate(self.steps):
            if s.rework_to is not None and at.get(s.rework_to, i + 1) > i:
                raise ValueError(f"steps[{i}].rework_to: {s.rework_to!r} is not this step or an earlier one")
            d = s.dedicated_to
            if d is not None and not (at.get(d, i) < i and self.steps[at[d]].tool_group == s.tool_group):
                raise ValueError(
                    f"steps[{i}].dedicated_to: {d!r} is not an earlier step of tool group {s.tool_group!r}"
                )
            q = s.queue_time_limit
            if q is not None and at.get(q.to_step, -1) <= i:
                raise ValueError(f"steps[{i}].queue_time_limit.to_step: {q.to_step!r} is not a later step")
        return self

    def visits(self) -> list[float]:
        """Expected runs of each step per lot (rework loops run their steps more than once)."""
        v = [1.0] * len(self.steps)
        for k, s in enumerate(self.steps):
            if s.rework_to is None or s.rework_probability <= 0:
                continue
            j = next((i for i in range(k + 1) if self.steps[i].id == s.rework_to), None)
            if j is not None:
                for i in range(j, k + 1):
                    v[i] /= 1.0 - s.rework_probability
        return v


# --------------------------------------------------------- equipment (M3)

ToolState = Literal["IDLE", "PROD", "DOWN", "SETUP", "PM"]


class SensorFault(_Model):
    """Random faults of a sensor (not of the tool): they start at exponential
    intervals, ``per_week`` on average per tool, and last ``duration_h``."""

    per_week: float = Field(gt=0, description="Faults per week and tool, on average")
    duration_h: float = Field(gt=0, description="Hours a fault lasts")
    kind: Literal["stuck", "offset", "noise", "dropout"] = "stuck"
    offset: float = Field(default=0.0, description="Error of an `offset` fault (same unit)")
    noise_std: float = Field(default=0.0, ge=0, description="Added noise (standard deviation) of a `noise` fault")
    common: str | None = Field(
        default=None,
        description="Name of a common cause (a shared module, cable or power supply): the sensors of a tool whose "
        "faults name it fail together, each in its own kind; they need the same per_week and duration_h",
    )

    @model_validator(mode="after")
    def _offset_needs_a_value(self) -> SensorFault:
        if self.kind == "offset" and self.offset == 0:
            raise ValueError("an offset fault needs a non-zero offset")
        if self.kind == "noise" and self.noise_std <= 0:
            raise ValueError("a noise fault needs a positive noise_std")
        return self


class Apc(_Model):
    """Run-to-run control (APC) of the process a sensor measures: an EWMA
    controller. After each job (a stretch of ``PROD``) the tool's correction
    moves by ``weight`` x the job's mean deviation of the settled, sound
    readings from their targets; readings in the drift states show the
    corrected process. A PM or a repair resets the correction."""

    weight: float = Field(gt=0, le=1, description="Weight of the last job's deviation (EWMA lambda)")
    max_correction: float | None = Field(
        default=None, gt=0, description="Largest correction either way (same unit); none: unlimited"
    )
    alarm_correction: float | None = Field(
        default=None,
        gt=0,
        description="An alarm when the correction reaches this size either way (sensor id {sensor}:apc, value = the"
        " correction): the controller's effort watched instead of the corrected readings; once until the next PM"
        " or repair",
    )
    baseline_jobs: int | None = Field(
        default=None,
        ge=1,
        description="With alarm_correction: the correction after this many jobs from the start or a PM or repair is the"
        " tool's baseline, and the alarm watches the change from it (value = the change), so a tool's own"
        " offset raises none",
    )

    @model_validator(mode="after")
    def _baseline_needs_alarm(self) -> Apc:
        if self.baseline_jobs is not None and self.alarm_correction is None:
            raise ValueError("baseline_jobs needs alarm_correction")
        return self


class SensorSpec(_Model):
    """One sensor designed into an equipment type.

    target = recipe setpoint while processing (else ``level[state]``)
             + precursor drift in the ``degradation_window_h`` before a failure
    value  = gain * first-order-response(target) + offset + noise

    ``gain`` and ``offset`` make each tool of the type a little different
    (``tool_gain_std``, ``tool_offset_std``, plus any ``ToolSetting``);
    ``time_constant_min`` makes the value follow setpoint changes gradually.
    """

    id: str
    name: str
    unit: str
    level: dict[str, float] = Field(description="Steady value per tool state; 'IDLE' is the fallback")
    noise_std: float = Field(default=0.0, ge=0)
    drift_to_failure: float = Field(default=0.0, description="Change reached at the moment of failure")
    drift_states: list[str] = Field(
        default_factory=lambda: ["PROD", "IDLE"],
        description="States in which the precursor drift shows and limits are checked",
    )
    low_limit: float | None = None
    high_limit: float | None = None
    period_min: float | None = Field(default=None, gt=0, description="Sampling period; default from Scenario")
    tool_offset_std: float = Field(default=0.0, ge=0, description="Tool-to-tool offset spread (same unit)")
    tool_gain_std: float = Field(default=0.0, ge=0, description="Tool-to-tool gain spread (0.01 = 1 %)")
    time_constant_min: float = Field(default=0.0, ge=0, description="First-order response to setpoint changes")
    aging_per_day: float = Field(
        default=0.0,
        description="Ageing: change of the value per day since the tool's last PM or repair, in the drift states"
        " (not a failure precursor)",
    )
    fault: SensorFault | None = Field(
        default=None, description="Faults of the sensor itself: readings labelled `sensor_fault` while one lasts"
    )
    apc: Apc | None = Field(
        default=None,
        description="Run-to-run control of the process this sensor measures: corrections that cancel slow"
        " deviations (and part of the failure precursors)",
    )


class ToolSetting(_Model):
    """Settings of one physical tool from a point in time (calibration, matching, a setpoint change).

    Several entries for the same tool form its setting history; the latest
    ``from_h`` at or before a sample applies.
    """

    tool_id: str
    from_h: float = Field(default=0.0, ge=0, description="Effective from this simulation hour")
    offsets: dict[str, float] = Field(default_factory=dict, description="Sensor id -> added offset")
    gains: dict[str, float] = Field(default_factory=dict, description="Sensor id -> multiplier")
    note: str | None = None


class Maintenance(_Model):
    """A preventive maintenance plan: every ``every_h`` calendar hours (time
    based), every ``every_wafers`` wafers processed (counter based) or when
    the tool's process drift reaches ``at_drift`` (drift based, ADR 0009), the
    tool stops for ``duration_h``. A PM that falls due while the tool is busy or
    down starts when it would turn idle."""

    name: str
    every_h: float | None = Field(default=None, gt=0, description="Calendar hours between PMs (time based)")
    every_wafers: int | None = Field(default=None, ge=1, description="Wafers processed between PMs (counter based)")
    at_drift: float | None = Field(
        default=None,
        gt=0,
        lt=1,
        description="Rework probability the tool's process drift adds at which the PM is due (drift based; needs the"
        " equipment type's `drift`). Any renewal (repair, PM, predictive maintenance) restarts the drift.",
    )
    duration_h: float = Field(
        gt=0, description="Hours the tool is down for the PM (the mean when duration_offset_h is set)"
    )
    duration_offset_h: float = Field(
        default=0.0, ge=0, description="Random PM durations: uniform within duration_h +/- this"
    )
    first_h: float | None = Field(default=None, ge=0, description="Hours to the first time-based PM; default every_h")
    as_good_as_new: bool = Field(
        default=False,
        description="The PM leaves the tool as good as new: the failure due is cancelled and a new time to failure is"
        " drawn at the PM's end (only Weibull failures with a shape above 1 fail less for it)",
    )
    restoration: float | None = Field(
        default=None,
        gt=0,
        le=1,
        description="Imperfect maintenance (Kijima type I): the PM takes this share off the tool's virtual age, and the"
        " next failure is drawn given the age left (1 = as good as new; not with as_good_as_new)",
    )
    covers: list[str] = Field(
        default_factory=list,
        description="Names of the type's plans whose work this PM includes, and what those cover in turn: they start"
        " their interval again with it, and one due at the same time is not done apart. The PM's own duration and"
        " restoration stand for all of it. The capacity plan counts the PMs as if apart",
    )
    grace: float = Field(
        default=0.0,
        ge=0,
        lt=1,
        description="Share of its interval the PM may run over to wait for one that covers it: when it falls due and a"
        " covering plan, counted the same way (hours or wafers), falls due within that, it is left to it (0: never)."
        " If the other then does not come in time, it falls due at the limit at the latest",
    )

    @model_validator(mode="after")
    def _one_interval(self) -> Maintenance:
        if self.as_good_as_new and self.restoration is not None:
            raise ValueError("give restoration or as_good_as_new, not both")
        if sum(x is not None for x in (self.every_h, self.every_wafers, self.at_drift)) != 1:
            raise ValueError("give exactly one of every_h, every_wafers and at_drift")
        if 0 < self.duration_h <= self.duration_offset_h:
            raise ValueError(f"duration_offset_h must be < {self.duration_h}, got {self.duration_offset_h}")
        longest = self.duration_h + self.duration_offset_h
        if self.every_h is not None and longest >= self.every_h:
            raise ValueError(f"duration_h must be < every_h ({self.every_h}), got {longest}")
        return self


class PmMerge(_Model):
    """Merged PMs of an equipment type: when a PM starts, the tool's other due
    plans, and those no longer than it within ``window`` of their interval of
    falling due, are done in the same stop. It takes the longest of them in full and each other
    one ``saved_h`` hours less than alone (at least 0). A plan done early counts
    its next interval from then. Plans by drift (``at_drift``) join only once
    due. The capacity plan counts the PMs as if apart."""

    window: float = Field(
        default=0.0,
        ge=0,
        lt=1,
        description="Share of a plan's own interval it may be done early to join a PM at least as long"
        " (0: only plans already due join)",
    )
    saved_h: float = Field(default=0.0, ge=0, description="Hours each PM that joins a longer one takes less than alone")


class SetupChange(_Model):
    """The setup time of one change of setup state on a tool (a setup matrix entry)."""

    # ``from`` is a Python keyword: the field is ``from_`` in Python, ``from`` in JSON
    model_config = ConfigDict(extra="forbid", validate_by_name=True, validate_by_alias=True, serialize_by_alias=True)

    from_: str | None = Field(
        default=None,
        alias="from",
        description="Setup state before; none means from any state (including a tool not set up yet)",
    )
    to: str = Field(description="Setup state after")
    setup_min: float = Field(ge=0, description="Minutes the change takes")
    min_runs: int = Field(
        default=1,
        ge=1,
        description="Setup campaign: jobs the tool runs in the new state before it changes again, while lots"
        " that need no change wait in the top rank of its queue",
    )


class ConditionMonitoring(_Model):
    """Condition monitoring of an equipment type (ADR 0007): a detector that
    raises a ``condition_alarm`` ``lead_h`` before a share ``recall`` of the
    failures. A ``Scenario.maintenance_policy`` decides whether the tool is
    maintained, which averts the failure."""

    lead_h: float = Field(gt=0, description="Hours before a failure the alarm comes")
    recall: float = Field(default=1.0, ge=0, le=1, description="Share of failures that get an alarm")
    maintenance_h: float = Field(
        gt=0,
        description="Hours a maintenance after an alarm takes (tool state PM); it renews the tool like a repair",
    )
    false_alarms_per_week: float = Field(
        default=0.0,
        ge=0,
        description="False alarms (no failure coming) per week and tool, on average, while the tool is up",
    )


class ProcessDrift(_Model):
    """Process drift of an equipment type (ADR 0009): from a tool's last
    renewal (end of a repair, PM or predictive maintenance) its process adds
    ``rework_per_day`` to the rework probability of the route's rework loops
    it runs in, less the share ``apc`` that run-to-run control cancels, up to
    ``max_rework`` in all. With ``apc_lag_days`` L instead, run-to-run control
    holds the drift at a lag: it adds ``rework_per_day`` x L x (1 - exp(-days
    / L)), levelling off at ``rework_per_day`` x L."""

    rework_per_day: float = Field(gt=0, description="Rework probability added per day since the tool's last renewal")
    max_rework: float = Field(
        default=0.5, gt=0, lt=1, description="Cap on a step's rework probability with drift (at least its own)"
    )
    apc: float = Field(default=0.0, ge=0, le=1, description="Share of the drift run-to-run control (APC) cancels")
    apc_lag_days: float | None = Field(
        default=None,
        gt=0,
        description="Run-to-run control as a lag instead of a share (not with apc): the drift added levels off at"
        " rework_per_day x apc_lag_days, approached as 1 - exp(-days / apc_lag_days)",
    )
    sensor: str | None = Field(
        default=None,
        description="The sensor of the type (own or from its template) that shows this drift: it ages rework_per_day"
        " x sensor_change a day, in place of its own aging_per_day",
    )
    sensor_change: float | None = Field(
        default=None,
        description="With sensor: the sensor's change per unit of rework probability the drift adds (signed, not 0)",
    )

    @model_validator(mode="after")
    def _sensor_link(self) -> ProcessDrift:
        if self.apc_lag_days is not None and self.apc != 0:
            raise ValueError("give apc or apc_lag_days, not both")
        if (self.sensor is None) != (self.sensor_change is None):
            raise ValueError("sensor and sensor_change go together")
        if self.sensor_change is not None and (self.sensor_change == 0 or not math.isfinite(self.sensor_change)):
            raise ValueError("sensor_change must be a finite number other than 0")
        return self


class MajorFailure(_Model):
    """Failures of an equipment type that damage the tool (parts broken by a
    worn one, a contaminated chamber, a wait for spares): a failure is a major
    one with ``probability``, and its repair then takes ``mttr_h`` on average
    instead of the type's ``mttr_h`` (same distribution and ``repair_cv``).
    With ``from_age_h`` only failures of a tool that has run at least so long
    since it was as good as new can be: PMs that restore the tool in time then
    prevent the major failures, whatever the failure distribution."""

    probability: float = Field(gt=0, le=1, description="Probability that a failure is a major one")
    mttr_h: float = Field(gt=0, description="Mean time to repair after a major failure (hours)")
    from_age_h: float = Field(
        default=0.0,
        ge=0,
        description="Hours of the tool's virtual age (since a repair or a PM that restores it) from which failures can"
        " be major ones",
    )


class ToolModel(_Model):
    """How one tool fails, is repaired and maintained where it differs from its
    equipment type (``EquipmentType.tools``): what is left out is as the type
    has it. The simulator runs it so; the capacity plan, which counts tools
    rather than naming them, takes every tool to be like its type."""

    mtbf_h: float | None = Field(default=None, gt=0, description="Mean time between failures (calendar hours)")
    failure_dist: Literal["exponential", "weibull"] | None = Field(
        default=None, description="Distribution of time to failure"
    )
    weibull_shape: float | None = Field(default=None, gt=0, description="Shape k; k > 1 means wear-out")
    mttr_h: float | None = Field(
        default=None,
        gt=0,
        description="Mean time to repair (hours); a tool with its own has the type's major failures only if they are"
        " given here too",
    )
    repair_dist: Literal["exponential", "lognormal", "fixed"] | None = Field(
        default=None, description="Distribution of time to repair"
    )
    repair_cv: float | None = Field(default=None, ge=0, description="Coefficient of variation of repair time")
    major_failure: MajorFailure | None = Field(default=None, description="Failures that damage the tool")
    pm: list[Maintenance] | None = Field(
        default=None,
        description="Preventive maintenance plans, in place of all the type's (an empty list: none)",
    )


class EquipmentType(_Model):
    id: str
    name: str
    footprint_m: tuple[float, float] = Field(description="(width, depth) in metres")
    height_m: float = 2.5
    # reliability
    mtbf_h: float | None = Field(default=None, gt=0, description="Mean time between failures (calendar hours)")
    mttr_h: float | None = Field(default=None, gt=0, description="Mean time to repair (hours)")
    failure_dist: Literal["exponential", "weibull"] = "exponential"
    weibull_shape: float = Field(default=1.5, gt=0, description="Shape k; k > 1 means wear-out")
    repair_dist: Literal["exponential", "lognormal", "fixed"] = "lognormal"
    repair_cv: float = Field(default=0.5, ge=0, description="Coefficient of variation of repair time")
    degradation_window_h: float = Field(default=12.0, ge=0, description="Precursor window before a failure")
    # sensors
    sensor_template: str | None = Field(default=None, description="Name of a built-in sensor set, e.g. 'etch'")
    sensors: list[SensorSpec] = Field(default_factory=list, description="Extra or overriding sensors")
    pm: list[Maintenance] = Field(default_factory=list, description="Preventive maintenance plans")
    setup_changes: list[SetupChange] = Field(
        default_factory=list,
        description="Sequence-dependent setup times; a change not listed takes the step's setup_min",
    )
    # assets
    usd_asset: str | None = Field(default=None, description="Path/URI of the USD asset")
    aas_id: str | None = Field(default=None, description="Asset Administration Shell id")
    monitoring: ConditionMonitoring | None = Field(
        default=None, description="Condition monitoring: alarms ahead of failures that a maintenance policy may act on"
    )
    drift: ProcessDrift | None = Field(
        default=None,
        description="Process drift (ADR 0009): rework its process adds per day since the tool's last renewal, less"
        " what run-to-run control cancels",
    )
    pm_merge: PmMerge | None = Field(
        default=None,
        description="PMs done together in one stop: when one starts, the due plans and shorter ones due soon join it"
        " (without: each plan has a stop of its own)",
    )
    scrap_on_failure: float = Field(
        default=0.0,
        ge=0,
        le=1,
        description="Probability that a failure during processing scraps the lots of the job: they leave the line, and"
        " the tool is empty after the repair. Otherwise, and in a setup, the job resumes",
    )
    major_failure: MajorFailure | None = Field(
        default=None,
        description="Failures that damage the tool: some take a much longer repair (without: every repair is drawn"
        " around mttr_h)",
    )
    tools: dict[str, ToolModel] = Field(
        default_factory=dict,
        description="Tools (by id) that fail, are repaired or maintained unlike the others of the type",
    )

    def of_tool(self, tool_id: str) -> EquipmentType:
        """The type as the tool ``tool_id`` has it: with its own model in place, and no ``tools``."""
        own = self.tools.get(tool_id, ToolModel())
        given = {k: v for k in ToolModel.model_fields if (v := getattr(own, k)) is not None}
        if "mttr_h" in given:
            given.setdefault("major_failure", None)
        return EquipmentType(**{k: getattr(self, k) for k in EquipmentType.model_fields} | given | {"tools": {}})

    @model_validator(mode="after")
    def _tools_make_sense(self) -> EquipmentType:
        for tool_id in self.tools:
            self.of_tool(tool_id)
        return self

    @model_validator(mode="after")
    def _common_causes_agree(self) -> EquipmentType:
        causes: dict[str, tuple[float, float]] = {}
        for s in self.sensors:
            if s.fault is not None and s.fault.common is not None:
                first = causes.setdefault(s.fault.common, (s.fault.per_week, s.fault.duration_h))
                if first != (s.fault.per_week, s.fault.duration_h):
                    raise ValueError(
                        f"faults with common cause {s.fault.common!r} need the same per_week and duration_h"
                    )
        if self.drift is None and any(m.at_drift is not None for m in self.pm):
            raise ValueError("a pm plan's at_drift needs the type's drift")
        covers: dict[str, set[str]] = {}
        for m in self.pm:
            covers.setdefault(m.name, set()).update(m.covers)
        for name, covered in covers.items():
            if unknown := covered - covers.keys():
                raise ValueError(f"pm plan {name!r} covers {min(unknown)!r}: no such plan")
            seen, todo = set(), list(covered)
            while todo:
                if (c := todo.pop()) not in seen:
                    seen.add(c)
                    todo += covers[c]
            if name in seen:
                raise ValueError(f"pm plan {name!r} must not cover itself, nor through others")
        linked = self.drift.sensor if self.drift is not None else None
        if any(s.id == linked and s.aging_per_day != 0 for s in self.sensors):
            raise ValueError(f"sensor {linked!r} ages with the drift: leave its aging_per_day 0")
        return self


# ---------------------------------------------------------- capacity (M4)


class ToolGroup(_Model):
    id: str
    equipment_type: str
    count: int = Field(ge=1)
    dispatch_rule: str = "fifo"
    utilization_planned: float | None = None


# ------------------------------------------------------------ layout (M5)


class Placement(_Model):
    tool_id: str
    tool_group: str
    bay: str
    x_m: float
    y_m: float
    rotation_deg: float = 0.0


class Bay(_Model):
    id: str
    x_m: float
    y_m: float
    width_m: float
    length_m: float
    faces: Literal["south", "north"] = Field(
        default="south",
        description="Which way the front (the AMHS side, where the port is) faces: south = its edge at y_m, "
        "north = at y_m + length_m",
    )

    @model_serializer(mode="wrap")
    def _skip_south(self, handler: SerializerFunctionWrapHandler) -> dict[str, Any]:
        # as the engine writes it: layouts without north-facing bays read as before
        data = handler(self)
        if data.get("faces") == "south":
            del data["faces"]
        return data


class Layout(_Model):
    id: str
    site_id: str
    bays: list[Bay]
    placements: list[Placement]
    issues: list[str] = Field(default_factory=list, description="Constraint violations")


# -------------------------------------------------------------- AMHS (M6)


class AmhsNode(_Model):
    id: str
    x_m: float
    y_m: float
    kind: Literal["port", "junction", "stocker"] = "junction"
    tool_id: str | None = None


class AmhsEdge(_Model):
    src: str
    dst: str
    length_m: float
    max_speed_m_s: float | None = Field(
        default=None,
        gt=0,
        description="Speed limit on this segment (e.g. a curve); vehicles run at the slower of it and their own speed",
    )
    lanes: int | None = Field(
        default=None,
        ge=1,
        description="One-way lanes side by side on this segment under rail blocking (None: the scenario's "
        "`RailBlocking.lanes`)",
    )


class AmhsGraph(_Model):
    id: str
    nodes: list[AmhsNode]
    edges: list[AmhsEdge]
    vehicle_speed_m_s: float = 3.0
    vehicles: int = 10
    vehicle_accel_m_s2: float | None = Field(
        default=None,
        gt=0,
        description="Vehicle acceleration in m/s²: every trip starts from standstill and ends in one (None: "
        "vehicles drive at full speed throughout)",
    )
    vehicle_decel_m_s2: float | None = Field(
        default=None, gt=0, description="Vehicle deceleration in m/s² (None: the acceleration)"
    )

    @model_validator(mode="after")
    def _decel_needs_accel(self) -> AmhsGraph:
        if self.vehicle_decel_m_s2 is not None and self.vehicle_accel_m_s2 is None:
            raise ValueError("vehicle_decel_m_s2 needs vehicle_accel_m_s2")
        return self


# ---------------------------------------------------------- scenario (M7)


class RailBlocking(_Model):
    """Rail blocking: a rail edge of length ``L`` holds at most ``max(1, floor(L /
    spacing_m))`` vehicles at a time on each of its ``lanes``; a vehicle that cannot enter the next edge
    waits at the end of its own, blocking the ones behind it."""

    spacing_m: float = Field(
        default=2.0, gt=0, description="Metres of rail a vehicle takes: its length plus the gap it keeps"
    )
    ports_on_line: bool = Field(
        default=False,
        description="Ports stand on the main line: a vehicle loading or unloading stops on the rail, and the "
        "vehicles behind it wait until it is done (each move's handling minute splits into half at the pickup "
        "and half at the drop).",
    )
    single_track: bool = Field(
        default=False,
        description="An edge and its reverse are one track: a vehicle enters a run of two-way edges only when no "
        "oncoming vehicle holds any of them, and holds each for its direction until it leaves it.",
    )
    lanes: int = Field(
        default=1,
        ge=1,
        description="Lanes side by side on every edge, all one way: an edge holds this many times the vehicles, "
        "and a vehicle loading on the line stops the ones behind it only while every lane of its edge is held "
        "(the others overtake it).",
    )


class BayBuffer(_Model):
    """Lot room of the bays: ``lots`` + ``lots_per_tool`` x the bay's tools (at
    least one). Lots waiting at a bay (queued or held by start control) and on
    their way there count; lots in process do not. A lot that would exceed it
    goes to the stocker nearest to its bay and is fetched, by rank and then the
    time it was stored, when a place frees. Super hot lots always go to the bay.
    A stocker holds ``stocker_lots`` lots (0: no limit; with all full the lot goes
    to its bay anyway); its ``cranes`` store and retrieve one lot at a time
    each, ``handling_min`` a lot. A lot goes to the stocker with room where the
    cranes' backlog plus the rail minutes to the bay is least. With
    ``hold_at_origin`` a lot for a full bay stays where it is (on the port of
    the tool it left, or at the line's stocker) instead, and no stocker is
    needed. Then ``port_lots`` caps the lots on a tool's port: a tool whose
    port is full takes no job (state BLOCKED) until one leaves."""

    lots: int = Field(default=0, ge=0, description="Lots a bay holds whatever its tools (side-track storage)")
    lots_per_tool: int = Field(default=0, ge=0, description="Lots a bay holds per tool in it (load ports)")
    stocker_lots: int = Field(
        default=0, ge=0, description="Lots a stocker holds (0: no limit); lots on their way there count"
    )
    handling_min: float = Field(
        default=0.0, ge=0, description="Minutes the stocker's crane takes to store or retrieve a lot, one lot at a time"
    )
    cranes: int = Field(default=1, ge=1, description="Cranes per stocker, each handling one lot at a time")
    hold_at_origin: bool = Field(
        default=False,
        description="A lot for a full bay waits where it is (the port of the tool it left) instead of in a stocker",
    )
    port_lots: int = Field(
        default=0,
        ge=0,
        description="With hold_at_origin: lots a tool's port holds (0: no limit); a tool whose port is full takes"
        " no job (state BLOCKED)",
    )

    @model_validator(mode="after")
    def _ports(self) -> BayBuffer:
        if self.port_lots > 0 and not self.hold_at_origin:
            raise ValueError("port_lots needs hold_at_origin")
        return self


class ReleaseControl(_Model):
    """Release control: the products' planned releases are orders; an order
    waits (first planned, first released) while the line is full and goes in
    when it is not. Full: ``wip_lots`` lots between release and ship (CONWIP),
    or the bottleneck's work not yet started (the expected minutes of its
    steps still ahead of the lots in the line, per tool) at ``bottleneck_h``
    hours or more (workload regulation). The release event's ``value`` is the
    minutes it waited."""

    wip_lots: int | None = Field(default=None, ge=1, description="Most lots in the line at once (CONWIP)")
    bottleneck_h: float | None = Field(
        default=None,
        gt=0,
        description="Most hours of work per bottleneck tool in the line not yet started at the bottleneck"
        " (workload regulation)",
    )
    bottleneck: str | None = Field(
        default=None,
        description="The bottleneck's tool group; none = the group of the highest planned utilization"
        " (else of the most work per tool)",
    )

    @model_validator(mode="after")
    def _limits(self) -> ReleaseControl:
        if self.wip_lots is None and self.bottleneck_h is None:
            raise ValueError("set wip_lots or bottleneck_h")
        if self.bottleneck is not None and self.bottleneck_h is None:
            raise ValueError("bottleneck needs bottleneck_h")
        return self


class Scenario(_Model):
    id: str
    horizon_h: float = Field(default=24 * 7, gt=0)
    seed: int = 0
    transport_min: float | None = Field(default=None, description="Fixed transport time; None = derive from AMHS graph")
    transport_offset_min: float = Field(
        default=0.0,
        ge=0,
        description="Random transport times: with transport_min, each move takes a uniform time within"
        " transport_min +/- this",
    )
    max_batch_wait_min: float = Field(default=60.0, ge=0, description="Longest a batch tool waits for a full batch")
    failures: bool = Field(default=True, description="Simulate breakdowns from MTBF/MTTR")
    sensor_period_min: float = Field(default=5.0, gt=0, description="Default sensor sampling period")
    maintenance_policy: str | None = Field(
        default=None,
        description="Maintenance policy plugin that answers condition alarms (e.g. 'predictive');"
        " none = alarms are only recorded",
    )
    vehicle_contention: bool = Field(
        default=False,
        description="Moves need one of the AMHS graph's vehicles: lots wait for a free one,"
        " which drives empty to fetch them",
    )
    rail_blocking: RailBlocking | None = Field(
        default=None,
        description="Vehicles block each other on the rail (needs vehicle_contention): they drive edge by edge,"
        " an edge holds as many as fit at the spacing",
    )
    bay_buffer: BayBuffer | None = Field(
        default=None,
        description="Bays hold a limited number of lots: a lot whose bay is full waits in the stocker nearest to it"
        " (needs a stocker in the AMHS graph)",
    )
    batch_policy: Literal["max_wait", "look_ahead"] = Field(
        default="max_wait",
        description="When a batch tool starts a batch that is not full: 'max_wait' (when the oldest lot has waited"
        " max_batch_wait_min) or 'look_ahead' (also at once unless waiting for the lots due before then takes fewer"
        " tool minutes per lot)",
    )
    look_ahead_steps: int = Field(
        default=1,
        ge=1,
        description="Look-ahead batching counts the lots due within this many steps of their route (1: lots on their"
        " way to the batching step or in process just before it); a lot further back is due at its arrival plus each"
        " step's queue, process and move minutes in between",
    )
    batch_wait_weight: float = Field(
        default=0.0,
        ge=0,
        description="Look-ahead batching also weighs the lots' waiting: tool minutes per lot-minute waited, added to"
        " the tool minutes per lot of waiting for the due lots (the waiting lots and the earlier arrivals wait until"
        " the last one comes); 0 weighs tool time only",
    )
    release_control: ReleaseControl | None = Field(
        default=None,
        description="Release control: planned releases wait while the line holds wip_lots lots (CONWIP) or while"
        " the work waiting for the bottleneck exceeds bottleneck_h hours a tool",
    )
    reserve_ahead: bool = Field(
        default=False,
        description="Super hot lots hold a tool at their next step from their track-in at the current one"
        " (SMT2020's reservation), not only from the move there",
    )
    pm_stagger: bool = Field(
        default=False,
        description="PM phases are spread over each group's tools: of n tools the k-th (from 0) starts k/n of the"
        " way into each counter- or time-based PM interval, as in a line that has run for a while, instead of all"
        " at its start, where a group's PMs fall due together",
    )
    pm_window_h: float | None = Field(
        default=None,
        gt=0,
        description="PMs by hours or wafers start only every pm_window_h hours, in all groups at the same time (a "
        "shutdown; a tool at work finishes its job first): each at the stop nearest to when it falls due, by "
        "hours or by the wafers of the last interval, with what its tool has due at the same stop; "
        "Maintenance.grace then has no effect, and PMs due on drift come when they are due",
    )
    deliver_to_tool_bay: bool = Field(
        default=False,
        description="Lots run on a tool outside their group's bay ride a vehicle from the group's bay to the tool's"
        " bay after track-in (or take the fixed move time); the tool processes them when the last has arrived",
    )
    send_to_free_tool: bool = Field(
        default=False,
        description="A lot bound for a group standing in several bays goes to the bay of a free tool there when none"
        " is free in the group's bay; a free tool takes lots in its own bay first (needs deliver_to_tool_bay; not"
        " with bay_buffer)",
    )
    pre_dispatch: bool = Field(
        default=False,
        description="At its move's start a lot for a group standing in several bays is bound to the tool expected to be"
        " ready for it first (travel to the tool's bay against the end of its job and the work already bound"
        " to it) and goes to that tool's bay; only that tool runs it, unless the tool fails or goes into a PM"
        " first (needs deliver_to_tool_bay; not with send_to_free_tool or bay_buffer)",
    )
    intrabay_vehicles: int = Field(
        default=0,
        ge=0,
        description="Vehicles of each bay's own on its intrabay rail: a lot rides one from the bay's port to its tool's"
        " load port at track-in and back at track-out, waiting for a free one (0: the lots ride without"
        " vehicles; needs intrabay rails; not with deliver_to_tool_bay)",
    )
    intrabay_blocking: RailBlocking | None = Field(
        default=None,
        description="Intrabay vehicles block each other on the intrabay rails (needs intrabay_vehicles): they drive"
        " edge by edge, an edge holds as many as fit at the spacing; with ports_on_line one loading or unloading"
        " at a load port stops the ones behind it",
    )

    @model_validator(mode="after")
    def _transport_offset(self) -> Scenario:
        if self.transport_offset_min > 0:
            if self.transport_min is None:
                raise ValueError("transport_offset_min needs transport_min")
            if self.transport_min <= self.transport_offset_min:
                raise ValueError(
                    f"transport_offset_min must be < {self.transport_min}, got {self.transport_offset_min}"
                )
        if self.send_to_free_tool and not self.deliver_to_tool_bay:
            raise ValueError("send_to_free_tool needs deliver_to_tool_bay")
        if self.send_to_free_tool and self.bay_buffer is not None:
            raise ValueError("send_to_free_tool does not work with bay_buffer")
        if self.intrabay_vehicles > 0 and self.deliver_to_tool_bay:
            raise ValueError("intrabay_vehicles does not work with deliver_to_tool_bay")
        if self.intrabay_blocking is not None and self.intrabay_vehicles == 0:
            raise ValueError("intrabay_blocking needs intrabay_vehicles")
        if self.batch_wait_weight > 0 and self.batch_policy != "look_ahead":
            raise ValueError("batch_wait_weight needs batch_policy look_ahead")
        if self.look_ahead_steps > 1 and self.batch_policy != "look_ahead":
            raise ValueError("look_ahead_steps needs batch_policy look_ahead")
        if self.pre_dispatch and not self.deliver_to_tool_bay:
            raise ValueError("pre_dispatch needs deliver_to_tool_bay")
        if self.pre_dispatch and (self.send_to_free_tool or self.bay_buffer is not None):
            raise ValueError("pre_dispatch does not work with send_to_free_tool or bay_buffer")
        return self


# ------------------------------------------------------------- events


EventKind = Literal[
    "lot_release",
    "queue",
    "track_in",
    "track_out",
    "move_start",
    "move_request",
    "move_end",
    "tool_state",
    "lot_ship",
    "lot_scrap",
    "failure",
    "repair",
    "alarm",
    "rework",
    "queue_time_violation",
    "condition_alarm",
    "predictive_maintenance",
    "store",
    "retrieve",
    "intrabay_move",
    "intrabay_arrive",
]


class SimEvent(_Model):
    """One event, from simulation or from the real fab (same schema)."""

    t: float = Field(description="Minutes since scenario start (or epoch for live)")
    kind: EventKind
    lot_id: str | None = None
    tool_id: str | None = None
    step_id: str | None = None
    location: str | None = None
    state: str | None = None
    sensor_id: str | None = Field(default=None, description="For 'alarm' events")
    value: float | None = Field(
        default=None,
        description="For 'alarm' events the reading; for 'queue_time_violation' events the minutes over the limit;"
        " for 'condition_alarm' and 'predictive_maintenance' events the minutes to the failure"
        " (none for a false alarm); for 'move_start' events with vehicle contention the minutes the vehicle"
        " drove empty to the lot",
    )
    vehicle_id: str | None = Field(
        default=None, description="Vehicle of 'move_start' and 'move_end' events, with vehicle contention"
    )
    source: Literal["sim", "live"] = "sim"


class SensorReading(_Model):
    """One sample of one sensor on one tool (sim or live).

    ``minutes_to_failure`` is a training label for predictive maintenance:
    the time until this tool's next failure, or None if none follows.
    """

    t: float
    tool_id: str
    sensor_id: str
    value: float
    state: str
    recipe_id: str | None = None
    phase: str | None = None
    target: float | None = Field(default=None, description="Nominal setpoint or level, before tool effects")
    minutes_to_failure: float | None = None
    sensor_fault: Literal["stuck", "offset", "noise", "dropout"] | None = Field(
        default=None, description="Kind of the sensor fault under way (`stuck`, `offset`), if any"
    )
    source: Literal["sim", "live"] = "sim"
