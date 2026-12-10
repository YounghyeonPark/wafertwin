"""fabtwin-sim (M7): discrete-event simulation from lot release to ship.

Pure Python, no simulation library: a heap of timed events. Modelled now:
lot release at a steady rate, re-entrant routes, batching with a maximum
wait (``Scenario.max_batch_wait_min``), a pluggable dispatcher, AMHS
transport time, and tool breakdowns. Not yet: setups, PM, hot lots.

Breakdowns follow each equipment type's reliability model (``mtbf_h``,
``mttr_h``, ``failure_dist``, ``repair_dist``) in calendar time. A tool that
fails while processing is preempted: its batch resumes after the repair
(preempt-resume), so no lot is scrapped.

The only output is a list of ``SimEvent``; viewers, analytics and the sensor
model read that, so this engine can be replaced (PySCFabSim, a commercial
engine) freely.
"""

from __future__ import annotations

import heapq
import itertools
from collections.abc import Sequence
from dataclasses import dataclass, field

from fabtwin.amhs import travel_time_min
from fabtwin.capacity import MINUTES_PER_MONTH
from fabtwin.core import (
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
from fabtwin.equipment import can_fail, sample_ttf_h, sample_ttr_h, tool_rng

from .dispatch import Fifo, Lifo  # noqa: F401  (registers built-ins)

START_BAY = "__start__"


@dataclass
class _Lot:
    id: str
    route: Route
    step: int = 0
    bay: str = START_BAY
    released: float = 0.0


@dataclass
class _Group:
    tg: ToolGroup
    bay: str
    tools: list[str]
    free: list[str] = field(default_factory=list)
    queue: list[tuple[str, float]] = field(default_factory=list)


@dataclass
class _Job:
    group: str
    batch: tuple[str, ...]
    end: float


def run(
    products: Sequence[ProductSpec],
    routes: dict[str, Route],
    tool_groups: Sequence[ToolGroup],
    layout: Layout,
    scenario: Scenario,
    amhs: AmhsGraph | None = None,
    equipment: dict[str, EquipmentType] | None = None,
) -> list[SimEvent]:
    equipment = equipment or {}
    e = engine.get()
    builtin = e and all(type(registry.get("dispatchers", tg.dispatch_rule)) in (Fifo, Lifo) for tg in tool_groups)
    if builtin and (rs := engine.by_id(routes)) is not None and (eq := engine.by_id(equipment)) is not None:
        try:
            text = e.simulate(
                engine.js(products), rs, engine.js(tool_groups), engine.js(layout), engine.js(scenario),
                engine.js(amhs) if amhs else None, eq,
            )  # fmt: skip
        except ValueError as err:
            raise KeyError(str(err).removeprefix("simulation: ")) from None
        return engine.events_of(text)
    return _run(products, routes, tool_groups, layout, scenario, amhs, equipment)


def _run(
    products: Sequence[ProductSpec],
    routes: dict[str, Route],
    tool_groups: Sequence[ToolGroup],
    layout: Layout,
    scenario: Scenario,
    amhs: AmhsGraph | None,
    equipment: dict[str, EquipmentType],
) -> list[SimEvent]:
    horizon = scenario.horizon_h * 60
    events: list[SimEvent] = []
    heap: list[tuple[float, int, str, tuple]] = []
    seq = itertools.count()

    def at(t: float, kind: str, *args) -> None:
        heapq.heappush(heap, (t, next(seq), kind, args))

    def emit(**kw) -> None:
        events.append(SimEvent(**kw))

    tools_by_group: dict[str, list[str]] = {}
    bay_by_group: dict[str, str] = {}
    for p in layout.placements:
        tools_by_group.setdefault(p.tool_group, []).append(p.tool_id)
        bay_by_group[p.tool_group] = p.bay
    groups = {
        tg.id: _Group(
            tg=tg,
            bay=bay_by_group.get(tg.id, f"bay-{tg.id}"),
            tools=tools_by_group.get(tg.id, [f"{tg.id}-{k + 1:02d}" for k in range(tg.count)]),
        )
        for tg in tool_groups
    }
    group_of = {tool: g.tg.id for g in groups.values() for tool in g.tools}
    eq_of = {tool: equipment.get(groups[gid].tg.equipment_type) for tool, gid in group_of.items()}

    jobs: dict[str, _Job] = {}  # tool -> running job
    epoch: dict[str, int] = {}  # bumps when a job is preempted; stale "done" events are ignored
    down: set[str] = set()
    rngs = {tool: tool_rng(scenario.seed, tool, "reliability") for tool in group_of}

    for g in groups.values():
        g.free = list(g.tools)
        for tool in g.tools:
            emit(t=0.0, kind="tool_state", tool_id=tool, state="IDLE")
            epoch[tool] = 0
            if scenario.failures and can_fail(eq_of[tool]):
                at(sample_ttf_h(eq_of[tool], rngs[tool]) * 60, "fail", tool)

    lots: dict[str, _Lot] = {}
    for prod in products:
        lots_per_month = prod.wafer_starts_per_month / prod.lot_size
        interval = MINUTES_PER_MONTH / lots_per_month
        n = 0
        t = 0.0
        while t < horizon:
            at(t, "release", prod, n)
            n += 1
            t = n * interval

    def transport(lot: _Lot, now: float) -> None:
        step = lot.route.steps[lot.step]
        g = groups[step.tool_group]
        if scenario.transport_min is not None:
            dt = scenario.transport_min
        elif amhs is not None and lot.bay != START_BAY:
            dt = travel_time_min(amhs, lot.bay, g.bay)
        else:
            dt = 1.0
        emit(t=now, kind="move_start", lot_id=lot.id, location=lot.bay)
        at(now + dt, "arrive", lot.id, step.tool_group)

    def try_start(g: _Group, now: float) -> None:
        dispatcher = registry.get("dispatchers", g.tg.dispatch_rule)
        while g.free and g.queue:
            first = lots[g.queue[0][0]]
            step = first.route.steps[first.step]
            oldest_wait = now - min(t for _, t in g.queue)
            if len(g.queue) < step.batch_size_lots and oldest_wait < scenario.max_batch_wait_min:
                # wait for a fuller batch, but not longer than max_batch_wait_min
                at(now + scenario.max_batch_wait_min - oldest_wait, "batch_timeout", g.tg.id)
                return
            tool = g.free.pop(0)
            batch: list[str] = []
            while g.queue and len(batch) < step.batch_size_lots:
                i = dispatcher.pick(g.queue, now)
                batch.append(g.queue.pop(i)[0])
            emit(t=now, kind="tool_state", tool_id=tool, state="PROD")
            for lid in batch:
                emit(t=now, kind="track_in", lot_id=lid, tool_id=tool, step_id=lots[lid].route.steps[lots[lid].step].id)
            job = _Job(group=g.tg.id, batch=tuple(batch), end=now + step.process_time_min)
            jobs[tool] = job
            at(job.end, "done", tool, epoch[tool])

    while heap:
        now, _, kind, args = heapq.heappop(heap)
        if now > horizon:
            break
        if kind == "release":
            prod, n = args
            lot = _Lot(id=f"{prod.id}-L{n:05d}", route=routes[prod.route_id], released=now)
            lots[lot.id] = lot
            emit(t=now, kind="lot_release", lot_id=lot.id)
            transport(lot, now)
        elif kind == "arrive":
            lid, gid = args
            lot, g = lots[lid], groups[gid]
            lot.bay = g.bay
            emit(t=now, kind="move_end", lot_id=lid, location=g.bay)
            emit(t=now, kind="queue", lot_id=lid, step_id=lot.route.steps[lot.step].id, location=g.bay)
            g.queue.append((lid, now))
            try_start(g, now)
        elif kind == "batch_timeout":
            try_start(groups[args[0]], now)
        elif kind == "done":
            tool, ep = args
            if ep != epoch[tool]:
                continue  # preempted by a failure; a later "done" replaces this one
            job = jobs.pop(tool)
            g = groups[job.group]
            for lid in job.batch:
                lot = lots[lid]
                emit(t=now, kind="track_out", lot_id=lid, tool_id=tool, step_id=lot.route.steps[lot.step].id)
                lot.step += 1
                if lot.step >= len(lot.route.steps):
                    emit(t=now, kind="lot_ship", lot_id=lid)
                else:
                    transport(lot, now)
            g.free.append(tool)
            emit(t=now, kind="tool_state", tool_id=tool, state="IDLE")
            try_start(g, now)
        elif kind == "fail":
            (tool,) = args
            g = groups[group_of[tool]]
            ttr = sample_ttr_h(eq_of[tool], rngs[tool]) * 60
            down.add(tool)
            emit(t=now, kind="failure", tool_id=tool, state="DOWN")
            emit(t=now, kind="tool_state", tool_id=tool, state="DOWN")
            if tool in jobs:  # preempt: remaining process time resumes after repair
                job = jobs[tool]
                epoch[tool] += 1
                job.end = now + ttr + (job.end - now)
                at(job.end, "done", tool, epoch[tool])
            else:
                g.free.remove(tool)
            at(now + ttr, "repair", tool)
        elif kind == "repair":
            (tool,) = args
            g = groups[group_of[tool]]
            down.discard(tool)
            emit(t=now, kind="repair", tool_id=tool)
            if tool in jobs:
                emit(t=now, kind="tool_state", tool_id=tool, state="PROD")
            else:
                emit(t=now, kind="tool_state", tool_id=tool, state="IDLE")
                g.free.append(tool)
                try_start(g, now)
            at(now + sample_ttf_h(eq_of[tool], rngs[tool]) * 60, "fail", tool)
    return events


__all__ = ["run"]
