"""The Rust engine behind the public functions (ADR 0004, 0005).

``wafertwin._engine`` (built by maturin into the ``wafertwin`` distribution) runs the Rust crates; the
public ``wafertwin.*`` functions call it through :func:`get`. Since stage 8c it
is the only implementation: the Python reference lives on in the git tag
``python-reference-final``.

The boundary is JSON text: models as ``model_dump_json(exclude_none=True)``,
lists as JSON arrays, events as a JSON array or JSONL. The engine raises
``ValueError``; :func:`call` turns that into the error type the public
function documents.
"""

from __future__ import annotations

import json
from collections.abc import Callable, Iterable, Mapping
from functools import cache
from types import ModuleType
from typing import Any

from pydantic import BaseModel, TypeAdapter

from .models import SCHEMA_VERSION, SimEvent

_EVENTS = TypeAdapter(list[SimEvent])

INSTALL = "pip install wafertwin (prebuilt wheels), or pip install . in a checkout (needs a Rust toolchain)"


@cache
def get() -> ModuleType:
    """The engine module; ImportError if it is missing or built for another ``SCHEMA_VERSION``."""
    try:
        from wafertwin import _engine  # type: ignore[attr-defined]
    except ImportError as e:
        raise ImportError(f"wafertwin needs its engine, wafertwin._engine: {INSTALL}") from e
    if _engine.SCHEMA_VERSION != SCHEMA_VERSION:
        raise ImportError(
            f"wafertwin._engine is built for schema {_engine.SCHEMA_VERSION}, wafertwin.core has {SCHEMA_VERSION}: "
            f"rebuild it ({INSTALL})"
        )
    return _engine


def call(f: Callable[..., Any], *args: Any, error: type[Exception] = ValueError, **kw: Any) -> Any:
    """Call an engine function; its ``ValueError`` becomes ``error``, without the engine's ``what:`` prefix."""
    try:
        return f(*args, **kw)
    except ValueError as e:
        msg = str(e)
        head, sep, rest = msg.partition(": ")
        raise error(rest if sep and " " not in head else msg) from None


def js(models: BaseModel | Iterable[BaseModel]) -> str:
    """A model, or a list of models, as the engine reads it."""
    if isinstance(models, BaseModel):
        return models.model_dump_json(exclude_none=True)
    return "[" + ",".join(m.model_dump_json(exclude_none=True) for m in models) + "]"


def keyed(models: Mapping[str, BaseModel]) -> str:
    """A dict of models as a JSON array; a model filed under another key than its ``id`` takes the key as id."""
    return js(m if getattr(m, "id", k) == k else m.model_copy(update={"id": k}) for k, m in models.items())


def js_map(models: Mapping[str, BaseModel]) -> str:
    """``{key: model}`` as a JSON object."""
    return "{" + ",".join(f"{json.dumps(k)}:{m.model_dump_json(exclude_none=True)}" for k, m in models.items()) + "}"


def events_js(events: Iterable[SimEvent]) -> Any:
    """Events as the engine takes them: an ``EventLog``'s handle as is, models
    as a JSON array (one bulk dump)."""
    handle = getattr(events, "handle", None)
    if handle is not None and type(handle).__name__ == "Events":
        return handle
    return _EVENTS.dump_json(list(events), exclude_none=True).decode()


def events_of(jsonl: str) -> list[SimEvent]:
    """The engine's JSONL as events (one bulk validation)."""
    return _EVENTS.validate_json("[" + jsonl.rstrip("\n").replace("\n", ",") + "]")


__all__ = ["call", "events_js", "events_of", "get", "js", "js_map", "keyed"]
