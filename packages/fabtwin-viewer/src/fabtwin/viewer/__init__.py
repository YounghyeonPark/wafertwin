"""fabtwin-viewer (M8, Python side): export a scene for the web viewer.

Writes ``scene.json`` (bays, tools, rails, tool-state and lot-move timelines)
that ``apps/viewer/index.html`` plays back in 3D.
"""

from __future__ import annotations

import json
from collections.abc import Iterable
from pathlib import Path

from fabtwin.core import AmhsGraph, EquipmentType, Layout, SimEvent, engine, registry


class WebViewer:
    name = "web"

    def export(
        self,
        layout: Layout,
        events: Iterable[SimEvent],
        out_dir: Path,
        equipment: dict[str, EquipmentType] | None = None,
        amhs: AmhsGraph | None = None,
    ) -> Path:
        equipment = equipment or {}
        e = engine.get()
        if e and (eq := engine.by_id(equipment)) is not None:
            rails = engine.js(amhs) if amhs else None
            text = e.scene(engine.js(layout), engine.events_js(events), eq, rails)
            out_dir.mkdir(parents=True, exist_ok=True)
            path = out_dir / "scene.json"
            path.write_text(text, encoding="utf-8")
            return path
        bay_center = {b.id: (b.x_m + b.width_m / 2, 0.0) for b in layout.bays}
        tools = []
        for p in layout.placements:
            eq = equipment.get(p.tool_group)
            w, d = eq.footprint_m if eq else (2.0, 3.0)
            tools.append(
                {
                    "id": p.tool_id,
                    "group": p.tool_group,
                    "x": p.x_m,
                    "y": p.y_m,
                    "w": d,
                    "d": w,
                    "h": eq.height_m if eq else 2.5,
                }
            )
        states, moves = [], []
        open_moves: dict[str, tuple[float, str]] = {}
        for e in events:
            if e.kind == "tool_state":
                states.append([round(e.t, 2), e.tool_id, e.state])
            elif e.kind == "move_start":
                open_moves[e.lot_id] = (e.t, e.location)
            elif e.kind == "move_end" and e.lot_id in open_moves:
                t0, src = open_moves.pop(e.lot_id)
                a = bay_center.get(src)
                b = bay_center.get(e.location)
                if a and b:
                    moves.append([round(t0, 2), round(e.t, 2), *a, *b])
        rails = []
        if amhs:
            pts = {n.id: (n.x_m, n.y_m) for n in amhs.nodes}
            rails = [[*pts[e.src], *pts[e.dst]] for e in amhs.edges]
        scene = {
            "bays": [b.model_dump() for b in layout.bays],
            "tools": tools,
            "rails": rails,
            "states": states,
            "moves": moves,
        }
        out_dir.mkdir(parents=True, exist_ok=True)
        path = out_dir / "scene.json"
        path.write_text(json.dumps(scene, separators=(",", ":")), encoding="utf-8")
        return path


registry.register("viewers", WebViewer.name, WebViewer)

__all__ = ["WebViewer"]
