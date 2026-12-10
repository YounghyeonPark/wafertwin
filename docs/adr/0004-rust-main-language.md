# 0004. Rust as the main language; Python as bindings

- Status: proposed
- Date: 2026-12-09

## Context

fabtwin began as a Python prototype: about 2,100 lines in 12 packages, 20
pydantic models, 5 plugin protocols and 24 tests. It runs end to end on
`examples/minifab`.

The project is headed for heavy workloads:

- discrete-event simulation (DES) at SMT2020 scale: about 1,000 tools,
  routes of several hundred steps, runs of several months;
- optimisation and RL layout solvers that call the simulator thousands of
  times;
- synthesis of thousands of high-rate sensors, and live ingestion (M10).

A Python DES spends most of its time in the interpreter. Adding Rust later,
module by module, would leave two languages in the core for a long time.
The prototype is small, so porting it now is cheap.

What we checked before deciding:

- The USD export writes `.usda` as text and does not use `usd-core`, so
  OpenUSD does not tie us to Python. AAS is JSON and works the same way.
- A Rust toolchain (1.100) is already set up on the development machine.
- In the minifab profile, about 90 % of the 6.1 s run goes to writing sensor
  CSV row by row. The DES itself takes 0.17 s. Today's speed is not the
  reason for Rust: scale, a single-language core and compile-time
  guarantees are.

Python stays where its ecosystem cannot be replaced:

- drawing and image recognition (M1), which needs OpenCV, PyTorch and
  notebooks;
- users who build FDC, RUL and anomaly models on our output.

## Decision

- **Rust is the language of the core.** A Cargo workspace under `crates/`
  holds one crate per module (M0–M10), named as today (`fabtwin-core`,
  `fabtwin-sim`, ...). A `fabtwin` binary runs the pipeline:
  `fabtwin run examples/minifab/fabspec.json`.
- **Schema.** The Rust types in `fabtwin-core` (serde) are the source of
  truth. JSON Schema is generated from them with `schemars` into
  `spec/schemas/`. `SCHEMA_VERSION` and the bump rules stay as they are.
- **Dependency rule.** A crate depends only on `fabtwin-core` and the crates
  in its own `Cargo.toml`, as before. Cargo enforces this. Layers pass
  closures or traits instead of importing upward.
- **Plugins** are Rust traits registered at compile time. Third-party
  plugins in Rust are added as crates behind Cargo features. Python
  plugins are possible through the bindings, for prototyping, and are
  documented as slow because they cross the language boundary per call.
  Per-event policies (dispatchers) are not called across that boundary in
  production runs. Runtime-loaded WASM plugins may come later in another
  ADR.
- **Python bindings.** A PyO3/maturin package `fabtwin` exposes the
  pipeline, the schema types and results (Arrow/Parquet, readable with
  pandas or polars). M1 image ingest is written in Python on top of these
  bindings and produces `FabInputs` JSON.
- **Output.** Sensor data and events are written as Parquet (Arrow). CSV
  and JSONL stay as options for small runs. `scene.json` and the web
  viewer do not change.
- **Numerics match Python bit for bit.** `fabtwin-numeric` reimplements
  what the reference depends on: CPython's `random.Random` (MT19937 and the
  distributions in `random.py`), `math.gamma` (CPython's Lanczos code),
  float `round` and `sum`, and `zlib.crc32`. Per-tool streams are seeded as
  in Python. `log`, `exp`, `pow`, `sin` and `cos` come from the platform C
  library in both languages. Results therefore match only where both use the
  same library: glibc on Linux, and the MSVC CRT on Windows. Rust on Windows
  must use the `*-windows-msvc` toolchain, because MinGW's `pow` differs in
  the last bit.
- **Migration.** The ported crates follow the existing module boundaries.
  The Python prototype is frozen as a reference. A crate counts as done
  when the tests for its module are ported and its outputs equal the
  reference exactly on the parity fixtures. For the simulator this means
  identical event streams. Fixtures come from
  `scripts/parity/dump_fixtures.py`. CI regenerates them on the runner
  before `cargo test`, because they depend on the platform's libm. When all
  modules pass, the Python `packages/` are removed. Until then, changes go
  to Rust only.
- **Order of migration:**
  1. core
  2. equipment, process, capacity
  3. amhs, sim
  4. sensors
  5. analytics
  6. layout, viewer
  7. ingest, connect
  8. Python bindings

## Consequences

- Contributors need a Rust toolchain. Users who only analyse output keep
  Python, through `pip install fabtwin` (wheels per platform).
- CI builds and tests the Cargo workspace (fmt, clippy, test) and the
  wheels for each platform. release-please has a Rust strategy for
  versioning each crate.
- The repo layout, `CLAUDE.md` rules and commands, `CONTRIBUTING.md` and the
  docs change once the core crate lands.
- Exact parity rules out improvements that change numbers, such as a
  better RNG or a fix to the layout overlap, until a module's parity is
  established. Such changes come after, as separate commits that
  regenerate nothing on the Python side and update the Rust expectations.
- During migration the two implementations exist side by side. Feature work
  pauses until sim and sensors are ported, so that nothing has to be
  written twice.
- Bugs in the prototype are fixed in the Rust port, not in Python. The
  first known bug is the overlap of facing tool rows in the bay-grid layout
  solver.
