"""The Rust engine behind the public functions (ADR 0005, stage 8b).

``fabtwin._engine`` (wheel ``fabtwin-engine``, ``pip install ./crates/fabtwin-py``)
runs the Rust crates. Public functions call :func:`get` and use the engine when
it returns one; otherwise they run the Python reference. The engine is used
when it is installed, built for this ``SCHEMA_VERSION``, not switched off with
``FABTWIN_ENGINE=0`` (read on every call), and not inside :func:`reference`.

The boundary is JSON text: models as ``model_dump_json(exclude_none=True)``,
lists as JSON arrays, events as a JSON array or JSONL.
"""

from __future__ import annotations

import contextlib
import json
import os
from collections.abc import Iterable, Iterator, Mapping
from functools import cache
from types import ModuleType

from pydantic import BaseModel, TypeAdapter

from .models import SCHEMA_VERSION, SimEvent

_EVENTS = TypeAdapter(list[SimEvent])
_off = 0


@cache
def _load() -> ModuleType | None:
    try:
        from fabtwin import _engine  # type: ignore[attr-defined]
    except ImportError:
        return None
    return _engine if getattr(_engine, "SCHEMA_VERSION", None) == SCHEMA_VERSION else None


def get() -> ModuleType | None:
    """The engine module, or None when the Python reference should run."""
    if _off or os.environ.get("FABTWIN_ENGINE") == "0":
        return None
    return _load()


def installed() -> bool:
    """Whether a matching engine is installed (whether or not it is switched off)."""
    return _load() is not None


@contextlib.contextmanager
def reference() -> Iterator[None]:
    """Run the Python reference inside this block (parity tests, fixtures)."""
    global _off
    _off += 1
    try:
        yield
    finally:
        _off -= 1


def js(models: BaseModel | Iterable[BaseModel]) -> str:
    """A model, or a list of models, as the engine reads it."""
    if isinstance(models, BaseModel):
        return models.model_dump_json(exclude_none=True)
    return "[" + ",".join(m.model_dump_json(exclude_none=True) for m in models) + "]"


def by_id(models: Mapping[str, BaseModel]) -> str | None:
    """A dict of models keyed by their ``id`` as a JSON array, or None when a key is not its model's id."""
    if any(getattr(m, "id", None) != k for k, m in models.items()):
        return None
    return js(models.values())


def js_map(models: Mapping[str, BaseModel]) -> str:
    """``{key: model}`` as a JSON object."""
    return "{" + ",".join(f"{json.dumps(k)}:{m.model_dump_json(exclude_none=True)}" for k, m in models.items()) + "}"


def events_js(events: Iterable[SimEvent]) -> str:
    """Events as a JSON array (one bulk dump)."""
    return _EVENTS.dump_json(list(events), exclude_none=True).decode()


def events_of(jsonl: str) -> list[SimEvent]:
    """The engine's JSONL as events (one bulk validation)."""
    return _EVENTS.validate_json("[" + jsonl.rstrip("\n").replace("\n", ",") + "]")


__all__ = ["by_id", "events_js", "events_of", "get", "installed", "js", "js_map", "reference"]
