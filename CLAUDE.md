# CLAUDE.md — fabtwin

Context for Claude Code. This repo was scaffolded in a claude.ai chat on
2026-12-08/09; this file carries that conversation's decisions forward.

## What this is

An open-source 3D digital twin of a semiconductor fab, built from scratch:
customer requirements + design drawings → generated production line →
release-to-ship simulation → sensor data → 3D view. Status 0.x, pre-alpha;
everything runs end to end on a synthetic fab (`examples/minifab`).

The owner has a PhD in EE (image processing). Drawing/image recognition for
ingest (M1) is a deliberate differentiator for later.

## Architecture (modules talk only through fabtwin-core)

Python reference in `packages/`; Rust port in `crates/` (ADR 0004). All
modules are ported. Bindings (ADR 0005): stages 8a and 8b are done.
`crates/fabtwin-py` builds the wheel `fabtwin-engine` with module
`fabtwin._engine` (JSON in and out). The public `fabtwin.*` functions (plan,
layout, USD, AMHS loop, sim, sensors, KPIs, scene) delegate to it through
`fabtwin.core.engine` when it is installed. `FABTWIN_ENGINE=0` or
`with fabtwin.core.engine.reference():` runs the Python reference instead.
`tests/test_engine.py` checks one against the other. 8c (remove the
`packages/` implementations) is open: it needs the git/CI decisions. Crates:
fabtwin-core, fabtwin-ingest (loads the minifab spec like Python),
fabtwin-connect (`replay`), fabtwin-equipment, fabtwin-process, fabtwin-capacity,
fabtwin-amhs, fabtwin-sim (event streams identical to Python on 8 scenarios),
fabtwin-sensors (CSV bytes and alarms identical on 6 runs),
fabtwin-analytics (kpis.json text identical on 13 cases),
fabtwin-layout (`.usda` text identical on 6 cases; layouts identical except
the overlap fix below), fabtwin-viewer (scene.json bytes identical on 4 runs),
plus fabtwin-numeric (Rust only: CPython-exact MT19937 random, `math.gamma`,
`round`, `sum`, `zlib.crc32`, `repr(float)`, `json.dumps` via `py_json`) and
fabtwin-cli (binary `fabtwin`: `run`, the Rust `run.py`; `schema`, which writes `spec/schemas/`). Given Python's layout
(`--layout`), `fabtwin run` writes all 9 example outputs identical to run.py's
(line ends aside; test `crates/fabtwin-cli/tests/e2e.rs`) in ~0.7 s vs ~2.7 s.

| Package | Module | Role |
| --- | --- | --- |
| fabtwin-core | M0 | Pydantic canonical schema (`SCHEMA_VERSION` semver), `fab://` ids, plugin registry (entry points), event bus, JSONL |
| fabtwin-ingest | M1 | `fabspec-json` → `FabInputs` (products, site, routes, equipment, recipes, tool_settings) |
| fabtwin-process | M2 | route analysis |
| fabtwin-equipment | M3 | catalog, reliability sampling (exp/Weibull TTF, lognormal TTR), per-tool RNG |
| fabtwin-sensors | M3 | sensor templates, synthesis from events: recipe phases, tool offsets/gains, setting history, first-order dynamics, precursor drift, alarms, RUL labels |
| fabtwin-capacity | M4 | static capacity → tool counts |
| fabtwin-layout | M5 | `bay-grid` solver, `.usda` export (tools, rails, sensor prims) |
| fabtwin-amhs | M6 | interbay OHT loop, shortest-path travel time |
| fabtwin-sim | M7 | heap DES: batching w/ max wait, dispatchers, AMHS transport, breakdowns (preempt-resume) |
| fabtwin-analytics | M9 | KPIs: cycle time, throughput, utilization, availability, failures, MTTR, alarms |
| fabtwin-connect | M10 | live sources (only `replay` so far) |
| fabtwin-viewer | M8 | `scene.json` export for `apps/viewer/index.html` (Three.js from CDN) |

Key decisions (see `docs/adr/`):
- 0001: one canonical model; geometry = OpenUSD, assets = AAS, linked by id.
- 0002: sensor data is synthesised from the SimEvent stream after simulation;
  the simulator knows nothing about sensors.
- 0003: recipes (phased setpoints) and per-tool settings shape sensor values.
- 0004 (proposed): Rust is the main language (Cargo workspace `crates/`,
  serde types → JSON Schema, Parquet output); Python survives as PyO3
  bindings and for M1 image ingest. The Python `packages/` are a frozen
  reference until each crate matches its KPIs; then they are removed.
- 0005: bindings in stages: private `fabtwin._engine` next to the reference
  (8a), public `fabtwin.*` delegating to it with unchanged signatures (8b),
  then removal of the Python implementations behind four gates (8c), after
  which libm moves to the pure-Rust `libm` crate for platform-identical bits.

## Rules

- Migration (ADR 0004): the Python `packages/` are frozen. New work and bug
  fixes go into `crates/`. A crate is done when its module's tests are ported
  and its outputs equal the Python reference exactly (parity tests).
- Rust crates: depend only on `fabtwin-core` and what their `Cargo.toml`
  lists; plugins are traits in `fabtwin_core::plugins`, registered through
  each crate's `register(&mut Registry)`. Parse external JSON with
  `fabtwin_core::from_json`/`from_value` (rejects unknown fields, checks
  constraints). Keep serde_json's `float_roundtrip` feature.
- Port numerics literally: use `fabtwin_numeric` for random draws, gamma,
  `round` and `sum`, and keep Python's order of operations (`x ** 2` is
  `powf(2.0)`, not `x * x`). Otherwise parity breaks in the last bit.
- On Windows build Rust with the MSVC toolchain (`rustup override set
  stable-x86_64-pc-windows-msvc`, already set on the dev machine): MinGW's
  `pow` differs from the CRT's that Python uses.
- Parity fixtures and `examples/minifab/out/` for the Rust parity tests come
  from the reference: `dump_fixtures.py` forces `FABTWIN_ENGINE=0`; run
  `run.py` with `FABTWIN_ENGINE=0` before it.
- `spec/schemas/` is generated from the Rust types (`fabtwin schema`; checked
  by `cargo test` and CI). If the Python models change, update the Rust types,
  regenerate the parity fixtures (`scripts/parity/dump_fixtures.py`, which
  also writes pydantic's schemas to `python_schemas.json`) and `spec/`.
- A package imports only `fabtwin.core` and the packages in its own
  `pyproject.toml`; never "upward" (sim must not import viewer, layout must not
  import sensors — pass callables instead, as `export_usda(sensors_of=...)`).
- New algorithms are plugins (protocols in `fabtwin.core.plugins`).
- Schema changes: bump `SCHEMA_VERSION`, run `cargo run -p fabtwin-cli --
  schema`, commit `spec/schemas/`. Breaking changes need an ADR.
- Never commit real fab/customer data; examples are synthetic.
- Sensor template numbers are illustrative, not vendor specs.
- Conventional Commits; release-please versions each package.

## Commands

```bash
uv sync --all-packages                 # or: pip install pydantic pytest ruff
uv run pytest                          # 24 tests (+10 in test_engine.py if the engine is installed); conftest.py adds packages/*/src to sys.path
FABTWIN_ENGINE=0 uv run pytest         # the same on the Python reference
pip install ./crates/fabtwin-py        # builds the engine wheel with maturin: fabtwin._engine
uv run python examples/minifab/run.py  # writes examples/minifab/out/ (on the engine if installed)
FABTWIN_ENGINE=0 python examples/minifab/run.py   # reference outputs, for parity fixtures and the Rust parity tests
uv run ruff check . && uv run ruff format --check .
cargo run -p fabtwin-cli -- schema --check   # spec/schemas/ vs. the Rust types (without --check: rewrite it)
python scripts/parity/dump_fixtures.py   # after run.py: Rust parity fixtures (+ full Python sim output in target/parity/)
cargo run --release -p fabtwin-sim --example bench   # simulator timing
cargo run --release -p fabtwin-sensors --example bench   # sensor CSV timing
cargo test --workspace                 # Rust crates incl. parity tests vs. Python (e2e needs run.py's out/)
cargo run --release -p fabtwin-cli -- run examples/minifab/fabspec.json --out examples/minifab/out-rs
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
python -m http.server                  # viewer: /apps/viewer/?scene=../../examples/minifab/out/scene.json (or out-rs/)
```

Without uv, everything runs with only `pydantic` installed (the example and
conftest put `packages/*/src` on `sys.path`). `uv sync --all-packages` fails
today: the unused `fabtwin-layout[rl]` extra pulls `gym==0.21`, which no longer
builds; use `uv venv` + `uv pip install pydantic pytest ruff`.

## Current state (2026-12-09)

Example run (14 days, seed 0): 14 tools / 8 groups, ~360 lots shipped, mean
cycle time ~13 h, FURNACE bottleneck (batch-wait losses vs. capacity plan),
175 alarms (163 failure precursors, 12 false: LITHO-02 setting offset,
FURNACE-02 tube temp). Outputs: sensors.csv (5 min, whole run),
sensors_trace.csv (6 h at 6 s), sensor_catalog.json, events.jsonl, kpis.json,
fab.usda, scene.json.

Viewer checked 2026-12-09 in headless Chrome: loads, animates, shows tool
states and lots on the rail. Checked again 2026-12-10 with the Rust output
(`out-rs/`): tools no longer overlap. The fixed layout changes only
layout.json, fab.usda and scene.json; events and KPIs stay the same, because
AMHS travel depends only on bay x positions.

Known Python bug (fixed in Rust only, 2026-12-10): the Python `bay-grid` solver
places two facing rows without checking 2 x tool depth <= bay width, so tools
overlap in FURNACE, LITHO, ETCH, CVD and CMP while `layout.issues` stays empty.
fabtwin-layout uses one row (a longer bay) when two rows don't fit, and reports
a tool deeper than the bay. Since stage 8b, `layout.generate` returns the
fixed layout when the engine is installed; the reference outputs
(`FABTWIN_ENGINE=0 run.py`) still overlap. Kept as in Python for parity: USD
and scene export look up a tool's equipment by its tool group id, not the
group's `equipment_type` (equal in the examples).

Known Python bug (fixed in Rust only, 2026-12-10): the Python simulator hangs
for horizons past 2^19 min (~364.1 days). A batch timeout `now + max_wait -
oldest_wait` rounds back onto `now` and repeats forever. fabtwin-sim treats a
timeout that cannot advance time as expired. Its parity fixtures stay below
that horizon. Rust runs 365 days in ~0.11 s; Python takes ~0.08 s for 14 days
(Rust 0.005 s).

## Repository

`github.com/YounghyeonPark/fabtwin` (decided 2026-12-10; the name
`openfabtwin` is taken by a German factory-planning project). Package and
crate names stay `fabtwin`. LICENSE is the full Apache-2.0 text, NOTICE
holds the copyright. Security reports go through GitHub private advisories.

Open before going public: a contact address for conduct reports
(CODE_OF_CONDUCT.md); `$id`s in `spec/schemas/` use `fabtwin.dev`, a domain
we don't own; release-please lists only the Python packages.

## Next steps discussed

1. SMT2020 / SMAT2022 dataset import (M2/M4/M7) for realistic routes.
2. Recipes drive process times in the simulator (today only sensors use them).
3. Maintenance policy / APC plugins that act on alarms (stop, PM, setting changes).
4. Noisier sensor realism for ML: sensor faults, non-failure drifts, false alarms.
5. Intrabay rails, stockers, vehicle contention (M6/M7); setups, PM, hot lots.
6. DWG/IFC + drawing-image parsers (M1); optimisation/RL layout solver (M5).
