"""A dispatching rule written in Python, run by the engine.

uv run python examples/minifab/dispatcher.py

Registers ``least-slack`` (slack = due date - now - process time still ahead)
and runs the mini fab for 10 days with tight due dates (1.3 x the raw process
time), next to the built-in ``fifo`` and ``edd``. The engine calls
``LeastSlack.pick`` once per dispatch decision with the queue's
``QueueEntry`` objects (``wafertwin.core.plugins.QueueEntry``).
"""

from __future__ import annotations

import sys
import time
from pathlib import Path

HERE = Path(__file__).parent
sys.path.insert(0, str(HERE.parents[1] / "python"))  # run from source; the engine must be built (pip install .)

from wafertwin import amhs, analytics, capacity, ingest, layout, sim  # noqa: E402
from wafertwin.core import Scenario, registry  # noqa: E402


class LeastSlack:
    """Least slack first: the lot with the least time to spare before its due
    date once the rest of its route is processed; the earliest in the queue
    among equals."""

    name = "least-slack"

    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].due_t - now - queue[i].remaining_process_min)


def main(horizon_h: float = 24 * 10) -> dict[str, analytics.Kpis]:
    registry.register("dispatchers", LeastSlack.name, LeastSlack)
    fab = ingest.load(HERE / "fabspec.json")
    products = [p.model_copy(update={"due_flow_factor": 1.3}) for p in fab.products]
    groups = capacity.plan(products, fab.routes, fab.equipment, target_utilization=0.85)
    line = layout.generate(groups, fab.site, equipment=fab.equipment)
    rails = amhs.build_loop(line)
    tool_group = {p.tool_id: p.tool_group for p in line.placements}
    allowances = sim.due_allowances(products, fab.routes)
    result = {}
    for rule in ("fifo", "edd", LeastSlack.name):
        tgs = [g.model_copy(update={"dispatch_rule": rule}) for g in groups]
        start = time.perf_counter()
        events = sim.run(products, fab.routes, tgs, line, Scenario(id=rule, horizon_h=horizon_h), rails, fab.equipment)
        seconds = time.perf_counter() - start
        kpis = analytics.compute(events, tool_group, due_allowance_min=allowances)
        d = kpis.delivery
        print(
            f"{rule:12} shipped {kpis.lots_shipped}, CT {kpis.mean_cycle_time_h} h, on time {d.on_time_share}, "
            f"max lateness {d.max_lateness_h} h ({seconds:.2f} s)"
        )
        result[rule] = kpis
    return result


if __name__ == "__main__":
    main()
