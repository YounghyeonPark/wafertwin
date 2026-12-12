"""wafertwin-amhs (M6): build the OHT network and route on it.

Built-in network: a one-way interbay loop running past the front of every
bay, with one port per bay; ``add_stocker`` puts a stocker on it,
``add_intrabay`` a rail down each bay's aisle with a load port per tool.
``rail_graph`` builds a network from drawn rails and ports. Runs on the
engine (crate ``wafertwin-amhs``).
"""

from __future__ import annotations

import json
from collections.abc import Mapping, Sequence
from dataclasses import asdict, dataclass

from wafertwin.core import AmhsGraph, EquipmentType, Layout, ToolGroup, engine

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


def add_lane_stockers(graph: AmhsGraph, prefix: str = "BUFFER") -> AmhsGraph:
    """The network with a buffer stocker ``{prefix}-{k}`` in the middle of each
    lane that bays hang off, for bay buffers (``Scenario.bay_buffer``). Add
    intrabay rails afterwards."""
    return AmhsGraph.model_validate_json(engine.call(engine.get().add_lane_stockers, engine.js(graph), prefix))


def add_intrabay(
    graph: AmhsGraph,
    layout: Layout,
    tool_groups: Sequence[ToolGroup],
    equipment: Mapping[str, EquipmentType] | None = None,
) -> tuple[AmhsGraph, list[str]]:
    """The network with a two-way rail up the middle of each bay's aisle, from
    the bay's port to its last tool, and a load port ``tool-{id}`` on each
    tool's face towards the aisle; and the network's issues. The simulator
    then carries lots from the bay's port to the tool's load port before a
    job (tool state ``LOAD``) and back after it. Junctions are renamed, so
    add stockers first."""
    e = engine.get()
    text = e.add_intrabay(
        engine.js(graph), engine.js(layout), engine.js(list(tool_groups)), engine.keyed(equipment or {})
    )
    out = json.loads(text)
    return AmhsGraph.model_validate(out["graph"]), out["issues"]


@dataclass
class Rail:
    """A drawn rail: vehicles run from each point to the next (both ways if
    ``two_way``). Points (x, y) in metres."""

    points: list[tuple[float, float]]
    two_way: bool = False


@dataclass
class RailPort:
    """A port to join to the nearest rail: ``port-{bay}`` for a bay, a tool's
    load port (``tool_id`` set) or a stocker (``kind="stocker"``)."""

    id: str
    x_m: float
    y_m: float
    kind: str = "port"
    tool_id: str | None = None


def rail_graph(
    rails: Sequence[Rail],
    ports: Sequence[RailPort],
    id: str = "amhs",
    speed_m_s: float = 3.0,
    vehicles: int = 10,
) -> tuple[AmhsGraph, list[str]]:
    """A network from drawn rails and ports, and its issues (ports without a
    rail or cut off from the first port). Rail points within 5 cm are one
    node; a rail ending on another joins it; each port gets a two-way spur to
    the nearest point of the nearest rail."""
    rails_js = json.dumps([{"points": [list(p) for p in r.points], "two_way": r.two_way} for r in rails])
    ports_js = json.dumps([asdict(p) for p in ports])
    out = json.loads(engine.call(engine.get().rail_graph, rails_js, ports_js, id, speed_m_s, vehicles))
    return AmhsGraph.model_validate(out["graph"]), out["issues"]


def shortest_path_m(graph: AmhsGraph, src: str, dst: str) -> float:
    """Dijkstra on the directed rail graph; ``inf`` if unreachable."""
    return engine.get().shortest_path_m(engine.js(graph), src, dst)


def travel_time_min(graph: AmhsGraph, src_bay: str, dst_bay: str, handling_min: float = 1.0) -> float:
    return engine.get().travel_time_min(engine.js(graph), src_bay, dst_bay, handling_min)


__all__ = [
    "Rail",
    "RailPort",
    "add_intrabay",
    "add_lane_stockers",
    "add_stocker",
    "build_loop",
    "rail_graph",
    "shortest_path_m",
    "travel_time_min",
]
