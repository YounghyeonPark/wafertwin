"""wafertwin-process (M2): routes, steps and route analysis.

Wafer-level process simulation (e.g. ViennaPS) plugs in here later.
"""

from __future__ import annotations

from collections import Counter

from wafertwin.core import Route


def tool_groups_used(route: Route) -> list[str]:
    """Tool groups in order of first use along the route."""
    seen: dict[str, None] = {}
    for s in route.steps:
        seen.setdefault(s.tool_group, None)
    return list(seen)


def reentrancy(route: Route) -> dict[str, int]:
    """How many times each tool group is visited (re-entrant flow)."""
    return dict(Counter(s.tool_group for s in route.steps))


def raw_process_time_min(route: Route) -> float:
    """Expected process time of a lot in minutes: sampled steps count with their probability."""
    return sum(s.expected_min() for s in route.steps)


__all__ = ["raw_process_time_min", "reentrancy", "tool_groups_used"]
