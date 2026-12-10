"""Lets pytest import the Python API from source (python/) without installing it.

The engine, wafertwin._engine, must be built: ``uv sync`` or ``pip install .``
(maturin). Both put it into the ``wafertwin`` namespace next to the sources.
"""

import sys
from pathlib import Path

src = str(Path(__file__).parent / "python")
if src not in sys.path:
    sys.path.insert(0, src)
