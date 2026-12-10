"""wafertwin-sim (M7): discrete-event simulation from lot release to ship.

Runs on the engine (crate ``wafertwin-sim``): a heap of timed events. Modelled
now: lot release at a steady rate, re-entrant routes, batching with a maximum
wait (``Scenario.max_batch_wait_min``), the built-in dispatchers ``fifo``,
``lifo``, ``spt``, ``edd`` and ``cr`` (see :mod:`wafertwin.sim.dispatch`; due
dates from ``ProductSpec.due_flow_factor``), AMHS transport time, and tool
breakdowns. Not yet: setups, PM, hot lots.

Breakdowns follow each equipment type's reliability model (``mtbf_h``,
``mttr_h``, ``failure_dist``, ``repair_dist``) in calendar time. A tool that
fails while processing is preempted: its batch resumes after the repair
(preempt-resume), so no lot is scrapped.

The only output is a list of ``SimEvent``; viewers, analytics and the sensor
model read that, so this engine can be replaced (PySCFabSim, a commercial
engine) freely.
"""

from __future__ import annotations

from collections.abc import Sequence

from wafertwin.core import (
    AmhsGraph,
    EquipmentType,
    Layout,
    ProductSpec,
    Route,
    Scenario,
    SimEvent,
    ToolGroup,
    engine,
    registry,
)

from .dispatch import BUILT_IN as BUILT_IN_DISPATCHERS


def run(
    products: Sequence[ProductSpec],
    routes: dict[str, Route],
    tool_groups: Sequence[ToolGroup],
    layout: Layout,
    scenario: Scenario,
    amhs: AmhsGraph | None = None,
    equipment: dict[str, EquipmentType] | None = None,
) -> list[SimEvent]:
    """Simulate ``scenario``. Raises ``KeyError`` for a route, tool group or
    dispatcher that does not exist, and ``NotImplementedError`` for a
    dispatcher registered from Python (the engine runs only its built-ins)."""
    for tg in tool_groups:
        rule = registry.get("dispatchers", tg.dispatch_rule)
        if not isinstance(rule, BUILT_IN_DISPATCHERS):
            raise NotImplementedError(
                f"tool group {tg.id}: dispatcher {tg.dispatch_rule!r} is a Python plugin; "
                f"the engine runs only {[d.name for d in BUILT_IN_DISPATCHERS]} (ADR 0005)"
            )
    e = engine.get()
    text = engine.call(
        e.simulate,
        engine.js(products),
        engine.keyed(routes),
        engine.js(tool_groups),
        engine.js(layout),
        engine.js(scenario),
        engine.js(amhs) if amhs else None,
        engine.keyed(equipment or {}),
        error=KeyError,
    )
    return engine.events_of(text)


__all__ = ["BUILT_IN_DISPATCHERS", "run"]
