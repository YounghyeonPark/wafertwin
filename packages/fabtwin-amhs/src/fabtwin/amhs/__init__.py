"""fabtwin-amhs (M6): build the OHT network and route on it.

Built-in network: a one-way interbay loop running past the front of every
bay, with one port per bay. Intrabay rails, stockers and vehicle dispatching
are the next things to add.
"""

from __future__ import annotations

import heapq
import math

from fabtwin.core import AmhsEdge, AmhsGraph, AmhsNode, Layout, engine

FRONT_Y = -2.0
BACK_Y = -4.0


def build_loop(layout: Layout, speed_m_s: float = 3.0, vehicles: int = 10) -> AmhsGraph:
    if e := engine.get():
        return AmhsGraph.model_validate_json(e.build_loop(engine.js(layout), speed_m_s, vehicles))
    return _build_loop(layout, speed_m_s, vehicles)


def _build_loop(layout: Layout, speed_m_s: float, vehicles: int) -> AmhsGraph:
    nodes: list[AmhsNode] = []
    edges: list[AmhsEdge] = []
    bays = sorted(layout.bays, key=lambda b: b.x_m)
    if not bays:
        return AmhsGraph(id=f"amhs-{layout.id}", nodes=[], edges=[])

    front = []
    for b in bays:
        cx = b.x_m + b.width_m / 2
        j = AmhsNode(id=f"j-{b.id}", x_m=cx, y_m=FRONT_Y)
        p = AmhsNode(id=f"port-{b.id}", x_m=cx, y_m=0.0, kind="port")
        nodes += [j, p]
        front.append(j)
        d = abs(FRONT_Y)
        edges += [AmhsEdge(src=j.id, dst=p.id, length_m=d), AmhsEdge(src=p.id, dst=j.id, length_m=d)]

    for a, b in zip(front, front[1:], strict=False):
        edges.append(AmhsEdge(src=a.id, dst=b.id, length_m=_dist(a, b)))

    # return leg closes the loop
    left = AmhsNode(id="j-return-left", x_m=front[0].x_m, y_m=BACK_Y)
    right = AmhsNode(id="j-return-right", x_m=front[-1].x_m, y_m=BACK_Y)
    nodes += [left, right]
    edges += [
        AmhsEdge(src=front[-1].id, dst=right.id, length_m=_dist(front[-1], right)),
        AmhsEdge(src=right.id, dst=left.id, length_m=_dist(right, left)),
        AmhsEdge(src=left.id, dst=front[0].id, length_m=_dist(left, front[0])),
    ]
    return AmhsGraph(id=f"amhs-{layout.id}", nodes=nodes, edges=edges, vehicle_speed_m_s=speed_m_s, vehicles=vehicles)


def shortest_path_m(graph: AmhsGraph, src: str, dst: str) -> float:
    """Dijkstra on the directed rail graph; ``inf`` if unreachable."""
    adj: dict[str, list[tuple[str, float]]] = {}
    for e in graph.edges:
        adj.setdefault(e.src, []).append((e.dst, e.length_m))
    best = {src: 0.0}
    heap = [(0.0, src)]
    while heap:
        d, n = heapq.heappop(heap)
        if n == dst:
            return d
        if d > best.get(n, math.inf):
            continue
        for m, w in adj.get(n, ()):
            nd = d + w
            if nd < best.get(m, math.inf):
                best[m] = nd
                heapq.heappush(heap, (nd, m))
    return math.inf


def travel_time_min(graph: AmhsGraph, src_bay: str, dst_bay: str, handling_min: float = 1.0) -> float:
    if src_bay == dst_bay:
        return handling_min
    d = shortest_path_m(graph, f"port-{src_bay}", f"port-{dst_bay}")
    return handling_min + d / graph.vehicle_speed_m_s / 60.0


def _dist(a: AmhsNode, b: AmhsNode) -> float:
    return round(math.hypot(a.x_m - b.x_m, a.y_m - b.y_m), 3)


__all__ = ["build_loop", "shortest_path_m", "travel_time_min"]
