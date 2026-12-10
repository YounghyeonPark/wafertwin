"""Common ids: ``fab://<type>/<id>@<version>``.

The same id links a logical object, its USD prim and its AAS asset.
"""

from __future__ import annotations

import re

_SAFE = re.compile(r"[^A-Za-z0-9_]")


def fab_uri(kind: str, id_: str, version: str | None = None) -> str:
    uri = f"fab://{kind}/{id_}"
    return f"{uri}@{version}" if version else uri


def usd_name(id_: str) -> str:
    """A valid USD prim name for an id (letters, digits, underscore; no leading digit)."""
    name = _SAFE.sub("_", id_)
    return f"_{name}" if name[:1].isdigit() else name
