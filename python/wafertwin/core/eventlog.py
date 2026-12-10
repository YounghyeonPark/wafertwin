"""Events that stay in the engine.

``sim.run`` returns a list of pydantic ``SimEvent``s, which is right for small
runs. A production-scale fab (SMT2020: tens of millions of events) does not
fit that way, so ``sim.run_log`` returns an :class:`EventLog` instead: the
events stay in Rust, and ``analytics.compute``, the ``sensors`` writers and
the viewer take it directly, without a JSON round trip.
"""

from __future__ import annotations

from collections.abc import Iterable, Iterator
from pathlib import Path
from typing import Any, overload

from . import engine
from .models import SimEvent

CHUNK = 100_000


class EventLog:
    """A time-ordered event stream held by the engine. Iterating it yields
    ``SimEvent`` models, converted in chunks."""

    __slots__ = ("_handle",)

    def __init__(self, handle: Any = None) -> None:
        self._handle = engine.get().Events() if handle is None else handle

    @classmethod
    def of(cls, events: Iterable[SimEvent]) -> EventLog:
        """An event log of models (in time order)."""
        return cls(engine.get().Events(engine.events_js(events)))

    @classmethod
    def read_parquet(cls, path: str | Path) -> EventLog:
        """Reads a file written by :meth:`write_parquet` (or ``wafertwin run --format parquet``)."""
        return cls(engine.call(engine.get().Events.from_parquet, str(path)))

    @classmethod
    def read_jsonl(cls, path: str | Path) -> EventLog:
        """Reads an ``events.jsonl`` file."""
        return cls(engine.call(engine.get().Events, Path(path).read_text(encoding="utf-8")))

    @property
    def handle(self) -> Any:
        """The engine's ``Events`` object, accepted wherever the engine takes events."""
        return self._handle

    def __len__(self) -> int:
        return len(self._handle)

    def __iter__(self) -> Iterator[SimEvent]:
        for start in range(0, len(self), CHUNK):
            yield from engine.events_of(self._handle.jsonl(start, start + CHUNK))

    @overload
    def __getitem__(self, i: int) -> SimEvent: ...
    @overload
    def __getitem__(self, i: slice) -> list[SimEvent]: ...
    def __getitem__(self, i: int | slice) -> SimEvent | list[SimEvent]:
        if isinstance(i, slice):
            start, stop, step = i.indices(len(self))
            if step != 1:
                return self[start:stop][::step]
            return engine.events_of(self._handle.jsonl(start, max(start, stop)))
        n = len(self)
        k = i + n if i < 0 else i
        if not 0 <= k < n:
            raise IndexError("event index out of range")
        return engine.events_of(self._handle.jsonl(k, k + 1))[0]

    def __repr__(self) -> str:
        return f"EventLog({len(self)} events)"

    def kinds(self) -> dict[str, int]:
        """Number of events per kind."""
        return dict(self._handle.kinds())

    def to_list(self) -> list[SimEvent]:
        return list(self)

    def write_jsonl(self, path: str | Path) -> int:
        """Writes ``events.jsonl``; returns the number of events."""
        return engine.call(self._handle.to_jsonl, str(path))

    def write_parquet(self, path: str | Path) -> int:
        """Writes a Parquet file (columns as ``SimEvent`` fields); returns the number of events."""
        return engine.call(self._handle.to_parquet, str(path))

    def with_alarms(self, alarms: Iterable[SimEvent]) -> EventLog:
        """A new log with ``alarms`` merged in, after events of the same time."""
        text = "".join(a.model_dump_json(exclude_none=True) + "\n" for a in alarms)
        return EventLog(self._handle.with_alarms(text))

    def until(self, minutes: float) -> EventLog:
        """The events up to ``minutes`` (inclusive), e.g. for a short 3D scene."""
        return EventLog(self._handle.until(minutes))


__all__ = ["EventLog"]
