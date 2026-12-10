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

The implementation is Rust (`crates/`, ADR 0004); `packages/` is the Python
API on top of it (ADR 0005, stages 8a-8c done). `crates/fabtwin-py` builds the
wheel `fabtwin-engine` with module `fabtwin._engine` (JSON in and out); the
public `fabtwin.*` functions call it through `fabtwin.core.engine`, which
raises ImportError when it is missing. The Python reference implementation was
removed in 8c; it lives on at the git tag `python-reference-final`, and its
results are frozen in `crates/*/tests/fixtures/` (the parity fixtures).
Still Python: `fabtwin.core` (pydantic schema, registry, events, ids),
`ingest` (M1, image ingest later), `process`, `equipment` (sampling takes a
`random.Random`), `connect.ReplaySource` and the glue in `sensors`
(`Context`, `tool_equipment`, `check`). Crates: fabtwin-core, fabtwin-ingest,
fabtwin-connect (`replay`), fabtwin-equipment, fabtwin-process,
fabtwin-capacity, fabtwin-amhs, fabtwin-sim (event streams identical to the
reference on 8 scenarios up to the last bit of some times), fabtwin-sensors (CSV bytes and alarms identical on
6 runs), fabtwin-analytics (kpis.json text identical on 13 cases),
fabtwin-layout (`.usda` text identical on 6 cases; layouts identical except
the overlap fix below), fabtwin-viewer (scene.json bytes identical on 4
runs), plus fabtwin-numeric (CPython-exact MT19937 random, `round`, `sum`,
`zlib.crc32`, `repr(float)`, `json.dumps` via `py_json`; `math.gamma` and the
random distributions within 4 ulp of CPython through `libm`),
fabtwin-cli (binary `fabtwin`: `run`, the pipeline of `run.py`; `schema`,
which writes `spec/schemas/`) and fabtwin-py (the bindings). `run.py` takes
~0.9 s, `fabtwin run` ~0.7 s; the Python reference took ~2.7 s.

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
- 0004: Rust is the main language (Cargo workspace `crates/`, serde types →
  JSON Schema, Parquet output); Python survives as PyO3 bindings and for M1
  image ingest.
- 0005: bindings in stages: private `fabtwin._engine` next to the reference
  (8a), public `fabtwin.*` delegating to it with unchanged signatures (8b),
  removal of the Python implementations (8c, 2026-12-10), then libm moved to
  the pure-Rust `libm` crate for platform-identical bits (same events as the
  reference, times within 2 ulp; random draws within 4 ulp).

## Rules

- New work and bug fixes go into `crates/`; `packages/` only marshals
  pydantic models to the engine (`fabtwin.core.engine`: `js`, `keyed`,
  `events_js`, `events_of`, `call` for error types) and keeps the signatures.
  A new engine function goes into `crates/fabtwin-py/src/lib.rs` and
  `_engine.pyi`.
- Parity fixtures are frozen: a change that alters a fixture's result changes
  behaviour. Do it on purpose, update the fixture from the Rust output and say
  why in the commit.
- Rust crates: depend only on `fabtwin-core` and what their `Cargo.toml`
  lists; plugins are traits in `fabtwin_core::plugins`, registered through
  each crate's `register(&mut Registry)`. Parse external JSON with
  `fabtwin_core::from_json`/`from_value` (rejects unknown fields, checks
  constraints). Keep serde_json's `float_roundtrip` feature.
- Numerics: use `fabtwin_numeric` for random draws, gamma, `round` and
  `sum`, and `fabtwin_numeric::math` (pure-Rust `libm`) for `ln`, `exp`,
  `pow`, `sin`, `cos`, `hypot`, never the `f64` methods: those call the C
  library and differ in the last bit between platforms. `sqrt` is fine. Keep
  the order of operations (`x ** 2` is `math::pow(x, 2.0)`, not `x * x`).
- Golden files: the sim event streams are pinned by
  `crates/fabtwin-sim/tests/fixtures/golden.json` (SHA-256 per run), rewritten
  with `FABTWIN_BLESS=1 cargo test -p fabtwin-sim` after an intended change;
  their event counts and kinds must still equal the Python reference's.
- `spec/schemas/` is generated from the Rust types (`fabtwin schema`; checked
  by `cargo test` and CI). A model change goes into both the Rust types and
  the pydantic models; the parity test against `python_schemas.json` (frozen
  pydantic schemas) then needs that fixture updated too.
- A package imports only `fabtwin.core` and the packages in its own
  `pyproject.toml`; never "upward" (sim must not import viewer, layout must not
  import sensors — pass callables instead, as `export_usda(sensors_of=...)`).
- New algorithms are plugins: traits in `fabtwin_core::plugins` (Rust) and
  protocols in `fabtwin.core.plugins` (Python). Python dispatchers are not
  run by the engine yet (`NotImplementedError`); Python layout solvers are.
- Schema changes: bump `SCHEMA_VERSION`, run `cargo run -p fabtwin-cli --
  schema`, commit `spec/schemas/`. Breaking changes need an ADR.
- Never commit real fab/customer data; examples are synthetic.
- Sensor template numbers are illustrative, not vendor specs.
- Conventional Commits; release-please versions each package.

## Commands

```bash
uv sync --all-packages                 # installs the packages and builds the engine (needs Rust)
pip install ./crates/fabtwin-py        # or: build only the engine wheel (maturin): fabtwin._engine
uv run pytest                          # 32 tests; conftest.py adds packages/*/src to sys.path
uv run python examples/minifab/run.py  # writes examples/minifab/out/
uv run ruff check . && uv run ruff format --check .
cargo test --workspace                 # Rust crates incl. parity tests vs. the frozen fixtures (e2e needs run.py's out/)
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
cargo run -p fabtwin-cli -- schema --check   # spec/schemas/ vs. the Rust types (without --check: rewrite it)
cargo run --release -p fabtwin-cli -- run examples/minifab/fabspec.json --out examples/minifab/out-rs
cargo run --release -p fabtwin-sim --example bench   # simulator timing
cargo run --release -p fabtwin-sensors --example bench   # sensor CSV timing
python -m http.server                  # viewer: /apps/viewer/?scene=../../examples/minifab/out/scene.json (or out-rs/)
git checkout python-reference-final    # the Python reference, scripts/parity/dump_fixtures.py and FABTWIN_ENGINE=0
```

Without uv: `pip install pydantic pytest ruff ./crates/fabtwin-py`; the
example and conftest put `packages/*/src` on `sys.path`. The engine must be
rebuilt after a Rust change (`pip install ./crates/fabtwin-py`).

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

Known reference bug (fixed in Rust, 2026-12-10): the Python `bay-grid` solver
places two facing rows without checking 2 x tool depth <= bay width, so tools
overlap in FURNACE, LITHO, ETCH, CVD and CMP while `layout.issues` stays empty.
fabtwin-layout uses one row (a longer bay) when two rows don't fit, and reports
a tool deeper than the bay. `layout.generate` returns the fixed layout; the
layout fixtures still hold the reference's overlapping one (the Rust tests
compare per group where they agree). Kept as in Python for parity: USD
and scene export look up a tool's equipment by its tool group id, not the
group's `equipment_type` (equal in the examples).

Known reference bug (fixed in Rust, 2026-12-10): the Python simulator hung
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
we don't own; release-please lists only the Python packages, and the Release
workflow is manual (`workflow_dispatch`) until that and PyPI publishing are set up.
ADR 0005 also plans one Python distribution `fabtwin` (the 12 packages plus
the engine); today they are still separate.

## Next steps discussed

1. SMT2020 / SMAT2022 dataset import (M2/M4/M7) for realistic routes.
2. Recipes drive process times in the simulator (today only sensors use them).
3. Maintenance policy / APC plugins that act on alarms (stop, PM, setting changes).
4. Noisier sensor realism for ML: sensor faults, non-failure drifts, false alarms.
5. Intrabay rails, stockers, vehicle contention (M6/M7); setups, PM, hot lots.
6. DWG/IFC + drawing-image parsers (M1); optimisation/RL layout solver (M5).
