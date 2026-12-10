"""fabtwin-layout (M5): place tool groups in bays, export a USD scene.

Built-in solver ``bay-grid``: one bay per tool group (a "job-shop" fab),
bays side by side across the cleanroom, tools in two rows facing the aisle.
Register smarter solvers (optimisation, RL) as ``fabtwin.layout_solvers``.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from typing import Any

from fabtwin.core import Bay, EquipmentType, Layout, Placement, SiteSpec, ToolGroup, engine, registry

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
        equipment = equipment or {}
        bays: list[Bay] = []
        placements: list[Placement] = []
        issues: list[str] = []
        pitch = site.bay_width_m + site.aisle_width_m

        for i, tg in enumerate(tool_groups):
            bay_x = i * pitch
            eq = equipment.get(tg.equipment_type)
            w, d = eq.footprint_m if eq else (2.0, 3.0)
            per_row = math.ceil(tg.count / 2)
            length = per_row * (w + TOOL_GAP_M) + TOOL_GAP_M
            bay = Bay(id=f"bay-{tg.id}", x_m=bay_x, y_m=0.0, width_m=site.bay_width_m, length_m=length)
            bays.append(bay)
            if length > site.cleanroom_length_m:
                issues.append(f"{bay.id}: length {length:.1f} m exceeds cleanroom {site.cleanroom_length_m} m")
            for k in range(tg.count):
                row, col = divmod(k, per_row)
                x = bay_x + (d / 2 if row == 0 else site.bay_width_m - d / 2)
                y = TOOL_GAP_M + col * (w + TOOL_GAP_M) + w / 2
                placements.append(
                    Placement(
                        tool_id=f"{tg.id}-{k + 1:02d}",
                        tool_group=tg.id,
                        bay=bay.id,
                        x_m=round(x, 3),
                        y_m=round(y, 3),
                        rotation_deg=90.0 if row == 0 else 270.0,
                    )
                )
        total_w = len(tool_groups) * pitch
        if total_w > site.cleanroom_width_m:
            issues.append(f"bays need {total_w:.1f} m width, cleanroom has {site.cleanroom_width_m} m")
        return Layout(id=f"layout-{site.id}", site_id=site.id, bays=bays, placements=placements, issues=issues)


registry.register("layout_solvers", BayGridSolver.name, BayGridSolver)


def generate(
    tool_groups: Sequence[ToolGroup],
    site: SiteSpec,
    solver: str = "bay-grid",
    **kw: Any,
) -> Layout:
    """Lay out with a registered solver. The built-in ``bay-grid`` runs on the
    engine when it is installed, which fixes the reference's overlapping rows."""
    impl = registry.get("layout_solvers", solver)
    e = engine.get()
    if e and type(impl) is BayGridSolver and set(kw) <= {"equipment"}:
        eq = engine.by_id(kw.get("equipment") or {})
        if eq is not None:
            groups = engine.js(tool_groups)
            return Layout.model_validate_json(e.generate_layout(groups, engine.js(site), eq, solver))
    return impl.solve(tool_groups, site, **kw)


__all__ = ["BayGridSolver", "export_usda", "generate"]
