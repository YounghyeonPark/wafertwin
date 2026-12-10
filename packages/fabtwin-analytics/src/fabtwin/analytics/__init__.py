"""fabtwin-analytics (M9): KPIs from a SimEvent stream (sim or live)."""

from __future__ import annotations

import json
from collections import defaultdict
from collections.abc import Iterable

from fabtwin.core import SimEvent, engine
from pydantic import BaseModel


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
    """``tool_group_of`` maps tool id -> group; by default the id up to its last ``-``."""
    if e := engine.get():
        mapping = json.dumps(tool_group_of) if tool_group_of else None
        try:
            return Kpis.model_validate_json(e.kpis(engine.events_js(events), mapping))
        except ValueError as err:
            raise KeyError(str(err).removeprefix("analytics: ")) from None
    events = list(events)
    horizon = max((e.t for e in events), default=0.0)
    group = (lambda tid: tool_group_of[tid]) if tool_group_of else (lambda tid: tid.rsplit("-", 1)[0])

    release, ship = {}, {}
    in_state: dict[str, dict[str, float]] = defaultdict(lambda: defaultdict(float))  # group -> state -> min
    current: dict[str, tuple[str, float]] = {}  # tool -> (state, since)
    tools_in = defaultdict(set)
    queued: dict[tuple[str, str], float] = {}
    waits = defaultdict(list)
    failed_at: dict[str, float] = {}
    repairs = defaultdict(list)
    failures = defaultdict(int)
    alarms = defaultdict(int)

    for e in events:
        if e.kind == "lot_release":
            release[e.lot_id] = e.t
        elif e.kind == "lot_ship":
            ship[e.lot_id] = e.t
        elif e.kind == "tool_state":
            g = group(e.tool_id)
            tools_in[g].add(e.tool_id)
            if e.tool_id in current:
                state, since = current[e.tool_id]
                in_state[g][state] += e.t - since
            current[e.tool_id] = (e.state, e.t)
        elif e.kind == "queue":
            queued[(e.lot_id, e.step_id)] = e.t
        elif e.kind == "track_in":
            t0 = queued.pop((e.lot_id, e.step_id), None)
            if t0 is not None:
                waits[group(e.tool_id)].append(e.t - t0)
        elif e.kind == "failure":
            failures[group(e.tool_id)] += 1
            failed_at[e.tool_id] = e.t
        elif e.kind == "repair" and e.tool_id in failed_at:
            repairs[group(e.tool_id)].append(e.t - failed_at.pop(e.tool_id))
        elif e.kind == "alarm":
            alarms[group(e.tool_id)] += 1
    for tid, (state, since) in current.items():  # close the last interval of every tool
        in_state[group(tid)][state] += horizon - since

    def share(g: str, state: str, n: int) -> float:
        return round(in_state[g][state] / (n * horizon), 3) if horizon else 0.0

    cts = [ship[lot] - release[lot] for lot in ship if lot in release]
    groups = [
        GroupKpi(
            tool_group=g,
            tools=len(tools),
            utilization=share(g, "PROD", len(tools)),
            availability=round(1 - share(g, "DOWN", len(tools)), 3),
            failures=failures[g],
            mean_repair_h=round(sum(repairs[g]) / len(repairs[g]) / 60, 2) if repairs[g] else None,
            alarms=alarms[g],
            mean_queue_min=round(sum(waits[g]) / len(waits[g]), 1) if waits[g] else 0.0,
        )
        for g, tools in sorted(tools_in.items())
    ]
    days = horizon / 1440 if horizon else 0
    return Kpis(
        horizon_min=horizon,
        lots_released=len(release),
        lots_shipped=len(ship),
        wip_end=len(release) - len(ship),
        mean_cycle_time_h=round(sum(cts) / len(cts) / 60, 2) if cts else None,
        throughput_lots_per_day=round(len(ship) / days, 2) if days else 0.0,
        groups=groups,
        bottleneck=max(groups, key=lambda k: k.utilization).tool_group if groups else None,
    )


__all__ = ["GroupKpi", "Kpis", "compute"]
