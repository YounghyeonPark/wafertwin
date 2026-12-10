"""wafertwin-layout (M5): place tool groups in bays, export a USD scene.

Built-in solver ``bay-grid``: one bay per tool group (a "job-shop" fab),
bays side by side across the cleanroom, tools in two rows facing the aisle,
or one row when two rows of the deepest tool do not fit the bay. Register
smarter solvers (optimisation, RL) as ``wafertwin.layout_solvers``.
The built-in solver runs on the engine (crate ``wafertwin-layout``).
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import Any

from wafertwin.core import EquipmentType, Layout, SiteSpec, ToolGroup, engine, registry

from .usd import export_usda

TOOL_GAP_M = 1.0


class BayGridSolver:
    name = "bay-grid"

    def solve(
        self,
        tool_groups: Sequence[ToolGroup],
        site: SiteSpec,
        equipment: dict[str, EquipmentType] | None = None,
        **_: Any,
    ) -> Layout:
        e = engine.get()
        eq = engine.keyed(equipment or {})
        text = engine.call(e.generate_layout, engine.js(tool_groups), engine.js(site), eq, self.name)
        return Layout.model_validate_json(text)


registry.register("layout_solvers", BayGridSolver.name, BayGridSolver)


def generate(
    tool_groups: Sequence[ToolGroup],
    site: SiteSpec,
    solver: str = "bay-grid",
    **kw: Any,
) -> Layout:
    return registry.get("layout_solvers", solver).solve(tool_groups, site, **kw)


__all__ = ["BayGridSolver", "export_usda", "generate"]
