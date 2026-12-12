"""wafertwin-amhs (M6): build the OHT network and route on it.

Built-in network: a one-way interbay loop running past the front of every
bay, with one port per bay; ``add_stocker`` puts a stocker on it. Runs on the
engine (crate ``wafertwin-amhs``).
"""

from __future__ import annotations

from wafertwin.core import AmhsGraph, Layout, engine

FRONT_Y = -2.0
BACK_Y = -4.0


def build_loop(layout: Layout, speed_m_s: float = 3.0, vehicles: int = 10) -> AmhsGraph:
    return AmhsGraph.model_validate_json(engine.get().build_loop(engine.js(layout), speed_m_s, vehicles))


def add_stocker(graph: AmhsGraph, name: str, x_m: float) -> AmhsGraph:
    """The loop with a stocker ``name`` at ``x_m`` on its front leg (port
    ``port-{name}``); before the first bay or past the last the loop grows to
    reach it. The simulator releases and ships lots at the first stocker.
    ``ValueError`` for a graph not from ``build_loop`` or a taken name."""
    return AmhsGraph.model_validate_json(engine.call(engine.get().add_stocker, engine.js(graph), name, x_m))


def shortest_path_m(graph: AmhsGraph, src: str, dst: str) -> float:
    """Dijkstra on the directed rail graph; ``inf`` if unreachable."""
    return engine.get().shortest_path_m(engine.js(graph), src, dst)


def travel_time_min(graph: AmhsGraph, src_bay: str, dst_bay: str, handling_min: float = 1.0) -> float:
    return engine.get().travel_time_min(engine.js(graph), src_bay, dst_bay, handling_min)


__all__ = ["add_stocker", "build_loop", "shortest_path_m", "travel_time_min"]
