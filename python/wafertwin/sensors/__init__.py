"""wafertwin-sensors: sensor data designed into each equipment type.

Sensors are part of the equipment design (``EquipmentType.sensor_template``
and ``EquipmentType.sensors``). Their readings are synthesised from any
SimEvent stream, so they follow what each tool was doing:

    target = recipe-phase setpoint while processing, else level[state]
           + precursor drift in the degradation window before a failure
    value  = gain * first_order(target) + offset + noise

* **Recipes**: each step names a recipe; its phases (stabilise, main,
  over-etch, ...) are scaled to the step's process time and set sensor
  targets. Time spent DOWN during a step does not advance the recipe.
* **Tool-to-tool variation**: every tool gets its own gain and offset per
  sensor (``tool_gain_std``, ``tool_offset_std``), reproducible per seed.
* **Setting history**: ``ToolSetting`` entries add offsets and gains from a
  given hour on (calibration, chamber matching, a changed setpoint).
* **Dynamics**: ``time_constant_min`` gives a first-order response, so
  values move gradually at phase changes.
* **Alarms**: while a recipe sets a sensor, limits follow the setpoint (the
  phase's ``tolerance``, or the sensor's limits shifted with the setpoint);
  otherwise the sensor's absolute limits apply. Edge-triggered, and not
  checked for 3 time constants after a target change (settling).
* **Labels**: ``minutes_to_failure`` for remaining-useful-life models, and
  ``target`` (the nominal value) so residuals can be computed.

Synthesis runs on the engine (crate ``wafertwin-sensors``), which also holds
the built-in templates (``TEMPLATES``). Because it reads only events, it
works on the output of any simulator,
and live data from ``wafertwin-connect`` uses the same ``SensorReading`` schema.
"""

from __future__ import annotations

import json
from collections.abc import Iterable, Iterator, Sequence
from dataclasses import dataclass, field
from functools import cache
from pathlib import Path
from typing import Any

from pydantic import BaseModel, TypeAdapter

from wafertwin.core import (
    EquipmentType,
    Layout,
    Recipe,
    SensorReading,
    SensorSpec,
    SimEvent,
    Step,
    ToolGroup,
    ToolSetting,
    engine,
)

SETTLE_TAUS = 3.0  # alarms are not checked until a sensor has settled after a target change
CSV_FIELDS = [
    "t", "tool_id", "sensor_id", "value", "state", "recipe_id", "phase", "target", "minutes_to_failure", "source",
]  # fmt: skip
CSV_FIELDS_WITH_FAULT = [*CSV_FIELDS, "sensor_fault"]
"""The header when any sensor has a ``fault`` model."""

_SPECS = TypeAdapter(list[SensorSpec])
_READINGS = TypeAdapter(list[SensorReading])


@dataclass
class Context:
    """Everything beyond the events that shapes the readings."""

    steps: dict[str, Step] = field(default_factory=dict)
    recipes: dict[str, Recipe] = field(default_factory=dict)
    settings: list[ToolSetting] = field(default_factory=list)


# ------------------------------------------------------------------ public


def __getattr__(name: str) -> Any:
    if name == "TEMPLATES":  # the engine's built-in sensor sets, loaded on first use
        return _templates()
    raise AttributeError(f"module {__name__!r} has no attribute {name!r}")


@cache
def _templates() -> dict[str, list[SensorSpec]]:
    raw = json.loads(engine.get().templates())
    return {name: _SPECS.validate_python(specs) for name, specs in raw.items()}


def sensors_for(eq: EquipmentType | None) -> list[SensorSpec]:
    """The template's sensors, overridden or extended by the type's own list (matched by id).

    Raises ``KeyError`` for an unknown ``sensor_template``."""
    if eq is None:
        return []
    return _SPECS.validate_json(engine.call(engine.get().sensors_for, engine.js(eq), error=KeyError))


def tool_equipment(
    layout: Layout, tool_groups: Sequence[ToolGroup], equipment: dict[str, EquipmentType]
) -> dict[str, EquipmentType]:
    eq_type = {tg.id: tg.equipment_type for tg in tool_groups}
    return {
        p.tool_id: equipment[eq_type[p.tool_group]] for p in layout.placements if eq_type.get(p.tool_group) in equipment
    }


def check(ctx: Context, equipment: dict[str, EquipmentType], tools: Iterable[str] = ()) -> list[str]:
    """Consistency problems between steps, recipes, sensors and tool settings."""
    issues = []
    for s in ctx.steps.values():
        if s.recipe_id and s.recipe_id not in ctx.recipes:
            issues.append(f"step {s.id}: unknown recipe {s.recipe_id}")
        elif s.recipe_id and ctx.recipes[s.recipe_id].equipment_type != s.tool_group:
            r = ctx.recipes[s.recipe_id]
            issues.append(f"step {s.id}: recipe {r.id} is for {r.equipment_type}, step runs on {s.tool_group}")
    for r in ctx.recipes.values():
        known = {x.id for x in sensors_for(equipment.get(r.equipment_type))}
        for ph in r.phases:
            for sid in (*ph.setpoints, *ph.tolerance):
                if sid not in known:
                    issues.append(f"recipe {r.id} phase {ph.name}: {r.equipment_type} has no sensor {sid}")
    tools = set(tools)
    for st in ctx.settings:
        if tools and st.tool_id not in tools:
            issues.append(f"tool setting for unknown tool {st.tool_id}")
    return issues


def iter_readings(
    events: Iterable[SimEvent],
    tools: dict[str, EquipmentType],
    period_min: float = 5.0,
    seed: int = 0,
    alarms: list[SimEvent] | None = None,
    ctx: Context | None = None,
    start_min: float = 0.0,
    end_min: float | None = None,
) -> Iterator[SensorReading]:
    """Yield readings tool by tool, sensor by sensor, in time order.

    Pass a list as ``alarms`` to collect ``alarm`` events. ``start_min`` and
    ``end_min`` restrict the samples to a window (labels still see all failures).
    """
    kw = _engine_args(events, tools, period_min, seed, ctx, start_min, end_min)
    rows, found = _call(engine.get().readings, kw)
    if alarms is not None:
        alarms.extend(engine.events_of(found))
    yield from _READINGS.validate_json(rows)


def write_csv(
    events: Iterable[SimEvent],
    tools: dict[str, EquipmentType],
    path: Path,
    period_min: float = 5.0,
    seed: int = 0,
    ctx: Context | None = None,
    start_min: float = 0.0,
    end_min: float | None = None,
) -> tuple[int, list[SimEvent]]:
    """Stream readings to a long-format CSV; return (rows written, alarm events)."""
    kw = _engine_args(events, tools, period_min, seed, ctx, start_min, end_min)
    n, found = _call(engine.get().write_sensors_csv, {**kw, "path": str(path)})
    return n, engine.events_of(found)


def write_parquet(
    events: Iterable[SimEvent],
    tools: dict[str, EquipmentType],
    path: Path,
    period_min: float = 5.0,
    seed: int = 0,
    ctx: Context | None = None,
    start_min: float = 0.0,
    end_min: float | None = None,
) -> tuple[int, list[SimEvent]]:
    """Like :func:`write_csv`, into a Parquet file (columns as ``SensorReading`` fields)."""
    kw = _engine_args(events, tools, period_min, seed, ctx, start_min, end_min)
    n, found = _call(engine.get().write_sensors_parquet, {**kw, "path": str(path)})
    return n, engine.events_of(found)


def sensor_catalog(tools: dict[str, EquipmentType], seed: int = 0) -> list[dict]:
    """One row per (tool, sensor): name, unit, limits and that tool's own gain and offset."""
    return json.loads(_call(engine.get().sensor_catalog, {"tools_": engine.js_map(tools), "seed": seed}))


class AlarmStats(BaseModel):
    """How well sensor alarms foretell the failures of one equipment type: the
    numbers to calibrate its ``ConditionMonitoring`` from (ADR 0007)."""

    equipment_type: str
    tools: int
    failures: int
    """Failures, averted ones (``predictive_maintenance``) included."""
    detected: int
    """Failures with an alarm in their degradation window before them."""
    recall: float | None
    lead_h: float | None
    """Median hours from a detected failure's first alarm to the failure."""
    false_alarms: int
    """Alarms in no failure's degradation window."""
    false_alarms_per_week: float
    """Per tool."""


def alarm_stats(
    events: Iterable[SimEvent], alarms: Iterable[SimEvent], tools: dict[str, EquipmentType]
) -> list[AlarmStats]:
    """Recall, lead time and false alarm rate of the sensor ``alarms`` (from
    ``write_csv`` and friends) against the failures in ``events``, per
    equipment type (sorted by id)."""
    out = engine.get().alarm_stats(engine.events_js(events), engine.events_js(alarms), engine.js_map(tools))
    return [AlarmStats.model_validate(a) for a in json.loads(out)]


class ApcShare(BaseModel):
    """How much of a linked drift sensor's ageing its run-to-run control cancels."""

    equipment_type: str
    sensor: str
    tools: int
    jobs: int
    """Processing stretches weighed (jobs, split by failures)."""
    share: float | None
    """The value for ``ProcessDrift.apc``; none without processing after a renewal."""
    lag_days: float | None = None
    """The value for ``ProcessDrift.apc_lag_days``: the same mean, levelling off after a renewal."""


def drift_apc_shares(events: Iterable[SimEvent], tools: dict[str, EquipmentType]) -> list[ApcShare]:
    """Per equipment type whose ``drift`` names a sensor with ``apc``: the
    share of that sensor's ageing the controller cancels over the jobs in
    ``events``, i.e. the ``ProcessDrift.apc`` that gives the simulator the
    same mean added rework (sorted by id), and ``lag_days``, the
    ``ProcessDrift.apc_lag_days`` with that mean. ``ValueError`` when a drift
    names a sensor the type lacks."""
    out = _call(engine.get().drift_apc_shares, {"events_": engine.events_js(events), "tools_": engine.js_map(tools)})
    return [ApcShare.model_validate(a) for a in json.loads(out)]


# ------------------------------------------------------------------ engine


def _engine_args(events, tools, period_min, seed, ctx, start_min, end_min) -> dict[str, Any]:
    ctx = ctx or Context()
    return {
        "events_": engine.events_js(events), "tools_": engine.js_map(tools), "period_min": period_min,
        "seed": seed, "steps": engine.keyed(ctx.steps), "recipes": engine.keyed(ctx.recipes),
        "settings": engine.js(ctx.settings), "start_min": start_min, "end_min": end_min,
    }  # fmt: skip


def _call(f, kw: dict[str, Any]):
    """``KeyError`` for an unknown sensor template, ``ValueError`` for a bad period."""
    try:
        return engine.call(f, **kw)
    except ValueError as err:
        raise (KeyError(str(err)) if "sensor_template" in str(err) else err) from None


__all__ = [
    "CSV_FIELDS",
    "CSV_FIELDS_WITH_FAULT",
    "TEMPLATES",
    "AlarmStats",
    "alarm_stats",
    "ApcShare",
    "drift_apc_shares",
    "Context",
    "check",
    "iter_readings",
    "sensor_catalog",
    "sensors_for",
    "tool_equipment",
    "write_csv",
    "write_parquet",
]
