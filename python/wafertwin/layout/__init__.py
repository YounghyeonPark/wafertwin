"""wafertwin-layout (M5): place tool groups in bays, export a USD scene.

Built-in solver ``bay-grid``: one bay per tool group (a "job-shop" fab),
bays side by side across the cleanroom, tools in two rows facing the aisle,
or one row when two rows of the deepest tool do not fit the bay.
``bay-rows``: the same bays in as many rows as the cleanroom's width needs,
ordered by lot flow (``flows=capacity.group_flows(...)``) to shorten the
flow-weighted distance on the AMHS loop (:func:`flow_distance_m`).
``bay-spine``: the rows in pairs facing each other across an aisle (bays with
``faces="north"`` and ``"south"``), each aisle served by a racetrack with
crossovers at every bay column, ordered by lot flow the same way. Both
order by swaps and then simulated annealing (seeded: the same inputs give
the same layout); ``BayRowsSolver(rows=R)`` / ``BaySpineSolver(rows=R)``
fix the number of rows, ``rows="best"`` takes the row count (of those whose
bays fit the cleanroom) with the least flow distance. Register
other solvers (RL, ...) as ``wafertwin.layout_solvers``.
The built-in solvers run on the engine (crate ``wafertwin-layout``).
"""

from __future__ import annotations

import json
from collections.abc import Sequence
from typing import Any, Literal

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
        flows: Sequence[tuple[str, str, float]] = (),
        **_: Any,
    ) -> Layout:
        e = engine.get()
        eq = engine.keyed(equipment or {})
        fl = json.dumps([list(f) for f in flows])
        config = json.dumps(self._config())
        text = engine.call(e.generate_layout, engine.js(tool_groups), engine.js(site), eq, self.name, fl, config)
        return Layout.model_validate_json(text)

    def _config(self) -> dict[str, Any] | None:
        return None


class BayRowsSolver(BayGridSolver):
    name = "bay-rows"

    def __init__(self, rows: int | Literal["fewest", "best"] | None = None) -> None:
        if isinstance(rows, str) and rows not in ("fewest", "best") or isinstance(rows, int) and rows < 1:
            raise ValueError(f"rows must be at least 1, 'fewest' or 'best', not {rows!r}")
        self.rows = rows

    def _config(self) -> dict[str, Any] | None:
        return None if self.rows is None else {"rows": self.rows}


class BaySpineSolver(BayRowsSolver):
    name = "bay-spine"


def flow_distance_m(layout: Layout, flows: Sequence[tuple[str, str, float]]) -> float:
    """Lot-metres a month: each flow times the distance between its groups'
    bay ports on ``amhs.build_loop(layout)``."""
    return engine.get().flow_distance_m(engine.js(layout), json.dumps([list(f) for f in flows]))


registry.register("layout_solvers", BayGridSolver.name, BayGridSolver)
registry.register("layout_solvers", BayRowsSolver.name, BayRowsSolver)
registry.register("layout_solvers", BaySpineSolver.name, BaySpineSolver)


def generate(
    tool_groups: Sequence[ToolGroup],
    site: SiteSpec,
    solver: str = "bay-grid",
    **kw: Any,
) -> Layout:
    return registry.get("layout_solvers", solver).solve(tool_groups, site, **kw)


__all__ = ["BayGridSolver", "BayRowsSolver", "BaySpineSolver", "export_usda", "flow_distance_m", "generate"]
