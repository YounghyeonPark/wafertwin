"""wafertwin-sim (M7): discrete-event simulation from lot release to ship.

Runs on the engine (crate ``wafertwin-sim``): a heap of timed events. Modelled
now: lot release at a steady rate, re-entrant routes, batching with a maximum
wait (``Scenario.max_batch_wait_min``), the built-in dispatchers (see
:mod:`wafertwin.sim.dispatch`; due dates from ``ProductSpec.due_flow_factor``)
and dispatchers registered from Python (``wafertwin.core.plugins.Dispatcher``,
called by the engine for each decision), AMHS transport time, and tool
breakdowns, preventive maintenance (``EquipmentType.pm``) and per-lot
sampling (``Step.sampling_probability``). Not yet: setups, hot lots.

Breakdowns follow each equipment type's reliability model (``mtbf_h``,
``mttr_h``, ``failure_dist``, ``repair_dist``) in calendar time. A tool that
fails while processing is preempted: its batch resumes after the repair
(preempt-resume), so no lot is scrapped.

``run`` returns a list of ``SimEvent``; ``run_log`` the same events as an
``EventLog`` that stays in the engine, for large fabs (SMT2020). Viewers,
analytics and the sensor
model read that, so this engine can be replaced (PySCFabSim, a commercial
engine) freely.
"""

from __future__ import annotations

import json
from collections.abc import Sequence

from wafertwin.core import (
    AmhsGraph,
    EquipmentType,
    EventLog,
    Layout,
    ProductSpec,
    Recipe,
    Route,
    Scenario,
    SimEvent,
    ToolGroup,
    engine,
    registry,
)

from .dispatch import BUILT_IN as BUILT_IN_DISPATCHERS


def _python_dispatchers(tool_groups: Sequence[ToolGroup]) -> dict[str, object] | None:
    """The groups' rules registered from Python (built-ins run in Rust)."""
    found = {}
    for tg in tool_groups:
        rule = registry.get("dispatchers", tg.dispatch_rule)
        if not isinstance(rule, BUILT_IN_DISPATCHERS):
            found[tg.dispatch_rule] = rule
    return found or None


BUILT_IN_POLICIES = ("predictive", "predictive-now")
"""Maintenance policies the engine runs (``Scenario.maintenance_policy``, ADR 0007)."""


def _python_policy(scenario: Scenario) -> object | None:
    """The scenario's maintenance policy if it is registered from Python
    (the built-ins run in Rust)."""
    name = scenario.maintenance_policy
    if name and name in registry.names("maintenance_policies"):
        return registry.get("maintenance_policies", name)
    return None


def _simulate(f, products, routes, tool_groups, layout, scenario, amhs, equipment, recipes):
    dispatchers = _python_dispatchers(tool_groups)
    policy = _python_policy(scenario)
    if scenario.vehicle_contention and not (amhs and amhs.vehicles):
        raise ValueError("vehicle contention needs an AMHS graph with at least one vehicle")
    if scenario.rail_blocking and not scenario.vehicle_contention:
        raise ValueError("rail blocking needs vehicle contention")
    return engine.call(
        f,
        engine.js(products),
        engine.keyed(routes),
        engine.js(tool_groups),
        engine.js(layout),
        engine.js(scenario),
        engine.js(amhs) if amhs else None,
        engine.keyed(equipment or {}),
        engine.js(list((recipes or {}).values())),
        dispatchers=dispatchers,
        policy=policy,
        error=KeyError,
    )


def run(
    products: Sequence[ProductSpec],
    routes: dict[str, Route],
    tool_groups: Sequence[ToolGroup],
    layout: Layout,
    scenario: Scenario,
    amhs: AmhsGraph | None = None,
    equipment: dict[str, EquipmentType] | None = None,
    recipes: dict[str, Recipe] | None = None,
) -> list[SimEvent]:
    """Simulate ``scenario``. Raises ``KeyError`` for a route, tool group or
    dispatcher that does not exist. A dispatcher registered from Python runs
    in the engine's loop (one call per decision, so slower than the
    built-ins); so does a maintenance policy registered from Python (one
    call per condition alarm). An exception either raises stops the run as
    ``RuntimeError`` with it as the cause. A recipe with ``time_min`` or ``wafer_time_min``
    times the steps naming it."""
    text = _simulate(engine.get().simulate, products, routes, tool_groups, layout, scenario, amhs, equipment, recipes)
    return engine.events_of(text)


def run_log(
    products: Sequence[ProductSpec],
    routes: dict[str, Route],
    tool_groups: Sequence[ToolGroup],
    layout: Layout,
    scenario: Scenario,
    amhs: AmhsGraph | None = None,
    equipment: dict[str, EquipmentType] | None = None,
    recipes: dict[str, Recipe] | None = None,
) -> EventLog:
    """Like :func:`run`, keeping the events in the engine (see ``EventLog``)."""
    handle = _simulate(
        engine.get().simulate_events, products, routes, tool_groups, layout, scenario, amhs, equipment, recipes
    )
    return EventLog(handle)


def due_allowances(products: Sequence[ProductSpec], routes: dict[str, Route]) -> dict[str, float]:
    """Each product's flow allowance in minutes: a lot released at ``t`` is due
    at ``t + allowance`` (``due_flow_factor`` x raw process time, as the
    simulator computes it). For ``analytics.compute(due_allowance_min=...)``."""
    return json.loads(engine.get().due_allowances(engine.js(products), engine.keyed(routes)))


__all__ = ["BUILT_IN_DISPATCHERS", "BUILT_IN_POLICIES", "due_allowances", "run", "run_log"]
