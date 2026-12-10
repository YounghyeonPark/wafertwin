"""wafertwin-connect (M10): bring real fab data in as SimEvents.

Built-in: ``replay`` re-plays a JSONL event log marked as live, which is
handy for testing viewers and analytics. MES, SECS/GEM and OPC UA adapters
belong here as ``wafertwin.live_sources`` plugins.
"""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

from wafertwin.core import SimEvent, read_jsonl, registry


class ReplaySource:
    name = "replay"

    def __init__(self, path: str | Path | None = None) -> None:
        self.path = Path(path) if path else None

    def stream(self) -> Iterator[SimEvent]:
        if self.path is None:
            raise ValueError("ReplaySource needs a path to a JSONL event log")
        for ev in read_jsonl(self.path):
            yield ev.model_copy(update={"source": "live"})


registry.register("live_sources", ReplaySource.name, ReplaySource)

__all__ = ["ReplaySource"]
