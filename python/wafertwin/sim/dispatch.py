"""Built-in dispatching rules, run by the engine. Python dispatchers registered
as ``wafertwin.dispatchers`` plugins are not supported by the engine yet (ADR 0005)."""

from __future__ import annotations

from collections.abc import Sequence

from wafertwin.core import registry


class Fifo:
    """First in, first out."""

    name = "fifo"

    def pick(self, queue: Sequence[tuple[str, float]], now: float) -> int:
        return 0


class Lifo:
    """Last in, first out: a deliberately poor rule, useful as a baseline."""

    name = "lifo"

    def pick(self, queue: Sequence[tuple[str, float]], now: float) -> int:
        return len(queue) - 1


registry.register("dispatchers", Fifo.name, Fifo)
registry.register("dispatchers", Lifo.name, Lifo)
