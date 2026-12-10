"""Lets pytest import every package from source without installing them.

With ``uv sync`` the packages are installed in editable mode and this is a no-op.
"""

import sys
from pathlib import Path

for src in sorted(Path(__file__).parent.glob("packages/*/src")):
    if str(src) not in sys.path:
        sys.path.insert(0, str(src))
