# 0005. Python bindings: `wafertwin._engine` first, then the public API

- Status: accepted (stages 8a, 8b and 8c done)
- Date: 2026-12-10

## Context

ADR 0004 makes Rust the main language and keeps Python as bindings. By
2026-12-10 every module is ported to `crates/` and matches the frozen Python
reference exactly. Given Python's layout, the Rust pipeline (`wafertwin run`)
writes all nine example outputs identical to `examples/minifab/run.py`.

Two questions were open:

1. Under which name do the bindings ship, and how do users move onto them?
2. When are the Python implementations in `packages/` removed?

Options for the name:

- **A. Replace in place.** `wafertwin.sim` and the others call Rust at once.
  User code does not change, but the reference leaves the import path in the
  same step, so nothing is left to compare against.
- **B. A separate name** such as `wafertwin_rs`. The reference stays, but the
  name is temporary and user code changes twice.
- **C. Staged.** Add a private extension module `wafertwin._engine` next to the
  reference, then move the public `wafertwin.*` functions onto it.

## Decision

Option C, in three stages.

**8a. Engine next to the reference (done).**

- `crates/wafertwin-py` (PyO3 0.30, abi3 for Python ≥ 3.11) is built with
  maturin into the distribution `wafertwin-engine`. It installs the module
  `wafertwin._engine`.
- `wafertwin` stays an implicit namespace package. The wheel holds
  `wafertwin/_engine.pyd` (or `.so`) and `_engine.pyi`, with no `__init__.py`.
  To get this layout, maturin needs `python-source = "python"`: with
  `module-name` alone it builds a top-level `_engine` package.
- The functions are low level and take and return JSON text. Objects are
  passed as `model_dump_json(exclude_none=True)` writes them, events as JSONL.
  The API is `load`, `plan`, `generate_layout`, `build_loop`, `simulate`,
  `write_sensors_csv`, `readings`, `sensor_catalog`, `kpis`, `usda`, `scene`,
  `run`. Event inputs may also be one JSON array (pydantic's bulk dump).
- Errors raise `ValueError`. The long calls release the GIL.
- `tests/test_engine.py` compares the engine with the reference: inputs,
  capacity plan, layout where two rows fit, AMHS graph, three simulations,
  sensor CSV bytes and alarms, catalog, KPIs, USD and scene text. It is
  skipped when the engine is not installed. CI builds the wheel and runs it.

**8b. Public API onto the engine (done).**

- Each public function in `wafertwin.*` keeps its signature and its pydantic
  models and delegates to `_engine` through `wafertwin.core.engine`. The
  delegating functions are `capacity.plan`, `layout.generate` (`bay-grid`),
  `layout.export_usda`, `amhs.build_loop`, `sim.run`, `sensors.write_csv`,
  `sensors.iter_readings`, `sensors.sensor_catalog`, `analytics.compute` and
  `WebViewer.export`.
- The engine is used when it is installed and built for the same
  `SCHEMA_VERSION`. `WAFERTWIN_ENGINE=0` (read on every call) or
  `wafertwin.core.engine.reference()` selects the Python reference.
  `scripts/parity/dump_fixtures.py` always uses the reference, and so does
  `run.py` in the CI step that makes the parity fixtures.
- A call falls back to the reference when the engine cannot express it:
  a solver or dispatcher registered from Python, `sensors_of` other than
  `wafertwin.sensors.sensors_for`, extra solver keywords, or a dict whose key
  is not its model's `id`.
- Errors keep the reference's types: `KeyError` for unknown ids, tools and
  sensor templates, `ValueError` for bad parameters.
- Visible change: with equipment footprints, `layout.generate` now returns
  the fixed layout (one row where two facing rows don't fit). Events and KPIs
  do not change, because AMHS travel depends only on the bays' x positions.
  `layout.json`, `fab.usda` and `scene.json` from `run.py` now equal
  `wafertwin run`'s.
- Gate met (2026-12-10): the existing 24 tests pass unchanged, with the engine
  and with `WAFERTWIN_ENGINE=0`. `tests/test_engine.py` (10 tests) runs the
  reference inside `reference()` and checks that the public functions give
  the same results on the engine.
- Measured on the minifab: `run.py` takes 0.87 s on the engine and 2.3 s on
  the reference. `sim.run` for 90 days (168k events) takes 0.29 s against
  0.62 s, of which 0.06 s is Rust; the rest is pydantic validation. For
  `analytics.compute` on the same events the JSON round trip costs about as
  much as the reference itself (0.15 s against 0.07 s).
- Still Python only: `ingest.load`, `process.*`, `equipment.*` (sampling,
  availability), `amhs.shortest_path_m` and `travel_time_min`,
  `sensors.sensors_for`, `tool_equipment` and `check`, and
  `connect.ReplaySource`. These are small, so they are cheaper in Python than
  through JSON. 8c either keeps them as thin Python code or adds engine
  functions for them.
- `wafertwin.core` stays Python: the pydantic schema, plus the registry for
  Python plugins.
- Image ingest (M1) stays Python. It hands a fabspec-shaped dict to the
  engine.
- A bridge for Python layout solvers comes when one exists. Python
  dispatchers would be called per decision and are slow, so they come last.

**8c. Remove the Python implementations (done 2026-12-10).** Only when all of these hold:

1. 8b is done and pytest plus the Rust e2e test pass on the engine.
2. CI is green on Linux and Windows, parity included.
3. `spec/schemas/` is generated from Rust (`wafertwin_core::schema::all()`),
   not by `scripts/gen_schema.py`. Done 2026-12-10: `wafertwin schema` writes
   them, `cargo test` and CI check them. pydantic's schemas became the parity
   fixture `python_schemas.json`, and `gen_schema.py` is gone.
4. The last reference state is tagged (e.g. `python-reference-final`) and
   its fixtures are committed, so they can be regenerated from the tag.

All four held on 2026-12-10 (CI green on ubuntu and windows, tag
`python-reference-final` on commit 96703c7). What 8c did:

- The heavy Python code is gone: capacity, the `bay-grid` solver, USD
  export, the AMHS loop and paths, the simulator, sensor synthesis and its
  templates, KPIs and the scene export. The public functions marshal to the
  engine; `wafertwin.core.engine.get()` raises ImportError without it, and
  `wafertwin-core` depends on `wafertwin-engine`. `WAFERTWIN_ENGINE=0` and
  `reference()` are gone.
- Calls the engine could not take before now go through: `export_usda`
  resolves any `sensors_of` in Python and hands the engine resolved sensor
  lists, and a dict filed under a key other than its model's id gets the key
  as id. A Python dispatcher raised `NotImplementedError` until 2026-12-13;
  since then the engine calls it for each decision (`QueueEntry` objects).
  Python layout solvers still run, because `generate` only looks them up.
- Still Python, because they are small or take Python objects: `ingest`,
  `process`, `equipment` (its sampling takes a `random.Random`),
  `connect.ReplaySource`, and `sensors.Context`, `tool_equipment`, `check`.
- `scripts/parity/dump_fixtures.py` is gone (it needs the reference); the
  fixtures are frozen and CI no longer regenerates them per runner.
  `tests/test_engine.py` checks the public API against the same fixtures
  (capacity plans, AMHS graph and travel times, the SHA-256 of all 8 event
  streams). Three Rust tests that compared against the reference's
  `examples/minifab/out/` were dropped: the fixtures hold the same cases.

After 8c the parity tests compare Rust against committed golden files. libm
calls (`log`, `exp`, `pow`, `sin`, `cos`) then move to the pure-Rust `libm`
crate. That gives the same bits on every platform, ends the need to
regenerate fixtures per runner and to require the MSVC toolchain. It changes
results against Python, so it comes only after the reference is gone.
`py_repr` and `py_json` stay, because they define the output formats.

Done on 2026-12-10, right after 8c, because the first CI run with frozen
fixtures failed on Linux: glibc's `log`/`pow` gave a reliability draw one bit
off the fixtures made with the Windows CRT. `wafertwin_numeric::math` wraps
`libm` (`ln`, `exp`, `pow`, `sin`, `cos`, `hypot`) and every call site uses it.
Measured against the Python reference: random distributions and `gamma`
within 4 ulp (MT19937 `random()` still exact), and on all 8 simulation runs
the same events in the same order, with at most 2 ulp on some times (none
on the runs without failures). Sensor CSVs, alarms, KPIs, USD and scenes
were unchanged. The parity tests now allow those ulps where libm is
involved, check each run's event count and kinds against the reference
exactly, and pin the stream bytes with `wafertwin-sim/tests/fixtures/golden.json`
(rewritten with `WAFERTWIN_BLESS=1`). The MSVC toolchain is no longer needed.

## Consequences

- Users see no change until 8b. After 8b they get Rust speed through the same
  API.
- The boundary costs a JSON round trip. That is fine for layouts. For large
  event streams it dominates: in the 8b measurements it takes longer than the
  Rust work itself. An events handle that stays in Rust between `sim.run`,
  sensors and KPIs, or an Arrow boundary, can replace it (ADR 0004 already
  names Parquet for sensor output). Done 2026-12-11: `sim.run_log` returns
  an `EventLog` (engine `Events`), which every consumer accepts, and events
  and readings can be written as Parquet (crate wafertwin-parquet).
- release-please gets one Python distribution, `wafertwin`, with the
  engine inside (done 2026-12-10, ADR 0006).
- The `wafertwin-layout[rl]` extra, which pulled the unbuildable `gym==0.21`,
  was dropped on 2026-12-10, when CI first ran: it broke `uv sync`.
- The repository is `github.com/YounghyeonPark/wafertwin` (2026-12-10). The
  tag in 8c waits for gates 1 and 2.
