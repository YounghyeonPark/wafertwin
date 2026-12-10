"""fabtwin-sensors: sensor data designed into each equipment type.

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

Because synthesis reads only events, it works on the output of any simulator,
and live data from ``fabtwin-connect`` uses the same ``SensorReading`` schema.
"""

from __future__ import annotations

import bisect
import csv
import json
import math
from collections.abc import Iterable, Iterator, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from fabtwin.core import (
    EquipmentType,
    Layout,
    Recipe,
    RecipePhase,
    SensorReading,
    SensorSpec,
    SimEvent,
    Step,
    ToolGroup,
    ToolSetting,
    engine,
)
from fabtwin.equipment import tool_rng
from pydantic import TypeAdapter

from .templates import TEMPLATES

SETTLE_TAUS = 3.0  # alarms are not checked until a sensor has settled after a target change

CSV_FIELDS = [
    "t", "tool_id", "sensor_id", "value", "state", "recipe_id", "phase", "target", "minutes_to_failure", "source",
]  # fmt: skip


@dataclass
class Context:
    """Everything beyond the events that shapes the readings."""

    steps: dict[str, Step] = field(default_factory=dict)
    recipes: dict[str, Recipe] = field(default_factory=dict)
    settings: list[ToolSetting] = field(default_factory=list)


# ------------------------------------------------------------------ public


def sensors_for(eq: EquipmentType | None) -> list[SensorSpec]:
    """The template's sensors, overridden or extended by the type's own list (matched by id)."""
    if eq is None:
        return []
    if eq.sensor_template and eq.sensor_template not in TEMPLATES:
        raise KeyError(f"{eq.id}: unknown sensor_template {eq.sensor_template!r}; have {sorted(TEMPLATES)}")
    merged = {s.id: s for s in TEMPLATES.get(eq.sensor_template or "", [])}
    merged.update({s.id: s for s in eq.sensors})
    return list(merged.values())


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
    if (e := engine.get()) and (kw := _engine_args(events, tools, period_min, seed, ctx, start_min, end_min)):
        rows, found = _engine_call(e.readings, kw)
        if alarms is not None:
            alarms.extend(engine.events_of(found))
        yield from _READINGS.validate_json(rows)
        return
    for row in _rows(events, tools, period_min, seed, alarms, ctx or Context(), start_min, end_min):
        yield SensorReading(**row)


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
    if (e := engine.get()) and (kw := _engine_args(events, tools, period_min, seed, ctx, start_min, end_min)):
        n, found = _engine_call(e.write_sensors_csv, {**kw, "path": str(path)})
        return n, engine.events_of(found)
    alarms: list[SimEvent] = []
    path.parent.mkdir(parents=True, exist_ok=True)
    n = 0
    with path.open("w", newline="", encoding="utf-8") as f:
        w = csv.DictWriter(f, fieldnames=CSV_FIELDS)
        w.writeheader()
        for row in _rows(events, tools, period_min, seed, alarms, ctx or Context(), start_min, end_min):
            w.writerow(row)
            n += 1
    return n, alarms


def sensor_catalog(tools: dict[str, EquipmentType], seed: int = 0) -> list[dict]:
    """One row per (tool, sensor): name, unit, limits and that tool's own gain and offset."""
    if e := engine.get():
        return json.loads(_engine_call(e.sensor_catalog, {"tools_": engine.js_map(tools), "seed": seed}))
    rows = []
    for tid, eq in sorted(tools.items()):
        for s in sensors_for(eq):
            gain, offset = _tool_variation(seed, tid, s)
            rows.append(
                {"tool_id": tid, "sensor_id": s.id, "name": s.name, "unit": s.unit, "low_limit": s.low_limit,
                 "high_limit": s.high_limit, "tool_gain": round(gain, 6), "tool_offset": round(offset, 6)}
            )  # fmt: skip
    return rows


# ------------------------------------------------------------------- engine

_READINGS = TypeAdapter(list[SensorReading])


def _engine_args(events, tools, period_min, seed, ctx, start_min, end_min) -> dict[str, Any] | None:
    """Keyword arguments for the engine, or None when ``ctx`` has a step or recipe under another key."""
    ctx = ctx or Context()
    steps, recipes = engine.by_id(ctx.steps), engine.by_id(ctx.recipes)
    if steps is None or recipes is None:
        return None
    return {
        "events_": engine.events_js(events), "tools_": engine.js_map(tools), "period_min": period_min,
        "seed": seed, "steps": steps, "recipes": recipes, "settings": engine.js(ctx.settings),
        "start_min": start_min, "end_min": end_min,
    }  # fmt: skip


def _engine_call(f, kw: dict[str, Any]):
    """The reference raises KeyError for an unknown template and ValueError for a bad period."""
    try:
        return f(**kw)
    except ValueError as err:
        msg = str(err).removeprefix("sensors: ")
        raise (KeyError(msg) if "sensor_template" in msg else ValueError(msg)) from None


# ---------------------------------------------------------------- internals


@dataclass
class _Segment:
    """A stretch of processing time on one tool (DOWN splits a job into segments)."""

    t0: float
    t1: float
    step_id: str
    elapsed0: float  # processing minutes already done in this job at t0


def _tool_variation(seed: int, tool_id: str, spec: SensorSpec) -> tuple[float, float]:
    rng = tool_rng(seed, tool_id, f"variation:{spec.id}")
    gain = 1.0 + (rng.gauss(0.0, spec.tool_gain_std) if spec.tool_gain_std else 0.0)
    offset = rng.gauss(0.0, spec.tool_offset_std) if spec.tool_offset_std else 0.0
    return gain, offset


def _index(events: Iterable[SimEvent], tools: dict[str, EquipmentType]):
    changes: dict[str, list[tuple[float, str]]] = {}
    failures: dict[str, list[float]] = {}
    segments: dict[str, list[_Segment]] = {}
    job: dict[str, tuple[str, float]] = {}  # tool -> (step_id, elapsed)
    prod_since: dict[str, float] = {}
    horizon = 0.0

    def close(tool: str, t: float) -> None:
        t0 = prod_since.pop(tool, None)
        if t0 is not None and tool in job:
            step_id, elapsed = job[tool]
            if t > t0:
                segments.setdefault(tool, []).append(_Segment(t0, t, step_id, elapsed))
            job[tool] = (step_id, elapsed + (t - t0))

    for e in events:
        horizon = max(horizon, e.t)
        tool = e.tool_id
        if tool not in tools:
            continue
        if e.kind == "tool_state":
            changes.setdefault(tool, []).append((e.t, e.state))
            if e.state == "PROD":
                prod_since[tool] = e.t
            else:
                close(tool, e.t)
                if e.state == "IDLE":
                    job.pop(tool, None)
        elif e.kind == "track_in" and e.step_id:
            if tool not in job:  # first lot of a batch starts the job
                job[tool] = (e.step_id, 0.0)
        elif e.kind == "failure":
            failures.setdefault(tool, []).append(e.t)
    for tool in list(prod_since):
        close(tool, horizon)
    return changes, failures, segments, horizon


def _phase_table(step: Step, recipe: Recipe) -> tuple[list[float], list[RecipePhase]]:
    total = sum(p.duration for p in recipe.phases)
    ends, acc = [], 0.0
    for p in recipe.phases:
        acc += p.duration / total * step.process_time_min
        ends.append(acc)
    return ends, recipe.phases


def _band(spec: SensorSpec, setpoint: float, phase: RecipePhase) -> tuple[float | None, float | None]:
    if spec.id in phase.tolerance:
        tol = phase.tolerance[spec.id]
        return setpoint - tol, setpoint + tol
    ref = spec.level.get("PROD", spec.level.get("IDLE", 0.0))
    lo = setpoint - (ref - spec.low_limit) if spec.low_limit is not None else None
    hi = setpoint + (spec.high_limit - ref) if spec.high_limit is not None else None
    return lo, hi


def _rows(events, tools, period_min, seed, alarms, ctx: Context, start_min, end_min) -> Iterator[dict]:
    if period_min <= 0:
        raise ValueError("period_min must be positive")
    changes, failures, segments, horizon = _index(events, tools)
    end = horizon if end_min is None else min(end_min, horizon)
    settings: dict[str, list[ToolSetting]] = {}
    for s in sorted(ctx.settings, key=lambda s: s.from_h):
        settings.setdefault(s.tool_id, []).append(s)
    phase_tables: dict[str, tuple[list[float], list[RecipePhase]] | None] = {}

    def phases_of(step_id: str):
        if step_id not in phase_tables:
            step = ctx.steps.get(step_id)
            recipe = ctx.recipes.get(step.recipe_id) if step and step.recipe_id else None
            phase_tables[step_id] = _phase_table(step, recipe) if recipe else None
        return phase_tables[step_id]

    for tool_id, eq in sorted(tools.items()):
        tl = changes.get(tool_id, [(0.0, "IDLE")])
        tl_t = [t for t, _ in tl]
        segs = segments.get(tool_id, [])
        seg_t = [s.t0 for s in segs]
        fails = failures.get(tool_id, [])
        hist = settings.get(tool_id, [])
        hist_t = [s.from_h * 60 for s in hist]
        window = eq.degradation_window_h * 60

        for spec in sensors_for(eq):
            step_min = spec.period_min or period_min
            noise = tool_rng(seed, tool_id, f"sensor:{spec.id}")
            base_gain, base_offset = _tool_variation(seed, tool_id, spec)
            y: float | None = None
            prev_t = 0.0
            last_target: float | None = None
            changed_at = -math.inf
            out_of_limits = False
            k = math.ceil(start_min / step_min - 1e-9)
            while (t := k * step_min) <= end:
                k += 1
                i = bisect.bisect_right(tl_t, t) - 1
                state = tl[i][1] if i >= 0 else "IDLE"

                # recipe phase, if the tool is processing a step with a recipe
                recipe_id = phase_name = None
                setpoint = None
                lo, hi = spec.low_limit, spec.high_limit
                j = bisect.bisect_right(seg_t, t) - 1
                if state == "PROD" and j >= 0 and segs[j].t0 <= t < segs[j].t1:
                    seg = segs[j]
                    table = phases_of(seg.step_id)
                    if table:
                        ends, phases = table
                        elapsed = seg.elapsed0 + (t - seg.t0)
                        phase = phases[min(bisect.bisect_right(ends, elapsed), len(phases) - 1)]
                        recipe_id = ctx.steps[seg.step_id].recipe_id
                        phase_name = phase.name
                        if spec.id in phase.setpoints:
                            setpoint = phase.setpoints[spec.id]
                            lo, hi = _band(spec, setpoint, phase)
                target = setpoint if setpoint is not None else spec.level.get(state, spec.level.get("IDLE", 0.0))

                # precursor drift before the next failure
                f = bisect.bisect_left(fails, t)
                mtf = fails[f] - t if f < len(fails) else None
                goal = target
                if mtf is not None and window > 0 and mtf <= window and state in spec.drift_states:
                    goal += spec.drift_to_failure * (1 - mtf / window)

                # first-order response
                if y is None or spec.time_constant_min == 0:
                    y = goal
                else:
                    y += (goal - y) * (1 - math.exp(-(t - prev_t) / spec.time_constant_min))
                prev_t = t
                if target != last_target:
                    last_target, changed_at = target, t
                settled = t - changed_at >= SETTLE_TAUS * spec.time_constant_min

                # this tool's own gain/offset, then its setting history
                gain, offset = base_gain, base_offset
                h = bisect.bisect_right(hist_t, t) - 1
                if h >= 0:
                    gain *= hist[h].gains.get(spec.id, 1.0)
                    offset += hist[h].offsets.get(spec.id, 0.0)
                value = gain * y + offset
                if spec.noise_std:
                    value += noise.gauss(0.0, spec.noise_std)
                value = round(value, 6)

                if alarms is not None and state in spec.drift_states and settled:
                    bad = (lo is not None and value < lo) or (hi is not None and value > hi)
                    if bad and not out_of_limits:
                        alarms.append(
                            SimEvent(t=t, kind="alarm", tool_id=tool_id, sensor_id=spec.id, value=value, state=state)
                        )
                    out_of_limits = bad
                yield {
                    "t": round(t, 3),
                    "tool_id": tool_id,
                    "sensor_id": spec.id,
                    "value": value,
                    "state": state,
                    "recipe_id": recipe_id,
                    "phase": phase_name,
                    "target": round(target, 6),
                    "minutes_to_failure": round(mtf, 3) if mtf is not None else None,
                    "source": "sim",
                }


__all__ = [
    "CSV_FIELDS",
    "TEMPLATES",
    "Context",
    "check",
    "iter_readings",
    "sensor_catalog",
    "sensors_for",
    "tool_equipment",
    "write_csv",
]
