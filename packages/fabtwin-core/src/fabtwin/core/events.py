"""Minimal in-process event bus and JSONL event log.

Swap ``EventBus`` for a NATS/Kafka adapter in service mode; the interface is
just ``publish`` and ``subscribe``.
"""

from __future__ import annotations

from collections import defaultdict
from collections.abc import Callable, Iterable, Iterator
from pathlib import Path

from .models import SimEvent

Handler = Callable[[SimEvent], None]


class EventBus:
    def __init__(self) -> None:
        self._subs: dict[str, list[Handler]] = defaultdict(list)

    def subscribe(self, kind: str, handler: Handler) -> None:
        """Subscribe to one event kind, or ``"*"`` for all."""
        self._subs[kind].append(handler)

    def publish(self, event: SimEvent) -> None:
        for h in (*self._subs.get(event.kind, ()), *self._subs.get("*", ())):
            h(event)


def write_jsonl(events: Iterable[SimEvent], path: Path) -> int:
    path.parent.mkdir(parents=True, exist_ok=True)
    n = 0
    with path.open("w", encoding="utf-8") as f:
        for ev in events:
            f.write(ev.model_dump_json(exclude_none=True) + "\n")
            n += 1
    return n


def read_jsonl(path: Path) -> Iterator[SimEvent]:
    with path.open(encoding="utf-8") as f:
        for line in f:
            if line.strip():
                yield SimEvent.model_validate_json(line)
