"""wafertwin-viewer (M8, Python side): export a scene for the web viewer.

Writes ``scene.json`` (bays, tools, rails, tool-state, lot-move and vehicle timelines)
that ``apps/viewer/index.html`` plays back in 3D. Runs on the engine (crate
``wafertwin-viewer``).
"""

from __future__ import annotations

from collections.abc import Iterable
from pathlib import Path

from wafertwin.core import AmhsGraph, EquipmentType, Layout, SimEvent, engine, registry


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
        e = engine.get()
        rails = engine.js(amhs) if amhs else None
        text = engine.call(e.scene, engine.js(layout), engine.events_js(events), engine.keyed(equipment or {}), rails)
        out_dir.mkdir(parents=True, exist_ok=True)
        path = out_dir / "scene.json"
        path.write_text(text, encoding="utf-8")
        return path


registry.register("viewers", WebViewer.name, WebViewer)

__all__ = ["WebViewer"]
