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


class QueueEntry(Protocol):
    """A lot waiting in a tool group's queue (the engine's
    ``wafertwin._engine.QueueEntry``). Times in minutes since the scenario's
    start. ``entry[0]`` and ``entry[1]`` (and ``lot_id, t = entry``) give
    ``(lot_id, arrival_t)``, the queue items of the first protocol."""

    lot_id: str
    arrival_t: float
    """When it joined the queue."""
    release_t: float
    due_t: float
    """Release + the product's ``due_flow_factor`` x raw process time."""
    step_process_min: float
    """Process time of the step it waits for (per batch)."""
    remaining_process_min: float
    """Of this and all later steps."""
    priority: int
    """The product's; the queue holds only lots of the top rank."""
    setup_min: float
    """Setup on the tool being loaded (0 in groups without setups)."""
    queue_deadline_t: float
    """End of the critical queue time ending at this step (inf: none)."""
    next_work_min: float
    """Work per tool waiting at the next step's group; only when the
    dispatcher has ``needs_next_work = True`` (else 0)."""

    def __getitem__(self, i: int) -> str | float: ...
    def __len__(self) -> int: ...


@runtime_checkable
class Dispatcher(Protocol):
    """Picks the next lot from a queue: returns an index into ``queue``
    (never empty). The engine calls ``pick`` once per dispatch decision
    (``wafertwin.sim.run``); an exception stops the run with a
    ``RuntimeError`` caused by it. An optional ``needs_next_work = True``
    fills ``QueueEntry.next_work_min``."""

    name: str

    def pick(self, queue: Sequence[QueueEntry], now: float) -> int: ...


@runtime_checkable
class MaintenancePolicy(Protocol):
    """Answers a condition alarm (ADR 0007): ``"ignore"``, ``"after_job"``,
    ``"now"``, ``"with_pm"`` (maintain in the next PM) or ``("defer",
    minutes)`` (ask again then). ``alarm`` holds ``tool_id``, ``tool_group``,
    ``state`` (``IDLE``, ``PROD``, ``SETUP``, ``LOAD`` or ``PM``),
    ``queue_lots``, ``now`` (minutes), ``tools`` and ``tools_up`` (the
    group's), ``pm_in_min`` (to the next time-based PM, 0 when due, ``None``
    without one), ``lead_h`` and ``alarm_age_min``. The engine calls a policy
    registered from Python for each alarm (built-ins in Rust: ``predictive``,
    ``predictive-now``, ``predictive-pm``, ``predictive-defer``); an exception
    or another answer stops the run with a ``RuntimeError``."""

    name: str

    def on_alarm(self, alarm: dict[str, Any]) -> str | tuple[str, float]: ...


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
    "QueueEntry",
    "Registry",
    "ViewerBackend",
    "registry",
    "ProductSpec",
    "Route",
]
