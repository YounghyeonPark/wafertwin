"""wafertwin-ingest (M1): turn customer inputs into canonical objects.

Built-in readers:

- ``fabspec-json``: a single JSON file with products, site, routes and
  equipment, optionally recipes, tool settings and fixed tool groups.
- ``smt2020-xlsx``: a workbook of the SMT2020 semiconductor manufacturing
  testbed (Kopp et al., 2020), converted by the engine (crate
  ``wafertwin-ingest``, module ``smt2020``). It fixes the tool counts
  (``FabInputs.tool_groups``), so use those instead of ``capacity.plan``.
  :func:`read_smt2020` also returns notes on what is not modelled yet.

:func:`synthetic_fab` generates fab specs of any size (engine module
``synthetic``), for studies the mini fab is too small for.

Floor plans: :mod:`wafertwin.ingest.floorplan` reads tools, bays and the
cleanroom from an image (``image`` extra: NumPy, OpenCV),
:mod:`wafertwin.ingest.cad` from a DXF drawing and
:mod:`wafertwin.ingest.ifc` from an IFC (BIM) model (``cad`` extra: ezdxf,
ifcopenshell), :mod:`wafertwin.ingest.scan` from a scanned line drawing
(tags by OCR, ``ocr`` extra). :mod:`wafertwin.ingest.overlay` draws what was
read over the image, for checking by eye.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from wafertwin.core import (
    EquipmentType,
    ProductSpec,
    Recipe,
    Route,
    SiteSpec,
    Step,
    ToolGroup,
    ToolSetting,
    engine,
    registry,
)


@dataclass
class FabInputs:
    products: list[ProductSpec]
    site: SiteSpec
    routes: dict[str, Route]
    equipment: dict[str, EquipmentType]
    recipes: dict[str, Recipe] = field(default_factory=dict)
    tool_settings: list[ToolSetting] = field(default_factory=list)
    #: Fixed tool counts (e.g. from SMT2020); empty when ``capacity.plan`` decides them.
    tool_groups: list[ToolGroup] = field(default_factory=list)

    @property
    def steps(self) -> dict[str, Step]:
        return {s.id: s for r in self.routes.values() for s in r.steps}


class FabSpecJson:
    name = "fabspec-json"

    def can_read(self, path: Path) -> bool:
        return path.suffix == ".json"

    def read(self, path: Path) -> dict[str, Any]:
        return json.loads(path.read_text(encoding="utf-8"))


def read_smt2020(path: str | Path) -> tuple[dict[str, Any], list[str]]:
    """An SMT2020 workbook as a fab spec document, and notes on what it has
    that wafertwin does not model yet (PM, setups, rework, priorities, ...)."""
    raw = json.loads(engine.call(engine.get().read_smt2020, str(path)))
    return raw, raw.pop("notes", [])


def synthetic_fab(
    tool_types: int = 30,
    layers: int = 20,
    products: int = 3,
    wafer_starts_per_month: float = 40000.0,
    lot_size: int = 25,
    seed: int = 0,
    target_utilization: float = 0.85,
    rows: int = 1,
) -> dict[str, Any]:
    """A synthetic fab spec document of any size (``wafertwin generate``):
    ``tool_types`` tool groups (at least 9) in nine process families,
    ``products`` routes of ``layers`` mask layers, process times drawn from
    ``seed``, a cleanroom sized for the capacity plan at ``target_utilization``
    in ``rows`` rows of bays (more than one: lay it out with ``bay-rows``).
    Save it as JSON and :func:`load` it, or pass it to ``FabInputs``-building code."""
    return json.loads(
        engine.call(
            engine.get().synthetic_fab,
            tool_types,
            layers,
            products,
            wafer_starts_per_month,
            lot_size,
            seed,
            target_utilization,
            rows,
        )
    )


class Smt2020Xlsx:
    name = "smt2020-xlsx"

    def can_read(self, path: Path) -> bool:
        return path.suffix.lower() == ".xlsx"

    def read(self, path: Path) -> dict[str, Any]:
        return read_smt2020(path)[0]


registry.register("ingest", FabSpecJson.name, FabSpecJson)
registry.register("ingest", Smt2020Xlsx.name, Smt2020Xlsx)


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
        tool_groups=[ToolGroup.model_validate(g) for g in raw.get("tool_groups", [])],
    )


def _auto(path: Path):
    for name in registry.names("ingest"):
        reader = registry.get("ingest", name)
        if reader.can_read(path):
            return reader
    raise ValueError(f"no ingest plugin can read {path}")


__all__ = ["FabInputs", "FabSpecJson", "Smt2020Xlsx", "load", "read_smt2020"]
