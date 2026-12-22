"""Built-in dispatching rules, run by the engine (crate ``wafertwin-sim``,
module ``dispatch``). Dispatchers registered from Python (``registry.register(
"dispatchers", name, cls)`` or a ``wafertwin.dispatchers`` entry point) run in the
engine too: it calls their ``pick(queue, now)`` with the queue's
``QueueEntry`` objects (``wafertwin.core.plugins.QueueEntry``).

=========  ==========================================================
``fifo``   earliest queue arrival (the default)
``lifo``   latest queue arrival, a deliberately poor baseline
``spt``    shortest process time at this step
``edd``    earliest due date
``cr``     smallest critical ratio, (due - now) / remaining process time
``ls``     least setup time on the tool being loaded
``cqt``    earliest critical queue time deadline, FIFO among the others
``winq``   least work waiting per tool at the next step's tool group
=========  ==========================================================

A lot is due at release + ``ProductSpec.due_flow_factor`` x the route's raw
process time. Ties go to the lot that joined the queue first.

These classes name the engine's rules, which run in Rust. ``Fifo.pick`` and
``Lifo.pick`` also work on a plain ``(lot_id, arrival_t)`` queue; the others'
``pick`` raises ``NotImplementedError`` (write a plugin of your own instead,
see ``examples/minifab/dispatcher.py``).
"""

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


class _EngineOnly:
    name = ""

    def pick(self, queue: Sequence[tuple[str, float]], now: float) -> int:
        raise NotImplementedError(f"dispatcher {self.name!r} runs only in the engine (wafertwin.sim.run)")


class Spt(_EngineOnly):
    """Shortest processing time of the step the lot waits for."""

    name = "spt"


class Edd(_EngineOnly):
    """Earliest due date."""

    name = "edd"


class CriticalRatio(_EngineOnly):
    """Smallest critical ratio: time left to the due date over the process time still ahead."""

    name = "cr"


class LeastSetup(_EngineOnly):
    """Least setup time on the tool being loaded (setup avoidance), FIFO among equals."""

    name = "ls"


class LeastSetupMostLots(_EngineOnly):
    """As ``ls``; when every lot needs a setup, the oldest lot of the setup state most lots wait for."""

    name = "lsm"


class QueueTimeFirst(_EngineOnly):
    """Earliest critical queue time deadline at this step first, FIFO among lots without one."""

    name = "cqt"


class WorkInNextQueue(_EngineOnly):
    """Least work waiting per tool at the next step's tool group (starvation avoidance), FIFO among equals."""

    name = "winq"


BUILT_IN = (Fifo, Lifo, Spt, Edd, CriticalRatio, LeastSetup, LeastSetupMostLots, QueueTimeFirst, WorkInNextQueue)

for _d in BUILT_IN:
    registry.register("dispatchers", _d.name, _d)
