"""wafertwin-equipment (M3): equipment catalog, reliability models and assets."""

from __future__ import annotations

import math
import random
import zlib
from collections.abc import Iterable

from wafertwin.core import EquipmentType


class Catalog:
    def __init__(self, items: Iterable[EquipmentType] = ()) -> None:
        self._items = {e.id: e for e in items}

    def add(self, item: EquipmentType) -> None:
        self._items[item.id] = item

    def __getitem__(self, id_: str) -> EquipmentType:
        return self._items[id_]

    def __contains__(self, id_: str) -> bool:
        return id_ in self._items

    def __iter__(self):
        return iter(self._items.values())


def mean_ttr_h(eq: EquipmentType) -> float | None:
    """Mean repair time in hours over all failures: ``mttr_h``, with
    ``major_failure`` weighted by the share of major ones (with
    ``from_age_h`` that of a tool renewed by repairs alone)."""
    m = eq.major_failure
    if eq.mttr_h is None or m is None:
        return eq.mttr_h
    reach = 1.0
    if m.from_age_h > 0 and eq.mtbf_h:
        k = eq.weibull_shape if eq.failure_dist == "weibull" else 1.0
        reach = math.exp(-((m.from_age_h * math.gamma(1 + 1 / k) / eq.mtbf_h) ** k))
    return eq.mttr_h + m.probability * reach * (m.mttr_h - eq.mttr_h)


def availability(eq: EquipmentType) -> float:
    """Steady-state availability MTBF / (MTBF + mean repair time); 1.0 when unknown."""
    if not eq.mtbf_h or not eq.mttr_h:
        return 1.0
    return eq.mtbf_h / (eq.mtbf_h + mean_ttr_h(eq))


def can_fail(eq: EquipmentType | None) -> bool:
    return bool(eq and eq.mtbf_h and eq.mttr_h)


def tool_rng(seed: int, tool_id: str, stream: str = "") -> random.Random:
    """A reproducible random stream per tool, independent of Python's hash seed."""
    return random.Random(zlib.crc32(f"{seed}:{tool_id}:{stream}".encode()))


def sample_ttf_h(eq: EquipmentType, rng: random.Random) -> float:
    """Time to the next failure in hours, with mean ``mtbf_h``."""
    if eq.failure_dist == "weibull":
        k = eq.weibull_shape
        scale = eq.mtbf_h / math.gamma(1 + 1 / k)
        return rng.weibullvariate(scale, k)
    return rng.expovariate(1 / eq.mtbf_h)


def sample_ttr_h(eq: EquipmentType, rng: random.Random) -> float:
    """Repair time in hours, with mean ``mttr_h``."""
    if eq.repair_dist == "fixed" or eq.repair_cv == 0:
        return eq.mttr_h
    if eq.repair_dist == "exponential":
        return rng.expovariate(1 / eq.mttr_h)
    sigma = math.sqrt(math.log(1 + eq.repair_cv**2))
    mu = math.log(eq.mttr_h) - sigma**2 / 2
    return rng.lognormvariate(mu, sigma)


__all__ = ["Catalog", "availability", "can_fail", "mean_ttr_h", "sample_ttf_h", "sample_ttr_h", "tool_rng"]
