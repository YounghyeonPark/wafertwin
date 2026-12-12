"""Plugin protocols and registry.

Third-party packages register implementations through Python entry points::

    [project.entry-points."wafertwin.layout_solvers"]
    my_solver = "my_pkg.solver:MySolver"

and wafertwin finds them with ``registry.get("layout_solvers", "my_solver")``.
"""

from __future__ import annotations

from collections.abc import Iterable, Sequence
from importlib.metadata import entry_points
from pathlib import Path
from typing import Any, Protocol, runtime_checkable

from .models import Layout, ProductSpec, Route, SimEvent, SiteSpec, ToolGroup


@runtime_checkable
class IngestPlugin(Protocol):
    """Turns a source document into canonical objects."""

    name: str

    def can_read(self, path: Path) -> bool: ...

    def read(self, path: Path) -> dict[str, Any]: ...


@runtime_checkable
class LayoutSolver(Protocol):
    name: str

    def solve(self, tool_groups: Sequence[ToolGroup], site: SiteSpec, **kw: Any) -> Layout: ...


@runtime_checkable
class Dispatcher(Protocol):
    """Picks the next lot from a queue. ``queue`` holds (lot_id, arrival_t)."""

    name: str

    def pick(self, queue: Sequence[tuple[str, float]], now: float) -> int: ...


@runtime_checkable
class MaintenancePolicy(Protocol):
    """Answers a condition alarm (ADR 0007): ``"ignore"``, ``"after_job"`` or
    ``"now"``. ``alarm`` holds ``tool_id``, ``tool_group``, ``state``,
    ``queue_lots`` and ``now``. The engine runs only its built-ins
    (``predictive``, ``predictive-now``) so far."""

    name: str

    def on_alarm(self, alarm: dict[str, Any]) -> str: ...


@runtime_checkable
class ViewerBackend(Protocol):
    name: str

    def export(self, layout: Layout, events: Iterable[SimEvent], out_dir: Path) -> Path: ...


@runtime_checkable
class LiveSource(Protocol):
    """Streams events from a real fab (MES, SECS/GEM, OPC UA)."""

    name: str

    def stream(self) -> Iterable[SimEvent]: ...


GROUPS = ("ingest", "layout_solvers", "dispatchers", "maintenance_policies", "viewers", "live_sources")


class Registry:
    def __init__(self) -> None:
        self._items: dict[str, dict[str, Any]] = {g: {} for g in GROUPS}
        self._loaded = False

    def register(self, group: str, name: str, obj: Any) -> None:
        if group not in self._items:
            raise KeyError(f"unknown plugin group {group!r}; expected one of {GROUPS}")
        self._items[group][name] = obj

    def _load_entry_points(self) -> None:
        if self._loaded:
            return
        for group in GROUPS:
            for ep in entry_points(group=f"wafertwin.{group}"):
                self._items[group].setdefault(ep.name, ep.load())
        self._loaded = True

    def get(self, group: str, name: str) -> Any:
        self._load_entry_points()
        try:
            item = self._items[group][name]
        except KeyError as e:
            raise KeyError(f"no {group} plugin named {name!r}; have {self.names(group)}") from e
        return item() if isinstance(item, type) else item

    def names(self, group: str) -> list[str]:
        self._load_entry_points()
        return sorted(self._items[group])


registry = Registry()

__all__ = [
    "Dispatcher",
    "IngestPlugin",
    "LayoutSolver",
    "LiveSource",
    "MaintenancePolicy",
    "Registry",
    "ViewerBackend",
    "registry",
    "ProductSpec",
    "Route",
]
