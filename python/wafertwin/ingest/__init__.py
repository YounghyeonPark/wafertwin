"""wafertwin-ingest (M1): turn customer inputs into canonical objects.

Built-in: ``fabspec-json`` (a single JSON file with product, site, route and
equipment). Add DWG/IFC/drawing-image parsers as ``wafertwin.ingest`` plugins.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from wafertwin.core import EquipmentType, ProductSpec, Recipe, Route, SiteSpec, Step, ToolSetting, registry


@dataclass
class FabInputs:
    products: list[ProductSpec]
    site: SiteSpec
    routes: dict[str, Route]
    equipment: dict[str, EquipmentType]
    recipes: dict[str, Recipe] = field(default_factory=dict)
    tool_settings: list[ToolSetting] = field(default_factory=list)

    @property
    def steps(self) -> dict[str, Step]:
        return {s.id: s for r in self.routes.values() for s in r.steps}


class FabSpecJson:
    name = "fabspec-json"

    def can_read(self, path: Path) -> bool:
        return path.suffix == ".json"

    def read(self, path: Path) -> dict[str, Any]:
        return json.loads(path.read_text(encoding="utf-8"))


registry.register("ingest", FabSpecJson.name, FabSpecJson)


def load(path: str | Path, plugin: str | None = None) -> FabInputs:
    path = Path(path)
    reader = registry.get("ingest", plugin) if plugin else _auto(path)
    raw = reader.read(path)
    return FabInputs(
        products=[ProductSpec.model_validate(p) for p in raw["products"]],
        site=SiteSpec.model_validate(raw["site"]),
        routes={r["id"]: Route.model_validate(r) for r in raw["routes"]},
        equipment={e["id"]: EquipmentType.model_validate(e) for e in raw["equipment"]},
        recipes={r["id"]: Recipe.model_validate(r) for r in raw.get("recipes", [])},
        tool_settings=[ToolSetting.model_validate(t) for t in raw.get("tool_settings", [])],
    )


def _auto(path: Path):
    for name in registry.names("ingest"):
        reader = registry.get("ingest", name)
        if reader.can_read(path):
            return reader
    raise ValueError(f"no ingest plugin can read {path}")


__all__ = ["FabInputs", "FabSpecJson", "load"]
