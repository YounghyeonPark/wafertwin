# CLAUDE.md — wafertwin

Context for Claude Code. This repo was scaffolded in a claude.ai chat on
2026-12-08/09; this file carries that conversation's decisions forward.

## What this is

An open-source 3D digital twin of a semiconductor fab, built from scratch:
customer requirements + design drawings → generated production line →
release-to-ship simulation → sensor data → 3D view. Status 0.x, pre-alpha;
everything runs end to end on a synthetic fab (`examples/minifab`).

The owner has a PhD in EE (image processing). Drawing/image recognition for
ingest (M1) is a deliberate differentiator for later.

## Architecture (modules talk only through wafertwin-core)

The implementation is Rust (`crates/`, ADR 0004); `python/wafertwin/` is the
Python API on top of it (ADR 0005, stages 8a-8c done). One distribution,
`wafertwin` (ADR 0006): maturin builds the root `pyproject.toml`, i.e. the
namespace package `python/wafertwin` (no `__init__.py`) plus
`crates/wafertwin-py` as `wafertwin._engine` (abi3, JSON in and out); the
public `wafertwin.*` functions call it through `wafertwin.core.engine`, which
raises ImportError when it is missing. The Python reference implementation was
removed in 8c; it lives on at the git tag `python-reference-final`, and its
results are frozen in `crates/*/tests/fixtures/` (the parity fixtures).
Still Python: `wafertwin.core` (pydantic schema, registry, events, ids),
`ingest` (M1, image ingest later), `process`, `equipment` (sampling takes a
`random.Random`), `connect.ReplaySource` and the glue in `sensors`
(`Context`, `tool_equipment`, `check`). Crates: wafertwin-core, wafertwin-ingest,
wafertwin-connect (`replay`), wafertwin-equipment, wafertwin-process,
wafertwin-capacity, wafertwin-amhs, wafertwin-sim (event streams identical to the
reference on 8 scenarios up to the last bit of some times), wafertwin-sensors (CSV bytes and alarms identical on
6 runs), wafertwin-analytics (kpis.json text identical on 13 cases),
wafertwin-layout (`.usda` text identical on 6 cases; layouts identical except
the overlap fix below), wafertwin-viewer (scene.json bytes identical on 4
runs), plus wafertwin-numeric (CPython-exact MT19937 random, `round`, `sum`,
`zlib.crc32`, `repr(float)`, `json.dumps` via `py_json`; `math.gamma` and the
random distributions within 4 ulp of CPython through `libm`),
wafertwin-cli (binary `wafertwin`: `run`, the pipeline of `run.py`; `schema`,
which writes `spec/schemas/`; `import`, SMT2020 workbook to fab spec; `generate`, synthetic fab spec;
`tune`, release-control limit search; `tune-pm`, PM interval search;
`tune-joint`, both in turn; `fit`, failure fits + PM plans from an event file;
`downtime`, prices of PMs/failures/setups; `improve`, a tool more / setups, repairs, failures, scrap, PMs scaled;
`keep-up`, the release-plan factor the line keeps up with;
`load-curve`, lines compared at the same release plans;
`break-even`, the repair time from which PMs pay;
`--format parquet`, `--scene-hours`), wafertwin-parquet (events and sensor
readings as Parquet: `parquet` crate without Arrow, Snappy) and wafertwin-py
(the bindings; `Events` pyclass = Python `wafertwin.core.EventLog`, accepted
wherever the engine takes events). `run.py` takes
~0.9 s, `wafertwin run` ~0.7 s; the Python reference took ~2.7 s.

| Python / crate | Module | Role |
| --- | --- | --- |
| wafertwin-core | M0 | Pydantic canonical schema (`SCHEMA_VERSION` semver), `fab://` ids, plugin registry (entry points), event bus, JSONL |
| wafertwin-ingest | M1 | `fabspec-json` → `FabInputs` (products, site, routes, equipment, recipes, tool_settings, fixed tool_groups); `smt2020-xlsx` (calamine): SMT2020 workbooks; `smat2022::read`: SMAT2022 floor + OHT network → Layout + AmhsGraph |
| wafertwin-process | M2 | route analysis |
| wafertwin-equipment | M3 | catalog, reliability sampling (exp/Weibull TTF, lognormal TTR), per-tool RNG |
| wafertwin-sensors | M3 | sensor templates, synthesis from events: recipe phases, tool offsets/gains, setting history, first-order dynamics, precursor drift, alarms, RUL labels |
| wafertwin-capacity | M4 | static capacity → tool counts |
| wafertwin-layout | M5 | `bay-grid` solver, `bay-rows` solver (rows, ordered by lot flow), `bay-spine` solver (rows facing an AMHS aisle), `.usda` export (tools, rails, sensor prims) |
| wafertwin-amhs | M6 | interbay OHT loop, shortest-path travel time (vehicle contention lives in wafertwin-sim) |
| wafertwin-sim | M7 | heap DES: batching w/ max wait, dispatchers (fifo, lifo, spt, edd, cr, ls, lsm, cqt; due = release + `due_flow_factor` x expected process time), AMHS transport, breakdowns (preempt-resume), PM, per-lot sampling, lot priorities / super hot lots, setups (state SETUP, setup matrix, campaigns, `ls`), LTL dedication, rework, critical queue times (violations recorded, start control `max_lots`), random process/PM/release times, condition monitoring + maintenance policies (ADR 0007), bay buffers with stockers |
| wafertwin-analytics | M9 | KPIs: cycle time, throughput, utilization, availability, failures, MTTR, alarms; delivery (on time, tardiness, lateness) given due dates; failure models (`fit_failures`: Weibull + PM restoration by maximum likelihood) |
| wafertwin-connect | M10 | live sources (only `replay` so far) |
| wafertwin-viewer | M8 | `scene.json` export for `apps/viewer/index.html` (Three.js from CDN) |

Key decisions (see `docs/adr/`):
- 0001: one canonical model; geometry = OpenUSD, assets = AAS, linked by id.
- 0002: sensor data is synthesised from the SimEvent stream after simulation;
  the simulator knows nothing about sensors.
- 0003: recipes (phased setpoints) and per-tool settings shape sensor values.
- 0004: Rust is the main language (Cargo workspace `crates/`, serde types →
  JSON Schema, Parquet output); Python survives as PyO3 bindings and for M1
  image ingest.
- 0005: bindings in stages: private `wafertwin._engine` next to the reference
  (8a), public `wafertwin.*` delegating to it with unchanged signatures (8b),
  removal of the Python implementations (8c, 2026-12-10), then libm moved to
  the pure-Rust `libm` crate for platform-identical bits (same events as the
  reference, times within 2 ulp; random draws within 4 ulp).
- 0006: one distribution `wafertwin` (PyPI name).
- 0007 (amends 0002): condition-based maintenance without sensors in the
  simulator: `EquipmentType.monitoring` (lead_h, recall, maintenance_h)
  stands for a detector; `Scenario.maintenance_policy` names a
  `MaintenancePolicy` plugin (`predictive`, `predictive-now`) answering
  `condition_alarm` events; a maintenance (`predictive_maintenance`, state
  PM) averts the failure; sensors end its drift at the maintenance.
- 0008: public Rust types that grow are `#[non_exhaustive]` (canonical
  types, `EventKind`, plugin contexts, `SimInput`, CLI `Options`, KPI and
  result types). Other crates build them with `default()` / `new(..)`
  and set fields (`let mut v = ..; v.f = ..;` or `.with(|v| ..)`); a
  canonical type's `default()` = JSON of its required fields zeroed
  (`json_default!` in models.rs), so serde defaults hold.

## Rules

- Docs (since 2027-01-02): README.md stays short (it is the PyPI page: absolute
  links only). Features, study tables and "tried, not kept" go into
  `docs/guide/*.md` (nav in `mkdocs.yml`; a new page also into `docs/index.md`).
  Each guide page opens with "In short" (when to use it, a command, 2-4
  findings whose numbers stand on the page): update it with the page.
  "(README)" in the notes below means those pages now.
- New work and bug fixes go into `crates/`; `python/wafertwin` only marshals
  pydantic models to the engine (`wafertwin.core.engine`: `js`, `keyed`,
  `events_js`, `events_of`, `call` for error types) and keeps the signatures.
  A new engine function goes into `crates/wafertwin-py/src/lib.rs` and
  `python/wafertwin/_engine.pyi`.
- Parity fixtures are frozen: a change that alters a fixture's result changes
  behaviour. Do it on purpose, update the fixture from the Rust output and say
  why in the commit.
- A new public struct that may grow gets `#[non_exhaustive]` and a
  `default()` or `new(..)` plus `with` (ADR 0008); a `match` on
  `EventKind` outside core needs a `_` arm.
- Rust crates: depend only on `wafertwin-core` and what their `Cargo.toml`
  lists; plugins are traits in `wafertwin_core::plugins`, registered through
  each crate's `register(&mut Registry)`. Parse external JSON with
  `wafertwin_core::from_json`/`from_value` (rejects unknown fields, checks
  constraints). Keep serde_json's `float_roundtrip` feature.
- Numerics: use `wafertwin_numeric` for random draws, gamma, `round` and
  `sum`, and `wafertwin_numeric::math` (pure-Rust `libm`) for `ln`, `exp`,
  `pow`, `sin`, `cos`, `hypot`, never the `f64` methods: those call the C
  library and differ in the last bit between platforms. `sqrt` is fine. Keep
  the order of operations (`x ** 2` is `math::pow(x, 2.0)`, not `x * x`).
- Golden files: the sim event streams are pinned by
  `crates/wafertwin-sim/tests/fixtures/golden.json` (SHA-256 per run), rewritten
  with `WAFERTWIN_BLESS=1 cargo test -p wafertwin-sim` after an intended change;
  their event counts and kinds must still equal the Python reference's.
- `spec/schemas/` is generated from the Rust types (`wafertwin schema`; checked
  by `cargo test` and CI). A model change goes into both the Rust types and
  the pydantic models; the parity test against `python_schemas.json` (frozen
  pydantic schemas) then needs that fixture updated too.
- A Python module imports only `wafertwin.core` and modules below it; never
  "upward" (sim must not import viewer, layout must not import sensors — pass
  callables instead, as `export_usda(sensors_of=...)`).
- New algorithms are plugins: traits in `wafertwin_core::plugins` (Rust) and
  protocols in `wafertwin.core.plugins` (Python). Python dispatchers run in
  the engine (wafertwin-py `PyDispatcher`: GIL per decision, `QueueEntry`
  pyclass, errors stop the run via `Dispatcher::failed` ->
  `SimError::DispatcherFailed` -> RuntimeError with the cause); Python
  layout solvers and maintenance policies run too (`PyPolicy`).
  The Python classes `Spt`, `Edd`, `CriticalRatio` only name engine rules.
- Schema changes: bump `SCHEMA_VERSION`, run `cargo run -p wafertwin-cli --
  schema`, commit `spec/schemas/`. Breaking changes need an ADR.
- Never commit real fab/customer data; examples are synthetic.
- Sensor template numbers are illustrative, not vendor specs.
- Conventional Commits; release-please versions the one distribution and the
  crate workspace together (`release-please-config.json`, root `.`).

## Commands

```bash
uv sync                                # builds the engine and installs wafertwin (needs Rust)
pip install .                          # the same without uv (maturin); rerun after a Rust change
uv run pytest                          # 145 tests; conftest.py puts python/ first on sys.path
uv run python examples/minifab/run.py  # writes examples/minifab/out/
uv run ruff check . && uv run ruff format --check .
cargo test --workspace                 # Rust crates incl. parity tests vs. the frozen fixtures (e2e needs run.py's out/)
cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --all --check
cargo run -p wafertwin-cli -- schema --check   # spec/schemas/ vs. the Rust types (without --check: rewrite it)
cargo run --release -p wafertwin-cli -- run examples/minifab/fabspec.json --out examples/minifab/out-rs
cargo run --release -p wafertwin-sim --example bench   # simulator timing
cargo run --release -p wafertwin-sensors --example bench   # sensor CSV timing
mkdocs build --strict                  # docs site (CI also copies spec/schemas to site/schemas/<version>/)
python -m http.server                  # viewer: /apps/viewer/?scene=../../examples/minifab/out/scene.json (or out-rs/)
git checkout python-reference-final    # the Python reference, scripts/parity/dump_fixtures.py and WAFERTWIN_ENGINE=0
```

Without uv: `pip install pytest ruff .`; the example and conftest put
`python/` on `sys.path` (a namespace package, so the installed
`wafertwin._engine` is still found). The engine must be rebuilt after a Rust
change (`pip install .`).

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
wafertwin-layout uses one row (a longer bay) when two rows don't fit, and reports
a tool deeper than the bay. `layout.generate` returns the fixed layout; the
layout fixtures still hold the reference's overlapping one (the Rust tests
compare per group where they agree). Kept as in Python for parity: USD
and scene export look up a tool's equipment by its tool group id, not the
group's `equipment_type` (equal in the examples).

Known reference bug (fixed in Rust, 2026-12-10): the Python simulator hung
for horizons past 2^19 min (~364.1 days). A batch timeout `now + max_wait -
oldest_wait` rounds back onto `now` and repeats forever. wafertwin-sim treats a
timeout that cannot advance time as expired. Its parity fixtures stay below
that horizon. Rust runs 365 days in ~0.11 s; Python takes ~0.08 s for 14 days
(Rust 0.005 s).

## Repository

`github.com/YounghyeonPark/wafertwin`, private (renamed from `fabtwin` on
2026-12-10, ADR 0006: PyPI `fabtwin` is taken, `openfabtwin` is a German
factory-planning project). LICENSE is the full Apache-2.0 text, NOTICE holds
the copyright, MAINTAINERS.md the maintainers. Security reports go through
GitHub private advisories.

Workflows: CI (lint, tests 3.11-3.13, example, Rust on Linux and Windows);
Release (manual: release-please, abi3 wheels for Linux x86_64/aarch64,
Windows, macOS arm64/x86_64 and an sdist via maturin-action; uploads to PyPI
only with the `publish` input, via trusted publishing, environment `pypi`);
Docs (mkdocs plus `spec/schemas` at their `$id`
`https://younghyeonpark.github.io/wafertwin/schemas/<version>/`; deploys only
when the repo is public and Pages uses GitHub Actions).

Public since 2026-12-13 (conduct reports to the address in
CODE_OF_CONDUCT.md; Pages via GitHub Actions). First release 0.1.0 on PyPI
2026-12-14 (trusted publisher, environment `pypi`; flow: run Release ->
release-please PR -> merge -> run Release with `publish`; the PR put its
entry before the old "## 0.3.0 (unreleased)" heading, moved to the top by
hand; release-please may skip a commit whose body it cannot parse, e.g. 0.4.0 dropped `feat(py)` with `**options` in the body: check the PR and add the line on its branch). crates.io: 15 crates published with 0.2.0 to 0.24.0 (2026-12-14/15, wafertwin-py
`publish = false`), same version as PyPI. The `[workspace.dependencies]`
path entries carry `version`, kept in step by release-please `extra-files`
(one jsonpath per crate). Flow per release: after the PyPI publish,
`git pull`, `cargo build` (Cargo.lock picks up the version), commit the
lock, then `cargo publish --workspace` with the local token
(crate pages: `crates/*/README.md`, doctests in the crate docs of core,
sim, analytics, cli; CI builds the API docs with `-D warnings`)
(`~/.cargo/credentials.toml`); crates.io rate-limits new crates, rerun
for the rest.

## Next steps discussed

1. SMT2020 import done 2026-12-11 (`smt2020-xlsx`, `wafertwin import`; the
   workbooks have no license: never commit them, the tests use the synthetic
   `crates/wafertwin-ingest/tests/fixtures/smt2020_mini.xlsx` and, with
   `WAFERTWIN_SMT2020=<file or dir>`, the real ones). HVLM 180 days: 10,298
   lots released, 8,910 shipped, CT 578 h before the PM import (d147c2a);
   since then (and LTL read) 6,425 shipped, CT 1,072 h, WIP growing
   (planar groups 95 % of available time; all four models grow). Release
   control (2026-12-14, 360 days, README table): HVLM none 15,197 / 1,604
   h, `--bottleneck-h 200` 15,340 / 1,016 h; LVHM bn 200 15,680 / 844 vs
   15,782 / 1,391; HVLM_E bn 700 19,301 / 901 vs 19,600 / 1,049; LVHM_E
   bn 500 21,297 / 871 vs 21,274 / 993 (lead time not longer on `_E`).
   `wafertwin tune` (2026-12-14, `wafertwin_cli::tune_release`, `Setup`
   = everything before the sim, shared with `run_example`; only sims via
   `run_with` + `Kpi`; CONWIP from the most lots in line, halving;
   workload from 24 h doubling then halving; geometric bisection; cached
   limits; `tightest` + `best` = least lead time of feasible incl. none):
   360 days, 1 % loss: HVLM 184 h 15,067 / 963 h / lead 1,580; LVHM 200
   h 15,673 / 871 / 1,416 (best 228 h 15,908 / 929 / 1,362); HVLM_E 735
   h 19,442 / 929 / 1,036; LVHM_E 437 h 21,083 / 808 / 1,000; 11-13 runs
   each (tests `crates/wafertwin-cli/tests/tune.rs`). `--seeds N`
   (`Tuning`, `tune_release_with`, seeds in `std::thread::scope` chunks of
   available_parallelism; feasible on the mean; `Trial.runs`, `ci95`
   Student t): 5 seeds keep the limits except LVHM 200 -> 209 h; CT -12 to
   -39 %, lead time equal within the 95 % intervals (HVLM shorter: 1,589
   +/- 9 vs 1,622 +/- 21 h). Python `_engine.tune` (2026-12-14; JSON out,
   `progress` per trial, raised after the search; run keywords via the
   `run_options` pyfunction / `RunOptions` pyclass, `run(spec, out,
   **kw)`; test `test_tune_searches_the_release_limit_by_simulation`).
   Random transport done 2026-12-14, schema
   0.30.0: `Scenario.transport_offset_min` (needs transport_min, < it;
   `Sim::move_draw` at the move's start, stream lots/transport, plans use
   `move_min`); CLI `--transport-min/--transport-offset`; HVLM 90 days
   fixed 7.5 2,677 / 796.2 h, 7.5 +/- 2.5 2,657 / 795.9 h; with `--format parquet
   --scene-hours 24` ~20 s (sim 6 s, Parquet 9 s, KPIs 2 s; events.parquet
   200 MB vs 3.9 GB JSONL). Memory: all events are held; since 2026-12-13
   `SimEvent`'s 7 text fields are `Option<Name>` (`Name = Arc<str>`, serde
   `rc`; same JSON and schema), the sim interns lot/tool/bay/vehicle ids,
   `step_names` and `states`, readers use `wafertwin_core::Interner`
   (parquet, py `events`), `merge_alarms` merges in place. Large fab 365
   days (19 M events): sim held 4.9 -> 2.7 GB (~145 B/event), sim 4.5 ->
   2.5 s; CLI peak 9.9 -> 4.6 GB, outputs byte-identical. Streaming done
   2026-12-13 (`Options.stream`, CLI `--stream`, Parquet only, py
   `run(stream=)`): `wafertwin_sim::run_with(input, registry, sink)` hands
   batches of >= `STREAM_CHUNK` events (the sink drains them); the CLI
   writes them to `events.parquet.part`, keeps `uses_event` kinds (+ the
   last event: the sensors' horizon is the last event's time), runs the
   sensors on those, then `merge_streamed` reads the part file
   (`for_each_event`), puts each alarm after the events up to its time,
   writes `events.parquet`, pushes into `wafertwin_analytics::Kpi` (the
   accumulator behind `compute`) and keeps the scene window. Same bytes
   (test `crates/wafertwin-cli/tests/stream.rs`); 365 days 4.5 -> 2.5 GB,
   101 -> 116 s since `for_each_event` reads column chunks per row group
   (`column_values`, `doubles`, `strings`; was 136 s with row records).
   Sensor index done 2026-12-13: `SensorIndex` (owned `Name`s, `push` per
   event in time order, `finish` closes running jobs at the last event's
   time; `of(events, tools)`), `for_each_reading_indexed` (asserts
   finished), parquet `write_readings_indexed`; `stream_events` pushes
   every event (no kept events, no last-event trick), the Parquet path
   builds the index once for both sensor files. Alarms apart done
   2026-12-14 (`Options.alarms_apart`, CLI `--alarms-apart`, py
   `run(alarms_apart=)`): `alarms.parquet`/`.jsonl` sorted by time, events
   file without alarms; streamed, `stream_events` takes an `also` callback
   (Kpi push + scene window), the part file is renamed, alarms pushed into
   the Kpi after (order-free), no `merge_streamed`; 365 days 118 -> 97 s,
   peak 0.98 -> 0.59 GB (test `stream.rs`). 365 days streamed: peak
   2.45 -> 0.98 GB, 112 s; outputs identical. PM
   (`EquipmentType.pm`: time or wafer-counter based, non-preemptive, a failure
   during a PM waits for its end, state `PM` counts against availability) and
   per-lot sampling (`Step.sampling_probability`, one RNG stream per run) done
   2026-12-11, schema 0.5.0. Lot priorities and super hot lots
   (`ProductSpec.priority`, `super_hot`; queue kept in rank order, the
   dispatcher sees only the top rank; super hot: no batch wait, a free tool
   held at the next group while in transit; `Lot.reserved_at` since
   schema 0.29.0, where `Scenario.reserve_ahead` (CLI `--reserve-ahead`)
   holds it from the track-in at the previous step, `reserve()` moves it
   when the next step changes and frees it at ship; HVLM: no gain, super
   hot CT 726 h = 620 h processing) and per-product delivery KPIs
   (`Delivery.products`) done 2026-12-11, schema 0.6.0. Setups done
   2026-12-11, schema 0.7.0: `Step.setup`/`setup_min`/`setup_always`,
   `EquipmentType.setup_changes` (matrix; SMT2020 sheet `Setups`), state
   SETUP, dispatcher `ls`, `GroupKpi.setup_share`; the SMT2020 WHEN column's
   values were not seen in the real workbook (read "always" as setup_always).
   Rework and critical queue times done 2026-12-11, schema 0.8.0:
   `Step.rework_probability`/`rework_to` (own RNG stream "rework", drawn only
   at rework steps), `Step.queue_time_limit` (track-out to track-in; a late
   lot gets a `queue_time_violation` event, value = minutes over, and carries
   on; rework to or before the window's start ends it), event kinds `rework`
   and `queue_time_violation`, `Kpis.reworks`/`queue_time_violations`,
   `Route.visits()` in capacity. SMT2020 semantics assumed, not confirmed:
   STEP FOR REWORK is the step to go back to; STEP FOR CRITICAL QUEUE TIME
   is the window's other end (either direction accepted).
   Random times done 2026-12-11, schema 0.9.0: `Step.process_time_offset_min`
   and `Maintenance.duration_offset_h` (uniform mean +/- offset, the SMT2020
   convention as read from the workbook values, e.g. 13.76 +/- 2.75 h),
   `ProductSpec.release_dist` (constant | exponential); per-tool RNG streams
   "process"/"pm", per-product "release", made lazily. Wafer-unit steps take
   one draw per job (offset x wafers), so their spread is wider than per-wafer
   draws would give.
   Dispatcher `cqt` done 2026-12-11 (no schema change): earliest
   `QueueEntry::queue_deadline_t` first, FIFO otherwise; it acts only at a
   window's end step. On a 96 %-busy shared end tool it removes all
   violations (FIFO: 315 of ~480 P lots in 20 days) (test `the_cqt_rule_runs_lots_with_a_running_window_first`).
   CQT start control done 2026-12-11, schema 0.10.0:
   `QueueTimeLimit.max_lots` caps the lots between joining the start step's
   queue and tracking in at the end step; others wait in front of the queue
   (unseen by dispatchers), admitted by rank then arrival with their arrival
   time kept (test `start_control_holds_lots_before_the_window`: 946 of 1,311
   lots late without it, 0 with `max_lots` 1, same throughput). SMT2020 has
   no such column. Setup campaigns done 2026-12-11, schema 0.11.0:
   `SetupChange.min_runs` (SMT2020 `MINMAL NUMBER OF RUNS`); soft: the tool
   takes only lots keeping its state from the queue's top rank while any
   wait, else changes early; jobs count as runs (test
   `a_setup_campaign_keeps_the_state_for_its_minimal_runs`: 1 tool, X/Y
   alternating, 359 vs 239 lots shipped in 5 days). LTL dedication done
   2026-12-11, schema 0.12.0: `Step.dedicated_to` (earlier step, same group;
   SMT2020 `STEP FOR LTL DEDICATION`); a free tool takes the queue's foremost
   lot it may run, batch waits count only those, dispatchers see their top
   rank; groups without dedication run the old code path (tests
   `crates/wafertwin-sim/tests/dedication.rs`). The published workbooks
   give STEP FOR LTL DEDICATION at the earlier step pointing forward; the
   import read only backward ones and dropped all until 2026-12-14 (now
   either way, the later step gets `dedicated_to`; HVLM 18, LVHM 73,
   HVLM_E 29, LVHM_E 105). Same day: `Least Setuptime` ranking -> `ls` in
   groups with setups (none in HVLM besides the 3 avoidance groups);
   `check_matrix` compares `Setup_Matrix_*` with the setup changes (237 of
   238 agree, noted). Setup times are all constant in the workbooks.
   Missing: random transport times (fixed `transport_min` mode only).
   SMAT2022 done 2026-12-13 (`wafertwin_ingest::smat2022`, CLI `--smat`,
   py `run(smat=)`; workbooks from github.com/kwoo-lee/SMAT2022, public, no
   license: never commit, synthetic `smat2022_mini.xlsx` +
   `make_smat2022_mini.py`, real via `WAFERTWIN_SMAT2022`): mm -> m; Address
   = junctions, Rail = edges split at the ports (first EQPPort per tool ->
   `tool-{eqp}`, STOCKER `_INPORT` -> stocker `port-{eqp}`, first COMMIT ->
   `port-{eqp}` moved to nodes[0], the sim's line stocker); `port-{bay}` =
   0-length two-way link at the first (by rail name) node entered from an
   interbay; bays = box of rail nodes + tools; placements ordered with the
   group's busiest bay last (sim: last placement's bay); notes list ZCUs,
   LSTB/RSTB/UTB, other ports, COMPLETE, curve speeds (chord at vehicle
   speed), acceleration. CLI `place_unplaced` puts Delay groups in the bay
   of their most frequent placed predecessor. HVLM 90 days: generated
   layout 2,683 shipped / CT 781.1 h, SMAT rails 2,612 / 784.2, + 500
   vehicles 2,647 / 780.8 (move 2.9 min, utilization 7 %). Per-tool bays
   done 2026-12-13: `Tool.bay` (Some only for a tool outside its group's
   bay; those bays are added to `sim.bays` after the groups' ones, so
   goldens hold); at Done `lot.bay` = the tool's bay; intrabay out =
   tool port -> its own bay's port (in stays from the group's bay, where
   the queue is). HVLM: 2,663 / 775.5 h, with vehicles 2,664 / 780.8 h
   (tests `multibay.rs`). Rail speed limits done 2026-12-14, schema
   0.28.0: `AmhsEdge.max_speed_m_s`, `AmhsEdge::new`, `travel_m(v)` =
   length x v / limit when the limit is lower; `travel_path_m` (sim,
   travel_time_min, shortest_path_edges, RailState minutes) vs
   `shortest_path_m` (physical; layout flows); SMAT `MAX_SPEED` per link.
   HVLM 90 days: 2,662 / 780.3 h; 500 vehicles 2,642 / 784.7 h, move 3.17
   min (tests `crates/wafertwin-amhs/tests/speed.rs`). Rail blocking on
   HVLM (500 vehicles, spacing 1 or 2 m, 30 days, 9 s): blocked 0.0 min a
   move, utilization 5 %: ZCUs left out on purpose (nothing to resolve).
   Vehicle leg done 2026-12-14, schema 0.31.0: `Scenario.deliver_to_tool_bay`
   (CLI `--deliver-to-tool-bay`): at track-in on a tool with `Tool.bay`,
   `Lot.to_tool` set, `deliver` (vehicle request or move_draw),
   `Action::Delivered`; `Job.waiting` (end/prod_at infinite meanwhile;
   `pause_job` only records `paused_until`), last one: prod_at = max(start
   + setup, now + `Tool.own_in`, paused_until); state LOAD. HVLM 500
   vehicles: moves +17 %, 2,659 / 780.8 h vs 2,628 / 792.8 (tests
   `multibay.rs`). Free tool done 2026-12-15, schema 0.34.0:
   `Scenario.send_to_free_tool` (CLI `--send-to-free-tool`; validation:
   needs deliver_to_tool_bay, no bay_buffer): in `transport`, `aim` picks
   the nearest free far tool (`Tool.aimed` == 0) when none is free in the
   group's bay; `Lot.aim` -> `destination`, Arrive queues in that bay;
   `try_start` prefers the free tool in the head lot's bay; at track-in
   only lots not in `tool_bay(tool)` ride (`in_min`: own_in or intrabay
   in); flag off unchanged (goldens hold). HVLM 500 vehicles 90 days,
   seeds 0-2: moves 1.73 -> 1.64 M (seed 0), 2,625 / 790.9 h vs 2,624 /
   790.6 h. Pre-dispatch done 2026-12-15, schema 0.37.0:
   `Scenario.pre_dispatch` (CLI `--pre-dispatch`; needs deliver_to_tool_bay,
   not with send_to_free_tool / bay_buffer): `Sim::bind` in `transport`
   (groups with a tool in another bay get `has_dedication`; not super hot;
   LTL-dedicated lots only to their tool; skip down / in PM tools; ready =
   max(now + move_min, job end or waiting job's estimate + `Tool.bound_min`));
   `Lot.bound` (tool, minutes) + `aim`; `dedicated_tool` returns the bound
   tool first; `unbind` at track-in; `unbind_tool` at Fail /
   start_maintenance / start_pm (+ BatchTimeout now); rides as with
   send_to_free_tool. CLI setup now validates the Scenario. HVLM 500 veh,
   seeds 0-2: moves 1.72 -> 1.49 M, 2,662 vs 2,638 shipped, CT 791.7 vs
   790.3 h (tests `multibay.rs`).
   All four models done 2026-12-14 (90 days, FIFO; shipped / CT h):
   with LTL read (2026-12-14): HVLM gen 2,637/791.4, SMAT 2,620/786.9,
   +500 veh 2,628/792.8; LVHM 2,987/699.3, 2,949/699.9, 2,942/696.0;
   HVLM_E 3,538/711.7, 3,445/718.4, 3,444/716.7; LVHM_E 3,893/651.5,
   3,840/657.7, 3,792/663.5; moves ~3.16 min, vehicles 7-10 % busy. The `_E` SMT2020
   workbooks list engineering lots on `Lotrelease ... Engineering`
   (`engineering_lots`: type = lot name minus `_n`; interval = span /
   (lots - 1), lot_size = round(mean wafers), due = mean allowance; rows
   without either are skipped with a note; tests
   `engineering_lots_are_released_at_their_mean_interval`, fixture
   `smt2020_mini_e.xlsx`). LVHM_E's Lotrelease routes Route_Product_E1..3
   but its engineering sheet says Route_Product_1..3: we use Lotrelease's. Also
   done 2026-12-11: dispatchers
   spt/edd/cr (schema 0.4.0). On the example (10 days, due 1.5 x raw) EDD/CR
   cut the worst lateness to 389 min (FIFO 426, LIFO 1425). Delivery KPIs
   done 2026-12-11: `Kpis.delivery` (only with due dates, so the analytics
   parity cases are unchanged; due = release + `sim.due_allowances`, lot
   product from the id `{product}-L{n:05}`); the example is all on time at
   the default factor 3.0.
2. Recipes drive process times: done 2026-12-12, schema 0.13.0
   (`Recipe.time_min`, `wafer_time_min`; `SimInput.recipes`; job time from the
   batch's wafers; `Step.process_time_min` stays the planning value and is
   checked against it by `wafertwin_capacity::recipe_time_issues`, a spec
   issue past 10 % for a full batch; tests `crates/wafertwin-sim/tests/recipe_times.rs`,
   `crates/wafertwin-capacity/tests/recipe_times.rs`).
3. Maintenance policies: done 2026-12-12, schema 0.14.0, ADR 0007
   (`ConditionMonitoring`, `MaintenancePolicy` trait, registry group
   `maintenance_policies`, `wafertwin_sim::register`; events
   `condition_alarm`, `predictive_maintenance`; `GroupKpi.condition_alarms`,
   `predictive_maintenances`; tests `crates/wafertwin-sim/tests/condition.rs`,
   `crates/wafertwin-sensors/tests/averted.rs`). Example, 60 days, every type
   `lead_h` 4 / recall 0.8 / 1.5 h: failures 68 -> 17, CT 13.37 -> 12.45 h.
   Open: false alarms (roadmap 4), calibrating lead/recall from synthetic
   sensor alarms. APC done 2026-12-15, schema 0.35.0: `SensorSpec.apc`
   (`Apc` weight, max_correction) in wafertwin-sensors, not the sim: a
   job = a PROD segment; at a segment change c += w x mean(value -
   target) of its settled sound readings (clamped); value -= c in drift
   states; renewal resets c (tests `realism.rs` apc_*). Mini fab 60 days,
   all sensors: false alarms 49 -> 7/4/3 (w 0.05/0.1/0.3), detected 67 ->
   68/67/10 of 68, leads shorter. Calibrating monitoring under APC done 2026-12-15 (README; seeds 0-2,
   w 0.05: false maintenances 52/33/56 -> 7/6/10, CT predictive
   12.57/12.47/12.52 -> 12.39/12.38/12.40 h; with PM 12 h predictive-pm
   = predictive within noise under APC, its gain was absorbing false
   alarms; w 0.1 no better). APC correction alarms done 2026-12-15,
   schema 0.38.0: `Apc.alarm_correction` (alarm `{sensor}:apc`, value = c,
   once per renewal: re-arming below it chattered); fix: no update for a
   job ended DOWN (an alarm at the failure counted false), renewal reset
   before the job update. Mini fab w 0.1, 20 % of drift_to_failure,
   seeds 0-2: detected 67/76/79 -> 68/79/81, false maintenances 4/6/10 ->
   21/22/19, CT unchanged; tool offsets (CMP slurry_flow ~ -16) need the
   threshold above them. Baseline done 2026-12-15, schema 0.40.0:
   `Apc.baseline_jobs` (needs alarm_correction; sensors `apc_jobs` /
   `apc_base`, reset at renewal; the update that sets it raises none;
   value = change). Mini fab w 0.1, 20 %, base 10, seeds 0-2: false
   maintenances 21/22/19 -> 7/8/11, detected 68/79/81, failures left
   0/2/0; 10 % + base 5: leads 4.2-7.6 h, 24-32 false. Process drift
   and APC in the sim done 2026-12-16, schema 0.47.0, ADR 0009 (amends
   0002/0003): `EquipmentType.drift` (`ProcessDrift` rework_per_day,
   max_rework 0.5, apc); `Tool.renewed_at` (Repair, MaintEnd, PmEnd),
   `Lot.drifted_on` (step, tool) at track-in on drifting tools; at a
   `rework_to` step p = min(base + max added over the loop's tools,
   max(base, cap)); with any drift a loop without probability is kept
   (`any_drift`); event value = p. Not a sensor's `apc`, no settings
   written (tests `crates/wafertwin-sim/tests/drift.rs`). Mini fab 60
   days, METRO 2 % -> S06, 1 %/day on LITHO/ETCH/CVD/CMP, seeds 0-2:
   reworks 35 -> 281, CT 13.58 -> 14.46 h; APC 0.5/0.9 13.95/13.65 h;
   PM 2 h every 168/72/24 h 13.91/13.96/14.52 h (no drift 13.70/13.90/
   14.49); shipped 1,586 throughout. Fixture helper for
   `python_schemas.json`: pydantic `model_json_schema()` + `$id` +
   `x-wafertwin-schema-version`, json indent 1, ASCII. Drift-based PM
   done 2026-12-16, schema 0.48.0: `Maintenance.at_drift` (exactly one of
   every_h / every_wafers / at_drift; needs `drift`); sim `renew()` (Repair,
   MaintEnd, PmEnd: renewed_at, `Tool.renewals` += 1, drops due drift
   plans, `schedule_drift_pm` -> `Action::DriftDue {renewal}` at
   `ProcessDrift::days_to`); `pm_now` shared with PmDue; capacity
   `pm_uptime` every = days_to x 24 + duration. Mini fab 5 seeds, 2 h PM:
   no PM 14.78 h; every 120/168/240 h 14.13/14.15/14.17; at 0.03/0.05/
   0.07/0.10 14.13/14.11/14.17/14.25 (PMs 136/71/41/19); APC 0.5: weekly
   14.02 (72 PMs), at 0.03 13.98 (51), better on every seed. HVLM 90
   days, seeds 0-2 (README; 14 litho loops; drift 1 %/day on
   Litho_FE_*/Litho_BE_*, Python sim ~45-70 s a run): reworks 207 -> 667
   with CT unchanged (786.7 / 784.6 h, spread +/- 4); weekly PM replaced
   by at_drift 0.07: litho PMs 1,451 -> 833, 2,710 shipped / 778.9 h on
   every seed (PM time saved; failures renew too). SMT2020 HVLM workbook
   re-downloaded from the SMAT2022 repo (raw.githubusercontent.com
   kwoo-lee/SMAT2022 `General Data/dataset 1`) into the scratchpad.
   Renewing PM done 2026-12-16, schema 0.49.0: `Maintenance.as_good_as_new`
   (start_pm: life += 1 voids the pending Fail/Alarm, `renew_at_pm_end`
   draws a TTF at PmEnd; only with failures and can_fail; tests
   `crates/wafertwin-sim/tests/renewal.rs`). Mini fab 5 seeds, Weibull
   types, 1 h PM: failures 45.4 -> 29.4/17.6/13.0/10.4/6.0/2.4 at
   168/96/72/48/24/12 h, CT best 13.63 at 72 h (none 13.69). HVLM litho
   Weibull 2 + drift: weekly 787.1 h (renewing 783.6, failures 1,132 ->
   639), at_drift 0.07 / 0.05 renewing 777.3 / 777.4 h (PMs 862 / 1,362,
   failures 755 / 584), better on every seed. SMT2020 litho failures are
   exponential. Imperfect PM done 2026-12-16, schema 0.50.0:
   `Maintenance.restoration` (Kijima I; `restored_share()`; not with
   as_good_as_new); `Tool.age0_h`/`born_at` (failure clock), `reborn(tool,
   now, age)` at Repair/MaintEnd (age 0) and PmEnd (age left);
   `sample_residual_ttf_h` (age 0 or exponential = `sample_ttf_h`, else
   conditional Weibull via 1 - random(), as weibullvariate). Tests
   `renewal.rs`, `crates/wafertwin-equipment/tests/residual.rs`. Mini fab
   5 seeds: r <= 0.5 never beats no PM (13.69 h); r 0.75/1 best 13.63 h
   at 72 h. HVLM litho Weibull 2, r 0.5: weekly 782.0, drift 0.07 778.8,
   0.05 780.3 h: noise; after the fixes of 2026-12-17 786.4 / 781.1 /
   778.2 h, drift better on every seed. Failure model fit done 2026-12-17 (no schema
   change): `wafertwin_analytics::fit_failures(events, key_of)` ->
   `FailureFit` (reliability.rs; stretches per tool: first event /
   Repair -> age 0, `predictive_maintenance` before a PM -> age 0 at its
   end, PM -> (1 - r)^n with n back-to-back PMs; clock stops in PMs; a
   failure shown during a PM counts the PM time; censored at PM start and
   the last event; scale profiled out, shape by golden section on ln k in
   0.05-20, r on a 50-step grid + golden; CIs by bisection at chi2/2
   1.92); py `analytics.fit_failures`, `_engine.fit_failures`. Tests
   `crates/wafertwin-analytics/tests/reliability.rs` (fits within the
   intervals; 24 tools 6 seeds: r 0.501, k 3.01). Fixed with it in the
   sim: PmEnd reborns before `release_tool` (back-to-back PMs restored
   from age 0), Repair/MaintEnd `restart_clock` (age 0, born_at now)
   before handing on and `reborn_unless_pm` after (a restoring PM started
   at the repair draws at its end; a failure got through during it);
   goldens hold (test `renewal.rs`
   `a_restoring_pm_after_a_repair_starts_from_the_repaired_tool`). HVLM
   seeds 0-2, litho r 0.5: pooled r 0.52/0.54/0.50, k 2.05/2.03/1.92;
   r 1: k 2.14/2.20/1.96 (bound leans high); exponential groups: shape
   1 inside 90 % (non-restoring PMs keep the sim's clock running).
   Sensor link done 2026-12-17, schema 0.51.0: `ProcessDrift.sensor` +
   `sensor_change` (together, change != 0; the linked sensor's own
   aging_per_day must be 0, checked in EquipmentType validation and
   `sensors_for`, `SensorError::DriftSensor`): `sensors_for` sets its
   aging = rework_per_day x change; `drift_apc_shares(index, tools)` ->
   `ApcShare` (EWMA on the ageing alone per segment, at the segment's
   middle; reset at renewals; no update when the state after is DOWN;
   share = 1 - corrected / raw, duration-weighted); py
   `sensors.drift_apc_shares` (tests `crates/wafertwin-sensors/tests/drift_link.rs`:
   within 0.01 of the corrected readings). Mini fab drift study, seeds
   0-2, weight 0.05/0.1/0.3: apc 0.74-0.98, reworks 281 -> 69/53/39, CT
   14.46 -> 13.70/13.64/13.60 h (no drift 13.58); one recalibration
   round moves shares <= 0.03. APC lag done 2026-12-17, schema 0.52.0:
   `ProcessDrift.apc_lag_days` (not with apc; core now uses `libm` for
   exp/log in `added` / `days_to`; no lag: same formula, goldens hold),
   `ApcShare.lag_days` (`lag_of`: bisection on ln L so sum d L (1 -
   e^{-t/L}) = (1 - share) sum d t; ~ job gap / weight). Mini fab, seeds
   0-2, w 0.05/0.1/0.3: reworks share 69/53/39 vs lag 59/46/37, CT
   13.70/13.64/13.60 vs 13.66/13.61/13.59; at_drift above the level never
   due (tests `drift.rs` apc_as_a_lag_*, `drift_link.rs`). HVLM recheck
   2026-12-17 (README; litho Weibull 2, r 0.5, sensor `overlay` linked,
   APC w 0.1 / 0.02 calibrated per seed: lag ~0.7 / ~3.4 d): weekly 782.1
   / 788.8 h, at_drift 0.05 (never due: weekly PM dropped) 780.8 / 781.7,
   triggers below the level more PMs, no gain; share model 777.9 / 777.5.
   The drift-PM gain on HVLM is the weekly PM's tool time, not drift.
   Drift-aware tool choice (free tool renewed last) tried 2026-12-18, not
   kept (README): mini 298 -> 283 reworks without PM/APC, none with;
   HVLM 784.6 -> 789.8 h. PM interval search done 2026-12-18 (no schema
   change): `wafertwin_cli::tune_pm` (src/pm.rs; `PmTuning` types,
   factors, max_loss, seeds, min_gain, passes, confirm_seeds; `scale_pm`;
   coordinate search by PM hours, feasible vs the PMs as given;
   `Setup::input_with` equipment; `run_once` takes equipment; `ci95_of`),
   CLI `tune-pm`, py `_engine.tune_pm` (tests `tests/tune_pm.rs`,
   `test_tune_pm_searches_pm_intervals`). HVLM exposure (Weibull 2, r 0.5,
   drift): 3 seeds 786.4 -> 772.4 h, confirmed on 5 seeds 784.8 -> 777.0;
   5 seeds + min gain 0.5 % one change, confirmed nothing. Non-restoring
   PMs are pure downtime in the sim: the search drops them.
   Adaptive seeds done 2026-12-18 (no schema change): `Tuning.max_seeds`,
   `PmTuning.max_seeds` (CLI `--max-seeds`, py `max_seeds=` after
   `progress`); paired by seed (`paired_difference`, `clear_of`), N more
   seeds to the trial, the reference and the given/none run while the
   95 % interval holds the threshold; tune-pm keeps only clearly better
   (upper bound < -min_gain x best), drops unclear at K; confirmation
   from the most seeds used. HVLM exposure, 3 -> 15 seeds: 492 runs (fixed
   129), kept FE_92 x 1.5, BE_110 x 0, FE_111 x 0, confirmed -6.1 +/-
   5.1 h paired; min gain 0.5 % keeps nothing (483 runs). Futility stop
   tried 2026-12-19, not kept (README: stop when the mean is within F x
   the half-width projected to K, reject only; tune-pm 490 -> 151 runs
   but drops the ~1 h gains, CT +0.9 vs -6.1 h; tune-joint 1,110 -> 414
   runs, limit 228 vs 124.5 h, CT -5.9 vs -71.7 h).
   Joint search done 2026-12-18 (no schema change): `tune_joint`
   (src/joint.rs; `JointTuning` pm/release/rounds 2/confirm_seeds,
   `JointTrial` Baseline/Pm/Release, `JointRound` limit_before, pm
   Option (named types without plans left skip), release; `JointTuned`,
   `JointConfirmed` baseline/limit_alone/best), `target_shipped` on
   `Tuning`/`PmTuning` (absolute; adaptive: one-sample ci95 vs it),
   `release_trial`, `Options.equipment` applied at the end of `setup`
   (after capacity and layout), `equipment_from_json`, CLI `tune-joint`,
   `--equipment`, py `tune_joint`, `equipment=` (tests
   `tests/tune_joint.rs`, `test_tune_joint_searches_pms_and_the_limit_in_turn`).
   HVLM exposure, workload: 3 seeds 114.2 h, confirmed -2.3 % shipped
   (too few); 3 -> 15 seeds 119.2 h, confirmed shipped -0.0 %, CT -88.5
   +/- 11.9, lead +14.4 +/- 11.9 h; limit alone at 119.2: -0.9 %, CT
   -80.6, lead +24.5 h. Paired targets done 2026-12-18 (no schema
   change): `Tuning`/`PmTuning.target_by_seed` (`seed_gap`,
   `check_targets`), `JointTuning.baseline_seeds` (baseline on max of it,
   seeds, max_seeds; per-seed target = baseline_k - loss x mean); CLI
   `--baseline-seeds`, py `baseline_seeds=`. HVLM adaptive paired 124.5
   h, confirmed +0.6 %, CT -71.7, lead +17.6 h (119.2 short by 4 lots on
   15 seeds; the 3-seed target 2,630 was lenient); an unpaired 15-seed
   target vs 3-seed trials rejected the spec itself. PM clock done
   2026-12-19 (no schema change): `wafertwin_analytics::PmClock`
   (Stops default | Runs), `FitOptions` (`with`), `fit_failures_with`;
   py `pm_clock=`. Shape 3, 8 h PM / 48 h, no restoration: stops k 3.43,
   scale 82/112, r 0.22; runs k 2.99, scale 112, r 0 (test
   `a_pm_that_restores_nothing_ages_the_tool_when_its_clock_runs`); 8 h /
   24 h still k 3.78 (failures during a PM show at its end). HVLM: no
   difference (PMs ~5 %). Interval-censored failures done 2026-12-19:
   `Stretch.pm_h` (failure in Clock::Pm), `Sums` (a to x0, d = x^k -
   x0^k), `Data::theta` (geometric bisection on the score; closed form
   without such failures, same bits), `math::expm1`. Runs: 24 h k 3.13,
   16 h k 2.97 / scale 112 (test
   `a_failure_shown_at_a_pms_end_was_due_somewhere_in_it`); HVLM
   exponential groups 1 inside 207/226 (stops 204). Known restoration
   done 2026-12-19 (no schema change): `FitOptions.restoration`
   (Option, clamped, NaN = fitted; fixed: no restoration_ci95, shape
   interval at that r), py `restoration=` (ValueError outside [0, 1]).
   Cause of the short coverage: r not identified at k = 1 (Davies),
   misses both sides; fixed r 0: 218/226 runs, 217 stops (test
   `a_known_restoration_gives_the_shape_interval_its_coverage`).
   Ageing test done 2026-12-20 (no schema change): `FailureFit.ageing_p`
   (serde default; signed root of 2 (ll - ll(1, r)), p = erfc(z/sqrt 2)/2,
   `math::erfc`); HVLM runs, r 0: exponential p < 0.05 12/226 (fitted r
   19), litho 21/21 (test `wear_out_gives_a_small_ageing_p_*`).
   PM plans done 2026-12-20 (no schema change): `plan_pm(fit, options)`
   (src/pm_plan.rs; `PmPlanOptions::new(mttr_h, pm_h)` restoration
   (None: fit's, else 1), pm_clock, alpha 0.05, cycles 20,000 scales,
   seed; Monte Carlo of one tool, CRN, grid 0.05-5 scales + golden;
   `skip_missed`: PMs due while down done once; advice pm / no_gain /
   no_ageing / no_fit), py `analytics.plan_pm`. Test tool shape 3, 8 h
   repair, 1 h PM: 0.967 vs sim 0.970. HVLM litho: all no_gain, CT
   -8.1 +/- 2.4 h (5 seeds) vs tune-pm -9.3 +/- 8.4 (tests
   `reliability.rs` *planned_pm*, *no_plan*).
   Warm start done 2026-12-20 (no schema change): `PmTuning.from_plan`
   (CLI `--from-plan`, py `from_plan`): `planned_factors` (one sim with
   events at opts.seed; per type the most frequent time plan's
   restoration: as_good_as_new 1 / restoration r stops / none 0 runs;
   fits per (r, clock) keyed by equipment type; factor = every_h / that
   plan's, 0 for no_gain/no_ageing, 1 for no_fit or wafer plans) tried
   as `PmTrial.planned` via the shared `decide`, then factors x start;
   `PmTuned.plans`; joint counts a kept plan as a PM change. HVLM:
   `--passes 0` 7 runs, -12.2 +/- 3.9 h confirmed (tests `tune_pm.rs`
   *plan*). Wafer PMs done 2026-12-20: `wafer_rates` (track-outs x
   product lot_size, lot id up to `-L`, default 25; / tools / last event
   h), main plan = fewest hours, `PmTuned.wafers_per_h`; HVLM all types
   passes 0: 88 no_ageing, 17 no_gain, CT -170.6 h (model: SMT2020 PMs
   restore nothing; test `a_plan_counts_wafers_*`).
   Downtime done 2026-12-20 (no schema change): `downtime_costs`
   (src/downtime.rs; `Cause` Pm | Failures, `remove`: PM plans by time
   or wafers dropped, failures = mtbf_h None; cases = all types (when > 1)
   + each type per cause; jobs (case, seed) flat in thread chunks via
   `run_once`; costs = paired base - without (CT), without - base
   (shipped); sorted cause, all first, CT desc), CLI `downtime`, py
   `_engine.downtime` (tests `tests/downtime.rs`). HVLM 10 seeds: PMs all
   +172.6 h, types ~1.5 h each, additive; failures all +3.0 +/- 4.8 h,
   shipped -69.6 +/- 38.1 (open: removing failures lowers output, also
   alone on Planar_BE_75, WE_FE_108, DE_FE_86, TF_FE_104, Diffusion_FE_120).
   Explained 2026-12-20: all tools start with PM counters at 0, so a
   group's PMs fall due together (Planar_BE_75: all 20 tools in a 17 h
   PM at once); failures shifted them apart. `Scenario.pm_stagger`
   (schema 0.53.0, CLI `--pm-stagger`, py `pm_stagger`): tool k of n
   starts k/n into each counter (`wafers_since_pm`) or time PM interval
   (first due first_h - k/n x every, + every if <= 0); off: unchanged,
   goldens hold (tests `crates/wafertwin-sim/tests/stagger.rs`). HVLM 10
   seeds: 2,684 / 785 h -> 3,030 / 716 h; failures all +55.0 h, 205
   lots, no row negative; PMs all +103.2 h (types sum 37.6 h). PM
   searches staggered (README): all-types plan -103.6 h (was -170.6),
   litho plan -6.5 +/- 9.5 h (was -12.2), litho tune-pm -2.7 h.
   Staggered HVLM (README, 5 seeds; off by default, decided 2026-12-21):
   90 days 3,035 / 717.3 h (together 2,669 / 786.7), tune 135.8 h; 360
   days 16,604 / 1,187 h (15,244 / 1,622), tune 154.6 h (183.9), 192 h
   ships 16,948 with lead 1,152 h. tune-joint staggered (README, litho,
   3-15 seeds paired, confirmed 5): 130.0 h, CT -51.5 +/- 9.0, lead +3.9
   h (26 min); `--from-plan` (2026-12-21, CLI flag + py `from_plan`,
   sets `JointTuning.pm.from_plan`; test `tune_joint.rs`
   each_round_can_start_*) 124.5 h, CT -60.0 +/- 7.2, lead +7.9 h (12 min).
   `wafertwin fit` done 2026-12-22 (no schema change): src/fit.rs
   `FitRun` (fit, plan, mttr_h, pm_h, plan_restoration, alpha, cycles,
   seed), `fit_events` -> `Fitted` {events, span_h, keys: `KeyFit` fit,
   down, plan}, `read_event_file` (parquet / jsonl / folder),
   `pm_clock_of`; analytics `down_times` (down_times.rs; `DownTimes`;
   PM = state PM to the next state, predictive left out, running at the
   end not counted), `par_map` (fits per key on threads; CLI plans too);
   py `analytics.down_times` (tests `crates/wafertwin-analytics/tests/down_times.rs`,
   `crates/wafertwin-cli/tests/fit.rs`). HVLM 90 days staggered: litho
   shape 2.22 / r 0.50, exponential 1.09 (17 of 98 p < 0.05; runs + r 0:
   9), mttr seen / spec median 1.01; 41 -> 12 s. `--select` done
   2026-12-22 (no schema change): analytics select.rs
   `select_failure_models` (4 candidates stops/runs x fitted/0, AIC
   params 2 + fitted r with PMs; stopped ones get aic None when
   `FailureFit.failures_in_pm` > 0; first of equal wins), `FitRun.select`,
   `KeyFit.pm_clock/chosen/candidates`, py `select_failure_models`
   (tests `crates/wafertwin-analytics/tests/select.rs`). Without the
   in-PM rule stops won everywhere (no survival paid in PMs). HVLM
   seeds 0-2: exponential p < 0.05 39 -> 27 of 294, CI holds 1 257 ->
   267; litho 21 -> 20 aged, 6 of 21 pick stops r 0. Setups in
   `downtime` done 2026-12-22 (no schema change): `Cause::Setups`
   (`Setups` states + step_time per type from the routes; remove =
   setup_changes replaced by `{to: state, 0 min}` per state, as an exact
   from -> to entry would win over a from-less one; needs a timed
   setup), default causes all three (test `downtime.rs`
   setup_times_*). HVLM staggered 10 seeds: all +34.0 +/- 3.8 h, 124
   lots; Implant_132/91/128 +10.4/8.5/8.3 h, the rest within 1.2 h.
   Campaign search done 2026-12-22 (no schema change): `PmTuning.knob`
   (`Knob::PmIntervals` default | `Campaigns`: `tunable`, `scale`,
   weight = tools x setup min of changes with min_runs > 1;
   `scale_campaigns` rounds, at least 1; from_plan refused; a factor
   scaling to equipment already tried in the visit is skipped), CLI
   `tune-pm/tune-joint --campaigns`, py `campaigns=` (tests
   `tune_pm.rs` *campaign*). HVLM: under `ls` bit-identical for every
   factor (ls already keeps the state); `--dispatch fifo`: no campaign
   1,095-1,480 shipped, best 21/21/10.5 runs 2,999 / 718.4 h vs 2,770 /
   761.1, confirmed -42.0 +/- 6.0 h, ls 3,030 / 713.3 h.
   Queue wait limit for `ls` tried 2026-12-22, not kept (README: forcing
   the setup change of a lot waited M min splits ls's runs; HVLM CT
   713.3 -> 727.1 / 717.3 h at 480 / 720 min, waits longer; helps only
   with rare setups on one tool). Dispatcher `lsm` done 2026-12-22 (no
   schema change; `QueueEntry.setup` from the step at enqueue, py
   `QueueEntry.setup`; `LeastSetupMostLots`: ls while a lot needs no
   setup, else most lots per state, least setup min, queue order; test
   `dispatch.rs` lsm_*): HVLM 10 seeds paired lsm - ls +0.9 +/- 3.0 h,
   +0.7 +/- 13.1 lots: no gain, kept as a rule. `wafertwin improve` done
   2026-12-22 (no schema change): downtime.rs `improve_line`
   (`ImproveOptions` types/levers/seeds, `Lever` Tool | Setups(f) parsed
   `tool`/`setups`/`setups:F`, `Gain`, `Improvement`; Tool: count + 1 and
   a copy of the group's last placement as `{group}-{nn}` free id; Setups:
   matrix and step setup_min x f, campaigns stay); shared `run_paired`
   over `Variant` (routes/groups/line/equipment), `run_input` in lib.rs;
   py `_engine.improve` (tests `tests/improve.rs`,
   `test_improve_weighs_*`). HVLM staggered 10 seeds: implanters tool
   +4.8/4.7/3.7 h (132/91/128), setups x 0.5 +6.3/4.6/5.4, x 0
   +11.9/8.8/7.5; all 106 types: clear only Planar_FE_77 +10.5 +/- 3.3
   and the implanters. Levers `repairs:F` (mttr_h x f, needs failures)
   and `pm:F` (duration_h and duration_offset_h x f, needs a PM), F > 0,
   `Lever::scale`; default all four at 0.5. HVLM: Planar_FE_77 pm 0.5
   +9.0 +/- 4.1 h (tool +10.5), repairs +2.8; all 105 types: pm clear on
   3 (sum 46.7 h), repairs on 1 (sum 15.0 h). Combinations done
   2026-12-22: `ImproveOptions.combos` (Vec of (type, Lever)), CLI
   `--combo T=L+T=L` (`parse_combo`), py `combos=`; `pull(s, variant, id,
   lever)` applies on top (tool twice = two tools); parts run alone
   (deduped; only them without types/levers); `Combo` gain,
   `parts_cycle_time_h`, `interaction_h` (per seed together - sum of
   parts, `mean_ci`). HVLM: PM77 pm 0.5 + implanter setups 0.5 +26.9 +/-
   2.1 h (parts 25.2, +1.7 +/- 9.6); 4 tools +22.4 (-1.2); PM77 tool + pm
   +10.3 (-9.2 +/- 4.5: same group overlaps). Greedy build done
   2026-12-23: `ImproveOptions.greedy` (max kept; CLI `--greedy N`, py
   `greedy=`), `build_greedy` (gains clear alone in gain order, `pull` on
   the set's `Variant` clone, `run_paired(.., known: Some(set runs))`,
   kept when added > its 95 % half-width), `GreedyStep`, `greedy_set()`.
   HVLM: kept PM77 tool, setups x 0.5 on Implant_132/128/91, Implant_128
   tool: +32.2 +/- 4.2 h, +91 lots; PM77 pm left (-0.2 after its tool).
   Costs done 2026-12-23: `ImproveOptions.costs` (BTreeMap "LEVER" |
   "TYPE=LEVER", LEVER kind or name with factor; `cost_of` most specific
   first; `check_costs`: needs greedy, every case costed, >= 0), `budget`
   (skip a lever over it, try cheaper); order by gain / cost (0 first);
   `GreedyStep.cost`, `greedy_cost()`; CLI `--cost`, `--budget`, py
   `costs=`, `budget=`. HVLM tool 10 / halving 2: five halvings for 10,
   +29.9 +/- 3.9 h; tools add nothing after them (budget 10 = 20).
   Re-tuning done 2026-12-23: `ImproveOptions.tune: Option<Tuning>`
   (needs greedy; seeds = improve's, no adaptive), lib `tune_on(&Setup)`
   + `uncontrolled` split out of `tune_release_with`; `tune_set`: tune
   the given line, then the greedy set's `Variant` written into the
   Setup with `target_by_seed` = given no-control shipped - loss x mean;
   `TunedSet` given/with_set, `lead_time_saved`/`cycle_time_saved`
   (paired best runs); CLI `--tune`, `--max-loss`, `--tolerance`, py
   `tune=`. HVLM priced set: best lead 715.2 (192 h) -> 685.7 h (none,
   3,113 shipped); tightest 109 h: CT 616, lead 713. 360 days (README,
   10 seeds): given 16,603 / 1,179.4 h; unpriced set +92.6 +/- 9.3 h,
   +422 lots, priced +88.9, +394; parts add up; Planar_FE_77 tool +61.1,
   pm 0.5 +57.3 (backlog grows), implanters' setups +5-9 h. Searched
   again over 360 days (README; screen 3 seeds 27 min, greedy 6 types 10
   seeds): Planar_FE_79 new (+40 alone, pm 0.5 +66.9 after PM77's tool);
   unpriced set 8 levers +181.7 h / +1,053 lots, priced (cost 42) +185.9
   / +1,074; two planar PM halvings (cost 4) +126.4 h. `--tune
   workload` on it: given best 192 h 16,934 / CT 876 / lead 1,148 h;
   set best none 17,677 / 993.5 h; lead saved 154.5 +/- 11.4 h.
   WIP (README; released 5,151 / 90 d fixed, 5 seeds): given ships 88.5 %
   a quarter once full, WIP +590/quarter (2,118 -> 3,998); set WIP 1,952
   -> 2,912, growth +495/+275/+190, last quarter 96.3 %.
   `--base` done 2026-12-24: `ImproveOptions.base` (`with_base` pulls
   into the Setup before everything, `apply` shared with `tune_set`,
   which pulls it too), CLI `--base`, py `base=` (tests `improve.rs`
   a_base_*). `wafertwin_cli::threads()` = env `WAFERTWIN_THREADS` else
   available_parallelism, used by every CLI search (360-day HVLM on 32
   threads OOMed while other processes held 10 GB). HVLM on the priced
   set: screen flat (max +16.8 +/- 15.5 h); greedy 8 types 10 seeds:
   Dielectric_FE_130 tool, Planar_BE_75 pm 0.5, Implant_90 tool,
   Planar_FE_77 tool +47.4 +/- 8.6 h, +206 lots. `--tune workload` on
   it: no limit best on both lines (993.5 / 946.0 h lead); tightest
   154.6 / 618.4 h (other bottleneck group); WIP ~2,700 at the end.
   Release plan scaled (README, both sets, 5 seeds, 270/360 d): last
   quarter shipped / released 96.4 / 98.2 / 100.2 / 100.5 / 99.7 % at F
   1 / 0.97 / 0.95 / 0.92 / 0.90; CT 940 / 861 / 809 / 741 / 711 h: the
   line keeps up with 95 % of the plan. `wafertwin keep-up` done
   2026-12-24 (src/keep_up.rs; `KeepUp` seeds/from_h (0.5 horizon since 2026-12-25)/slack
   0.005/step 0.05/tolerance 0.01/max 1/min 0.5/base; `rate_run` counts
   window releases/ships from the stream, `wafer_starts_per_month` x F in
   the SimInput products only; step down then bisect; py
   `_engine.keep_up`; tests `tests/keep_up.rs`). HVLM 360 d 5 seeds: given
   0.919, priced 0.950, both 0.956 (2 min each, windows = the manual
   table). Shipped objective done 2026-12-24: `ImproveOptions.objective`
   (`Objective` CycleTime | Shipped; sort, greedy filter / per-cost /
   keep), `GreedyStep.added_shipped(_ci95)`, `Options.release_factor`
   (wsm x F at the end of setup, > 0), CLI `--objective`,
   `--release-factor`, py `objective=`, `release_factor=` (tests
   `improve.rs` shipped_objective, `keep_up.rs` release_factor: 2 x 0.5 =
   same runs). HVLM: planar FE_79/77 PMs, Dielectric_FE_130 PMs,
   Implant_128 setups, Planar_BE_75 repairs, all x 0.5, cost 10: +1,003
   lots, keep-up 0.956 at 360 d. 540-day check 2026-12-25 (seeds 5-14,
   window 270-540 d): keep-up given 0.894, halvings 0.944, priced 0.944,
   both 0.963; capacity at 1.0 halvings - priced +53 +/- 65 lots, both -
   halvings +99 +/- 80. A 90-day window's ratio varies ~+/- 1 %: do not
   read 0.950 vs 0.956; use half a long horizon. Intervals done
   2026-12-25: `KeepUp.max_seeds`, `RateTrial.ci95` (ratio estimator, `ratio_ci`)
   / `clear`, `KeptUp::clearly_kept` / `clearly_over`, CLI `--max-seeds`,
   py `max_seeds=` (after `progress`). HVLM five halvings, 4 -> 16 seeds,
   seeds from 5 / 100: 540 d 0.9375 / 0.919 (clear 0.925 / 0.900), 360 d
   half window 0.9125 / 0.919 (0.9125 / 0.900), 360 d last quarter clear
   nowhere below 1.0; not 0.944. `KeepUp.confirm_seeds` (0 or >= 2;
   `KeptUp.confirmed`, `confirmed_kept`; factor found + clearly kept, once
   on seeds after max(seeds, max_seeds)). 360 d, 20 later seeds: halvings
   0.900 (0.9125 clear on 4 search seeds, not confirmed), given 0.894:
   the improved line saturates slowly (98.5 % at 0.95 vs 94.7 %), so
   compare lines by lots at one plan, not by the factor. `load-curve`
   done 2026-12-25 (src/load_curve.rs; `LoadCurve` factors/lines/seeds/
   from_h/slack/base; `LoadPoint` trial + added_shipped,
   saved_cycle_time_h, saved_wip paired vs `AS_GIVEN`; `rate_jobs` shared
   with keep_up; py `lines={name: levers}`; tests `tests/load_curve.rs`;
   mini fab overloaded: the bottleneck is IMPLANT). HVLM 360 d seeds
   300-309: priced - halvings +133 +/- 64 lots at 0.95, +49 +/- 84 at
   1.0: equal at the full plan only. Searched at 0.95 2026-12-25 (README;
   `improve --release-factor 0.95`, checked on seeds 400-419): cost-10 set
   (planar FE_77/79 pm + implanters' setups) - five halvings -4 +/- 38
   lots, -8 +/- 6 h; the two planar PMs (4) give most of the lots; + EPI_38
   tool (20) is within 27 +/- 31 lots / 14 h of the priced set (42).
   `improve --confirm-seeds` done 2026-12-25 (no schema change):
   `ImproveOptions.confirm_seeds` (0 or >= 2, needs greedy),
   `confirm_greedy` (kept levers stacked on seeds after `seeds`,
   `greedy_step` shared with the build), `Improvement.confirmed`:
   `ConfirmedSet` steps (`kept` = clear there), `set()`, `cost()`,
   `trimmed` (`TrimmedSet` + `lost_*`, only when some but not all hold);
   py `confirm_seeds=` (tests `improve.rs`). HVLM 0.95: 7 of 7 and 3 of 3
   confirmed on 20 seeds, set 128 -> 124 h. `--budgets` done 2026-12-26
   (no schema change): `ImproveOptions.budgets` -> `Improvement.curve`
   (`budget_curve`: `build_greedy` per budget with the shared run cache
   `Seen`; worse than the budget before -> its set; `SetGain` more_* vs
   the budget before; confirmed on the confirm seeds), py `budgets=`,
   `curve` (test `improve.rs` each_budget_*). HVLM 0.95, h saved at 4 /
   10 / 20 / 30: 70 / 99 / 117 / 124. Depths done 2026-12-26 (no schema
   change): several factors of a lever in the greedy build replace each
   other on a type (were stacked): `Lever::same_kind`/`factor`,
   `GreedyStep.replaces`, `set_of` folds steps into the set, `pulled`;
   rank = (gain alone - held's) / (cost - held's), only deeper and gaining
   more alone; an upgrade does not count against `greedy`; one factor per
   lever: output byte-identical (test `improve.rs` a_deeper_cut_*).
   HVLM 0.95, x 0.75/0.5/0.25 for 1/2/4: 56 h at 2 (was 37.5), 134.5 h /
   +654 lots at 26 without a tool (was 124 at 30 with two); planar PMs
   past x 0.5 +1.3 +/- 5.1 h; EPI_38 PMs x 0.25 +13.5 h for 4.
   `--price-factors` done 2026-12-26 (no schema change):
   `ImproveOptions.price_factors` (needs budgets) -> `Improvement.prices`
   (`priced`: options per kind x factor, no confirming),
   `price_shares(i)`; `Tried` keyed by `set_key` (tools in order, cuts
   sorted) (test `improve.rs` the_sets_are_built_again_*). HVLM 7 prices:
   planar PMs, implanters' setups robust from budget 10, EPI_38 PMs /
   tool 5 / 0 at 20, 4 / 3 at 30. Pool done 2026-12-26: `curves` runs all
   builds (budgets x prices) first, then `choose` takes per budget the
   best affordable of `Tried.kept` (sets a build kept; best mean),
   `BudgetPoint.own_build`; `confirm_curve`; `Tried.runs` starts with the
   single levers' runs. HVLM: 19 of 49 from another build; budget 20
   given: 18 spent, 121.8 h (own 117.9) on later seeds. Split PMs done
   2026-12-26 (no schema change): `Lever::Split { parts, extra_h }`
   (`split:N:H`, default 2 and 0, not a default lever): every_h /
   every_wafers (rounded, share follows) / first_h / durations by the
   share, + extra_h, restoration 1 - (1 - r)^share; renewing and at_drift
   PMs whole, types with drift None; `splits_last` pulls splits after the
   cuts (tests `improve.rs` split_*, half_of_a_long_*). HVLM 0.95, 20
   seeds, planar pair: 4 parts +9.1 h, + 1 h a part -70.0, pm:0.75 +56.5;
   EPI_38 4 parts = pm:0.5.
   Merged PMs done 2026-12-26, schema 0.54.0: `EquipmentType.pm_merge`
   (`PmMerge::new(window, saved_h)`), sim `joining_pms` in `start_pm`: due
   plans + plans with duration_h <= the longest due one and <= window of
   their interval left; stop = longest + sum max(0, h - saved_h); early
   time plan: pm_next = now + every, the old `PmDue` is stale (pm_next !=
   now); restorations compound; at_drift only once due; capacity counts
   PMs apart (`fit_failures` sees one PM a stop). `Lever::Merge`
   (`merge:W:H`, default 0.2 and 0, needs 2 plans; `deeper_than`) (tests
   `crates/wafertwin-sim/tests/merge.rs`, `improve.rs` merged_*). HVLM
   0.95, 20 seeds, via `load-curve --line`: 0.25/2 h pair +1.7 h, all
   0.0; covered (H 99) pair +36.5, all +75.9 h / +377 lots; first rule
   (longer plans join early too) all -78.0 h, not kept.
   Refining done 2026-12-27 (no schema change): `ImproveOptions.refine`
   (max changes, needs greedy; CLI `--refine N`, py `refine=`) ->
   `Improvement.refined` (`Refined` steps `RefineStep`, set, cost, gain vs
   the greedy set, confirmed); `refine_set`: savers first (out / shallower,
   not clearly worse than the current set nor the one last gained), then
   additions / trades clearly better; each lever once, no set twice;
   kept sets join `tried.kept`; order greedy, confirm, refine, curves
   (tests `improve.rs` refining_*). HVLM 0.95, refined - greedy on 20
   later seeds: budget 10 -3.9 +/- 3.5 h (cost 9), 20 +7.4 +/- 5.2 h /
   +48 lots, 30 no change. `refine_seeds` done 2026-12-27 (no schema
   change; CLI `--refine-seeds K`, py `refine_seeds=`): `Checks` runs a
   saver on K - seeds more seeds (after the confirm ones) before taking
   it, `RefineStep.checked`; trades / additions are not checked (test
   `improve.rs` refining_checks_*). K 30: both savers above rejected (-3.6
   +/- 3.5, -7.1 +/- 2.4 h), budget 10 = greedy, 20 +10.4 +/- 3.6 h / +47
   lots, 30 no change. Do not run a 20-thread HVLM study beside `cargo
   test --workspace`: out of memory.
   Covering PMs done 2026-12-27, schema 0.55.0: `Maintenance.covers` (names;
   transitive via `EquipmentType::covered_pms`; unknown names and cycles
   rejected, Rust and pydantic; `EquipmentType::retain_pm` drops plans and
   hands on covers, used by `scale_pm` and `downtime`). Sim: `Tool.covers`,
   `drop_covered` before a stop (a covering plan due at this very minute
   counts as due), covered plans' counters / `restart_calendar` at the
   stop's start, taken out of merged stops; own restoration only; capacity
   counts apart. `Lever::Cover` (`cover`, by duration_h; None when nothing
   new), split leaves covering plans whole (tests `merge.rs` *cover*,
   `improve.rs` a_long_pm_that_covers_*). HVLM 0.95, 20 seeds: MN covers WK
   pair 13.6 / all 32.5 h, QT covers MN 26.0 / 50.1, both 37.9 / 84.6 h
   (+449 lots); a merge window adds nothing to both.
   Grace done 2026-12-27, schema 0.56.0: `Maintenance.grace` ([0, 1), share
   of the plan's own interval; hours wait for hours, wafers for wafers);
   sim `pm_waits`, `time_pm_due`, `Tool.held` (limit per time plan; wafer
   counters are asked again at every job), a hard limit even when the
   covering plan waits itself; a waiting plan joins no merged stop.
   `Lever::Cover { grace }` (`cover:G`) (tests `merge.rs` *grace*). HVLM
   0.95, 20 seeds, all types, both covers: 84.6 h -> 88.3 / 90.7 / 119.5 /
   152.5 h at 0.1 / 0.2 / 0.3 / 0.5 (MN / WK intervals 4.29-4.40, so 0.4
   reaches all); the SMT2020 PMs prevent nothing in the sim: upper bound.
   Its risk done 2026-12-27 (no schema change): `RateRun.failures` / `pm_h`
   / `down_h` (state PM / DOWN clipped to the window), `LoadPoint`
   `added_failures`, `saved_pm_h`, `saved_down_h`, CLI load-curve columns,
   py (test `load_curve.rs` a_line_shows_its_failures_*). All types Weibull
   k, PMs restoring r, MTBF scaled to the spec's 51.6k failures, 20 seeds,
   grace 0.5 vs 0: exponential 67.6 h, k 2 r 0.5 64.0, k 3 r 1 51.0, k 5
   r 1 46.3; MTBF as new 336 h 28.7; repairs x 3 at 51.4k failures 1.5
   +/- 20.1 (overloaded). At k 3: 26 h PM saved vs 6 h repair a failure.
   Scrap done 2026-12-27, schema 0.57.0: `EquipmentType.scrap_on_failure`
   (one draw per failure while a job is in PROD, stream "scrap" per tool;
   not in setup / LOAD); sim `scraps`, `scrap_job` (epoch += 1, frees
   gates, reservation, look-ahead due, CONWIP / `bn_load`; its wafers count
   for no PM), event `lot_scrap` (value = wafers), `Kpis.lots_scrapped`,
   `GroupKpi.lots_scrapped`, `wip_end` without them, `RateRun.scrapped`,
   keep-up ratio = shipped / (released - scrapped) (tests
   `crates/wafertwin-sim/tests/scrap.rs`, `keep_up.rs` scrapped_*). HVLM
   0.95, 20 seeds, grace 0.5 vs 0, lots: exponential +277 / +144 / +34 at
   p 0.01 / 0.03 / 0.1; k 3 r 1 +163 / +13 / -169. CT falls even then
   (fewer lots): judge by shipped with scrap. A new `EventKind` needs a
   line in core's `events_sample.jsonl`.
   PM searches by lots done 2026-12-27 (no schema change):
   `PmTuning.objective` (`Objective`; `figure` = CT or -shipped, minimised;
   min_gain relative), CLI `--objective` on tune-pm / tune-joint, py
   `objective=`; joint with Shipped raises target / by_seed to the found
   PMs' uncontrolled output (`runs_with` on the baseline seeds) when more
   (tests `tune_pm.rs` with_scrap_*, `tune_joint.rs` the_limit_does_not_*).
   HVLM 0.95, k 3 r 1, 8 types, 3-12 seeds, confirmed on 20: shipped less
   CT objective -69 +/- 25 lots at p 0.03 (small gains unclear in lots,
   clear in hours), +32 +/- 25 at 0.1. `Objective::ShippedFirst`
   (2026-12-27, `shipped-first`; pm.rs `shipped_first` verdict, always the
   paired loop, >= 2 seeds): lots where clear, else
   mean lots >= 0 and clearly shorter CT. Same case: = the better of the
   two in lots both times (+333 / +80), CT -92.3 / -39.9 h. In `improve`
   since 2026-12-28 (no schema change): downtime.rs `Merit` {class, value,
   ahead, clear}, `Objective::judge`; rank class (clear lots) then value;
   with costs hours per cost (class first spent the budget on a tool);
   tests `improve.rs` lots_first_*, unit test. HVLM 0.95, budget 14, 20
   unseen seeds, lots / cost at p 0.03, 0.1: CT +283 / 12, +96 / 11;
   shipped +262 / 11, +33 / 10; first +282 / 6, +51 / 5: at 0.1 worse than
   CT (levers with a slightly negative mean in lots are left).
   `improve --max-seeds` done 2026-12-28 (no schema change):
   `ImproveOptions.max_seeds` (needs greedy; with refine, refine_seeds >=
   it), `Objective::decided`, `tries` (shipped-first also tries clear hours
   with unclear lots), `Tried::extend` (missing seeds only), later seeds
   after `most_seeds()`, `GreedyStep.runs` = the seeds compared (test
   `improve.rs` an_unclear_step_*). Same study, 10 -> 30 seeds, checked on
   60-79: p 0.1 shipped-first +52 -> +104 lots (= the 10-seed CT set), CT
   +104 -> +107; p 0.03 CT cost 12 -> 6, same lots; shipped +240 -> +156
   (a tool just clear at 30 seeds took the budget: order = gain alone).
   `improve --rerank K` done 2026-12-28 (no schema change):
   `ImproveOptions.rerank` (needs greedy; 0/1 off), `build_greedy`:
   `Candidate` line sorted by rank, once a lever is kept its first K run on the set
   (`tried.extend`), `added` = last marginal gain as the rank; only levers
   clear alone are tried (test `improve.rs` the_levers_are_ranked_again_*,
   replayed through `base`). Same study, K 6, seeds 80-99: p 0.03 shipped
   +187 -> +308 lots (= the CT set, which costs half); p 0.1 shipped
   unchanged (one lever clear alone); CT / shipped-first as good without.
   Ranking by scrap rate studied 2026-12-28 (README, no code; same line, 20
   seeds, lots at p 0 / 0.01 / 0.03 / 0.1): all PMs x 0.5 +1,070 / 934 / 550
   / 125, all MTBFs x 2 (failures -70 %) +435 / 635 / 989 / 2,831; single
   types: planar FE_77 / 79 lead at every p, clear in lots 18 / 11 / 9 / 2 of
   44. Levers for it done 2026-12-29 (no schema change): `Lever::Failures(F)`
   (`failures:F`: hazard x F at every age = mtbf x F^(-1/k), 0 = mtbf None)
   and `Lever::Scrap(F)` (`scrap:F`: scrap_on_failure x F, at most 1), not
   default levers (tests `load_curve.rs` half_the_failure_rate_*,
   `improve.rs` no_failures_cost_*). HVLM budget 14, 20 unseen seeds: p 0.1
   with them by shipped +585 lots / CT +20.4 h vs +100 / -43.1 by cycle time
   (which never takes them: same set as without); p 0.03 +335 vs +321. With
   these levers build by `shipped`; shipped-first (2026-12-29, 20 seeds from
   140) ranks by hours per cost, so the budget is gone before a scrap lever:
   p 0.1 +158 lots vs shipped +590 at cost 14, p 0.03 = the CT set.
   `--objective worth:W` done 2026-12-30 (no schema change):
   `Objective::Worth(lots an hour)` (no `Eq` any more; `check()` > 0),
   `pm::figure` = W x CT - shipped, paired per seed; `Gain.worth`,
   `GreedyStep.added_worth` (None otherwise); tune-pm's min_gain is a share
   of the lots there (`size`) (tests `improve.rs` an_hour_worth_*,
   `tune_pm.rs` with_scrap_*). HVLM seeds 160-179, p 0.1: worth:1 +606 lots /
   +0.7 h (shipped +593 / +18.5), worth:10 +461 / -33.5 h; p 0.03 worth:1 =
   the shipped set. Recommended with scrap. `improve --worths W,..` done
   2026-12-30 (no schema change): `ImproveOptions.worths` (needs greedy, each
   > 0) -> `Improvement.worths` (`WorthPoint` set, own_build, gain, value,
   confirmed); `worth_points` after `curves`: a build per W on the shared
   `Tried`, then `choose` over all kept sets; `SetGain::level` (vs the set
   before), `level_ci95` (low, Option high; Fieller in `level_interval`: low 0
   = lots unclear, no high = hours unclear), `level_settled()` (tests
   `improve.rs` each_worth_*, unit a_level_is_open_*). HVLM, 20 later seeds: p 0.1 W 1, 3 +606 lots / -0.6 h, W
   10, 30 +454 / -33.9 h, level 4.4 (3.6-5.2); p 0.03 one lever differs, not settled (2.9 up);
   78 + 56 min for four W each. `tune-joint --worths W,..` done 2026-12-30 (no
   schema change; src/joint_worth.rs): `JointTuning.worths` ->
   `JointTuned.worths` (`JointWorth` equipment (only the types that differ),
   limit, gain, value, confirmed*); `RunCache` (hash of
   equipment + scenario, seed) shared by `tune_pm_cached` and the joint's own
   runs (not `tune_on`'s; its trials go into `Search.points`); per W from the
   best point: tune_pm by Worth with target 0 (no max_loss), `search_limit`
   (grid x 1/4..4, longer at a best end, then geometric means), `best` gives
   the leading point all baseline seeds (tests `tune_joint.rs` each_worth_*,
   the_limit_for_a_worth_* against every CONWIP limit 1..60). HVLM 180 days,
   p 0.03, 20 later seeds: W 1, 3 limit 161.5 h +109 lots / -29.0 h; 10
   114.2 h -395 / -103.9, lead +61.8 h, level 6.7 (6.3-7.2); 30 80.7 h
   -1,818 / -173.1, lead +367 h, level 20.6. W prices time in the line, not
   the lead time. `Objective::WorthLead` (`worth-lead:W`) and `--worths-lead`
   (`worths_lead`) done 2026-12-30 (no schema change): `Objective::hours`,
   `of_worth(w, lead)`, `SetGain::of(objective, ..)` (`level` now a field, was
   `level_at()`; `lead_time_h`, `more_lead_h`) (test `tune_joint.rs`
   an_hour_of_lead_time_*). Same HVLM case: one point for W 1-30, limit 176 h
   not binding, +109 lots / -29.1 h: no trade by lead time. Longer runs
   2026-12-30 (README, no code; `load_curve` on spec variants, 20 seeds from
   200): planar 77/79 PM intervals x 3/6, 6/18, 6/36, none: +271-316 lots at
   360 days, +449-496 at 540, growing each half year; PM 17-68 h vs repair
   3.4 h; the PMs pay again only at repairs of 40-67 h. `wafertwin
   break-even` done 2026-12-30 (no schema change; src/break_even.rs):
   `BreakEvenOptions` types/together/pm_factor (0 | > 1)/seeds 5/objective
   (not ShippedFirst)/max_factor 64/min_factor/tolerance 0.1; per case the
   given line vs `scale_pm(pm_factor)` with mttr_h x f in both, f x 2 (or
   / 2) from 1, geometric bisection, then `outwards` (<= 4 x) until
   `clear_between` has both sides; `BreakEvenAt` Factor | Above | Below |
   Never (`prevents` false: not run); all open cases of a round in one
   `run_paired` (tests `tests/break_even.rs`). HVLM planar 77 + 79, 10
   seeds, lots: 55 h (clear 27 / 64) at 360 d; 180 d 53 / 58 h at scrap 0 /
   10 %, alone 50 / 57 h. Major failures done
   2026-12-30, schema 0.58.0: `EquipmentType.major_failure`
   (`MajorFailure::new(probability, mttr_h)`, `from_age_h`); sim
   `major_ttr_min` at Fail (age = age0_h + since born_at; stream "major" per
   tool for the draw and the repair; the usual repair is drawn all the
   same), `failure.value` = repair hours only then; `mean_ttr_h`
   (equipment, Rust and Python) in availability, plan_pm warm start and
   break-even's `mttr_h`; `scale_repairs` (lever repairs, break-even) (tests
   sim and equipment `tests/major.rs`). HVLM planar pair 360 d, 10 seeds,
   x3/x6 | none, lots: random 10 % 1 week +784 | +933, 2 weeks +396 | +423
   (+/- 348 / 486); past 120 h with as many majors 1 week +241 | +247 (not
   clear), 2 weeks -861 | -1,080 (clear). Repairs
   against age done 2026-12-30 (no schema change): `FailureFit.repair_age`
   (`RepairAge` repairs, younger_h, older_h, split_h, oldest_h, p; >= 8
   repairs; reliability.rs `ages` at the fit's restoration, `repair_age`:
   sum of hours x age rank, 4,999 shuffles of `PyRandom(0)`; hours beat
   their logs and ranks in power, `Stretch.repair_h`), printed by
   `wafertwin fit`, in py `FailureFit` (tests
   `crates/wafertwin-analytics/tests/repair_age.rs`). HVLM 180 d, 8 seeds:
   p < 0.05 none 0/16, random 1/16, wear 14/16, other groups 5.1 %. Interval bound
   done 2026-12-30 (no schema change): `PmTuning.max_stretch` (>= 1, not with
   campaigns; CLI `--max-stretch`, py `max_stretch=` last on tune_pm /
   tune_joint): `room` / `bounded` in pm.rs, factors past it and 0 tried at
   it, `tune_pm_cached(.., first, ..)` = the PMs it counts from (the spec's in
   the joint search and per worth) (tests `tune_pm.rs` a_bound_keeps_*,
   `tune_joint.rs` the_bound_on_*). HVLM planar pair 360 d, 10 seeds, lots
   without majors | past 120 h, 2 weeks: x1.25 +194 | -370, x1.5 +216 | -492,
   x2 +255 | -545, none +315 | -1,080. Major failures from a log done
   2026-12-31 (no schema change): analytics repairs.rs `fit_repairs`
   -> `FailureFit.repairs` (`RepairFit` dist, mttr_h, cv, major;
   `MajorFit`): EM on lognormal / exponential x one / two kinds (common
   sigma; ratio >= 3, >= 1.5 seen, a minority), BIC; start age last, kinds
   fixed: likelihood-weighted mean (removes the bias of the youngest major
   one), kept when L(0)/L(best) < 0.05 (null: exponential, so about a
   p-value); intervals given the fitted restoration, which shifts all ages
   (a CLI test needed it known). `apply_fit(eq, fit, alpha)`,
   `fitted_equipment`, CLI `fit --spec --equipment-out`, py
   `analytics.apply_fit` (tests analytics `repairs.rs`, cli `fit.rs`).
   HVLM, 2 weeks: 360-day logs found 32/32, age 16/16, 1 false of 4,944
   others; decision by lots from one log same sign 5/8 random, 6/8 wear
   (180 days 4/8): the mean repair is the weak point. Cases done
   2026-12-31 (no schema change): `LoadCurve.cases` / `BreakEvenOptions.cases`
   (cases.rs: `EquipmentCase` (name, types over the spec's), `Verdict`
   Holds(bool) | Depends | Unsettled), CLI `--case NAME=EQ.json`, py `cases=`
   (after `progress`); break-even runs a case at its own repair times
   (factor 1, no search); `apply_fit_at(.., Bound)`, `MajorFit::at` = ends of
   the 95 % interval of probability x mttr_h (both corners at once were too
   wide), `fit --equipment-range` -> `EQ.low.json` / `EQ.high.json` (tests
   `break_even.rs` a_case_*, `load_curve.rs` a_case_*, `fit.rs`). HVLM, 24
   logs: 0 hold, 21 depend, 3 unsettled (fitted alone 2 clearly wrong, 5
   right); the true model needs ~100 major failures per type for one sign. Known repair hours done
   2026-12-31 (no schema change): `FitOptions.major_mttr_h` /
   `SelectOptions.major_mttr_h` (key -> hours; CLI `fit --major-mttr-of
   KEY=H`, py `major_mttr_h=`): `fit_repairs(.., known)` always two kinds
   (None when H < 3 x the usual repairs), probability may be 0 with an upper
   bound, `MajorFit::at` = the probability's end at H (tests `repairs.rs`
   a_known_repair_time_*, a_log_without_damage_*, `fit.rs`). HVLM, same 24
   logs, H 336: 0 hold, 6 depend, 18 unsettled; fitted alone 7 right, 0
   wrong; range a third narrower. Several logs done 2026-12-31 (no schema
   change): analytics logs.rs `FailureLog` (push per event, keeps `Mark`s per
   tool, own `keyed` map), `fit_failures_in` / `select_failure_models_in` /
   `down_times_in` (`&[FailureLog]`; the old functions call them with one log),
   `FailureFit.agreement` (`LogAgreement` logs `LogShare`, failures_p =
   chi-square observed vs expected hazard over logs expecting >= 1, repairs_p =
   shuffles; skipped in JSON with one log); cli `fit_logs`,
   `read_failure_log` (streams), `Fitted.logs`, `fit EVENTS...`, `--key-of`
   once or per log; py `more_logs=` (tests analytics `logs.rs`, cli `fit.rs`
   several_logs_*). HVLM 360-day logs, H 336, lots between the ends at
   1/2/4/8 logs: random 973/904/645/494, wear 1,660/1,428/1,093/696; 8 logs,
   80 seeds: holds both (random high +250 +/- 143, wear low -301 +/- 220);
   without H 8 logs do not settle. Major failures per log done 2026-12-31 (no
   schema change): `LogAgreement.majors_p`, `LogShare.majors` /
   `youngest_major_h` (repairs.rs `majors_by_log`: repairs past the equal-odds
   hours are major; LR of (p, start age = least major age) per log vs common,
   4,999 draws from the fit at the ages seen) (tests `logs.rs`
   logs_with_other_major_*). HVLM pairs of 360-day logs: false 6/112, wear +
   random found 117/127 (repairs_p 31/128). Logs that carry on done
   2026-12-31 (no schema change): `FailureLog::then(next)` (minutes go on or
   restart at 0; refused when overlapping or after a gap > a day and 3 x the
   longest quiet time; `ToolLog.spells` per part, `ToolLog::steps` = marks +
   `Step::Cut` at each part's end + `Step::Repaired` (down, then up without a
   repair: new)), `Stretch.start` (`Start` New | Pms(n) | Same) and `.log`, so
   `agreement` still compares the parts; a tool a part does not show runs on
   (or stays down); `AnalyticsError::LogOrder`; CLI `--then`, py `carry_on=`
   (numbers in more_logs from 1; ValueError, unknown tools KeyError via
   `fit_err`). Invariant: pieces joined = the log not cut (tests `logs.rs`
   *carries_on*). Fixed with it: a failure at a tool's first event (age 0)
   drove the shape to 0.05, now left out (`Clock::Down.seen`). Shape 3, a
   failure each 5 months, 5 yearly logs: joined 3.02, apart 2.09 (CI holds 3
   288 vs 2 of 300); HVLM months: apart loses the long repairs (major p 28.4
   -> 16.7 %). Ages at a log's start done 2026-12-31 (no schema change):
   `FailureLog::aged(tool -> h)` (at the log's first event, NaN / < 0 = not
   known), `in_use()` (all others not known), `has`; `Start::At(age)`;
   `fit_failures_in` drains a tool's stretches up to its first `New` (or `Pms`
   when the restoration is fixed at 1); `FailureFit.failures_left_out`
   (skipped when 0); `then` keeps a tool's own age and takes next's for tools
   it does not show; CLI `--start-ages` (once or per log), `--in-use`, py
   `start_ages=`, `in_use=` (tests `logs.rs` *in_use*, ages_hold_*). A year
   after 3 of use, shape 3, a failure each 3,600 h, 10 tools, 300 runs: new
   2.04 (CI holds 100), ages 3.10 (284), in use 3.18 (272). Warning done
   2026-12-31 (no schema change): `FailureFit.start_p` (reliability.rs
   `start_p`: LR of one common age of the `Start::First` tools vs 0, shape
   refitted, r held at the fit; p = erfc / 2; >= 8 failures; none with ages or
   in_use), `combined_start_p` (Fisher; `chi2_tail` by logs), `Fitted.start_p`,
   CLI warning below alpha (tests `logs.rs` new_tools_look_new_*): false 4-7 %
   a key, found 63-100 % at shape 3; HVLM fabs 0/16 false, 16/16 found (needs
   the tools' opening states; without them each starts at its first failure or
   PM, unharmed). Fixed: a tool down where the log begins is new after its
   first repair. Service times done 2026-12-31 (no schema change): `Service`
   (from_h, to_h), `FailureLog::serving` (`Step::End`, `steps()` clipped; a
   tool brought in is New at from_h unless aged), CLI `--service` (once or per
   log), py `service=`; `silent_tools(logs, alpha)` -> `Fitted.silent` (up, no
   end given, silence >= 1 day, >= 2 x its own longest gap, prod j / (j + c) <
   alpha / tools; notice only) (tests `logs.rs` a_tool_counts_only_*,
   a_tool_taken_out_*). 3 of 10 tools out unsaid: shape 3 -> 1.13-1.54, CI
   holds 0/300; given 3.02-3.07, 276-291. Notices: false 0 (23,088 HVLM tools,
   mini, large), found 2,652/2,700, HVLM failures/PMs only 795/1,115. Tool spread
   done 2026-12-31 (no schema change): spread.rs: `FailureFit.tool_spread`
   (`ToolSpread` p, spread, shape, shape_ci95, tools: `ToolShare`): gamma frailty
   per tool, k and r (`restoration`, unless known) refitted, failure in a PM = middle of its
   hazard; LR against variance 0 (half chi2); >= 8 failures, >= 2 tools;
   per-tool one-sided binomial p, `frequent_failers(fits, alpha)` = Holm over
   all tools -> `Fitted.often`; fit and plan unchanged (tests `logs.rs`
   a_tool_that_fails_often_*, cli `fit.rs`). Level 2-3 % (p), 4-7 % (names);
   one of 10 x 30: shape 2.01 (holds 0/300) vs 2.91 (283); HVLM 0 of 16,624
   named; with PMs r 0.5, one x 30: fit r 0.74, spread's 0.49, holds 282
   (232 at the fit's r). Set apart done 2027-01-01 (no schema change):
   `FitOptions`/`SelectOptions.set_apart` (Option alpha), `FitRun.set_apart`
   (at `alpha`), CLI `--set-apart`, py `set_apart=`: spread.rs `set_apart` loops
   (fit, name, refit the keys touched) -> keys `KEY/TOOL` (`#LOG` with several
   logs), `FailureFit.apart` (`FrequentFailer`), `base_key()`; options of KEY hold
   for its tools, restoration borrowed from the others (own: 37 of 209 no PM,
   borrowed 3; also borrowing the shape: no better); `down_times_of(logs,
   key_of, fits)` (tests `logs.rs` tools_set_apart_*). Plans: gain on the bad
   tools only (6.8 -> 4.9 % down), the others' interval 208 -> 200 h. HVLM studies
   need ~9 GB free at `WAFERTWIN_THREADS=8`, ran with 6 GB free at 4.
   Tool models done 2027-01-01, schema 0.59.0: `EquipmentType.tools` (tool id ->
   `ToolModel`: mtbf_h, failure_dist, weibull_shape, mttr_h (own one drops the
   type's major failures), repair_dist, repair_cv, major_failure, pm; None = the
   type's); core `of_tool`, `models`, `map_models(f)`, `ToolModel::between`
   (canonical: a tool like its type has none); sim `own_models` resolves them
   before `Sim::new`, `SimError::UnknownTool` (py KeyError); capacity ignores
   them. Levers, causes, `scale_pm`, `room`, `scale_repairs` act on the tools' own
   too (`on_models`); lever `alike` drops them. analytics `apply_fits_at(eq, fit,
   apart, ..)` (`apply_fit_at` clears `tools`), py `apply_fit(apart=)`; cli
   `fitted_equipment` (tools of one log only), `planned_equipment`, `fit
   --with-plans` (tests core `tool_model.rs`, sim and cli `tool_models.rs`).
   Generated fab, 6 logs: plans vs PMs given -3.35 (one plan) / -3.74 h (apart)
   staggered, +1.96 / +1.10 h when PMs fall due together. HVLM 180 d, one tool
   with MTBF / 8 in 12 types, `alike`: Planar_FE_77 +33.5 +/- 7.7 h / +192 lots,
   Dielectric_FE_130 +6.8, Implant_128 +4.7, Planar_FE_79 +3.8 h, the rest unclear.
   PM overlap warning done 2027-01-01 (no schema change): analytics pm_overlap.rs
   `pm_overlaps(_in)` -> `PmOverlap` (most, together = share of the fellows in a PM
   during a PM, expected by chance, p: 999 random shifts per tool, only when
   together >= 0.25 and >= 2 x expected; `is_clustered` p < 0.01); `of_tool` in
   down_times.rs gives the PM `spans`; cli `clustered` (sorted by together x
   expected), `overlap_lines`, `Summary.pm_overlaps` / `pm_stagger`,
   `Fitted.pm_overlaps`, py `analytics.pm_overlaps` (tests analytics and cli
   `pm_overlap.rs`). Named: generated fab 26-30 groups together, 0 staggered; HVLM 58,
   0; chance 6/400. It says together, not costly (short rare PMs cost nothing).
   Searches warn since 2027-01-01 (no schema change): `line_pm_overlaps(spec, opts, base)` (one
   run at opts.seed, none without PMs; levers of `--base` pulled since 2027-01-02;
   `curve_pm_overlaps` -> `LineOverlaps` only_here / only_there per line and case of
   `load-curve`, only groups whose count or equipment differ, others flip by chance), main.rs
   `warn_of_overlaps` on stderr before all 8 searches / comparisons, py
   `_engine.line_pm_overlaps` (tests cli `pm_overlap.rs` searches_warn_*). HVLM 0.95, 90 d:
   `improve` together ranks Planar_BE_75 pm 0.5 first (+6.6 h), staggered -0.6 h; sets on
   12 later seeds staggered: found together +1.9 h, found staggered +17.2 h.
   Service draft done 2027-01-01 (no schema change): logs.rs `service_draft(logs,
   silent)` (one map per joined log: times given for tools it shows + silent ones at
   `SilentTool.to_h` = last event up to the next 0.1 h, so that a last repair counts),
   CLI `fit --service-draft` (`draft_files`: FILE, or FILE.1.json .. per log; refused when
   there; not written when none is silent; prints the `--service` options), unused by that
   fit. `--service` per log: a tool may be missing in the part it is given with. Last event
   as the end: shape as with the true end, scale <= 0.8 % shorter (tests `logs.rs`
   a_draft_of_*, cli `fit.rs`).
   Group plans done 2027-01-01 (no schema change): `PmPlanOptions.group` (`PmGroup` tools,
   load, job_h, together, variation) -> least wait instead of availability (pm_plan.rs: tools
   side by side, `Repairs` drawn from `FailureFit.repairs`, `waiting` / `grow` solve dw/dt =
   work - up + v / w, + Sakasegawa on tools never down; a quarter of `cycles`), `PmPlan.group`,
   `wait_h`, `wait_h_without`, `wait_curve`; without a group same bits. logs.rs `Work` (busy
   minutes, jobs, lots by 8 h shift from `queue` events) -> `DownTimes` logs, load, job_h,
   variation (successive differences, x jobs / lots). `FitRun.plan_group` (`GroupPms` Seen |
   Together | Staggered; a tool set apart alone), `PmTuning.plan_group` (needs from_plan;
   together unless pm_stagger), CLI `--plan-group` (tests analytics `reliability.rs`
   a_plan_for_a_group_*, `down_times.rs` the_work_*, cli `fit.rs`, `tune_pm.rs`). One group
   in the sim: estimates mostly within 10 %. Generated fab, 6 logs, vs given: staggered
   tool -3.35, group -4.28 h; a group at a time -0.34 / -1.04; HVLM litho equal. Found with
   it: one interval for all groups without stagger stops the whole line at once, which is
   cheap (175 h: 82.8 vs 90.3 h when each group has its own hour): the +1.96 h above is that,
   not the group's own stop.
   PM stops done 2027-01-01, schema 0.60.0: `Scenario.pm_window_h` (CLI `--pm-window`, py
   `pm_window_h`): `Action::PmWindow` every H hours -> `pm_window`: time plans with pm_next <
   now + H/2 (pm_next goes on by every: mean interval kept), wafer plans with since +
   `Tool.wafers_since_window` / 2 >= every; no `PmDue` then, grace without effect, drift PMs
   as before; no overlap warnings with it (tests `crates/wafertwin-sim/tests/window.rs`).
   168 h vs none: generated fab -4.8 h (tool plans; staggered -5.5), HVLM 180 d 1,181 ->
   1,032 h (staggered 924; + stops 904, not clear; lots +61 +/- 31); 336 / 672 h do fewer weekly PMs.
   Only short PMs at the stops, long ones staggered: tried 2027-01-01, not built (README;
   HVLM intervals in whole weeks, same PM hours): up to 7 / 9 / 14 / 20 h at the stops +26 /
   +32 / +55 / +58 h against all staggered (868 h), all +204 h.
   BIC done 2026-12-23: `Criterion` (Aic default | Bic),
   `select_failure_models_with`, `ModelChoice.bic` (params x
   ln(failures) - 2 ll; serde default), `SelectedFit.criterion`,
   `FitRun.criterion`, CLI `fit --select --criterion bic`, py
   `criterion=`. HVLM 0-2: exp runs-fitted 13 -> 2, p < 0.05 27 -> 23,
   CI holds 1 267 -> 272; litho stops-fitted 15 -> 13 (r mean 0.38 ->
   0.33). AIC stays default. Known restorations done 2026-12-23:
   `FitOptions.restorations` (per key over `restoration`, NaN fitted),
   `SelectOptions` {criterion, restorations} for
   `select_failure_models_with` (known key: stops/runs at r only),
   `AnalyticsError::UnknownKey` (enum now non_exhaustive), CLI `fit
   --restoration-of KEY=R`, py `restorations=` (tests `select.rs`
   a_known_restoration_*, `fit.rs`). HVLM 0-2, spec's r: exp CI holds 1
   279/294, p < 0.05 21; litho CI holds 2 19/21, k 2.17; AIC = BIC.
   Plan restorations done 2026-12-24: `FitRun.plan_restorations` (CLI
   `--plan-restoration-of`; order per key: it, plan_restoration, known
   `fit.restorations`, fit's, 1; unknown key an error; test `fit.rs`).
   HVLM litho seed 0: PM 9 h no_gain at r 0.5 and 1; r 1 pays at 4/2/1
   h (+0.14/1.76/3.02 % availability), r 0.5 only at 1 h (+1.05 %).
   Releases about weekly (next ~2027-01-07).
   Bash: never `python -` (hangs; memory). Context done 2026-12-14
   (no schema change): `AlarmContext` + `tools`, `tools_up`, `pm_in_min`
   (`Tool.pm_next`), `lead_h`, `alarm_age_min` (`.with`);
   `MaintenanceAction` non_exhaustive + `WithPm` (`Tool.maint_with_pm`;
   `start_pm` maintains in it, max duration, `renew_at_pm_end` draws the
   TTF at PmEnd; a due PM starts at once on a free tool) and `Defer(min)`
   (`Action::Reask` with life + alarm time, `Tool.deferred` stops false
   alarms meanwhile); built-ins `predictive-pm`, `predictive-defer`
   (`DEFER_STEP_MIN` 30); py answers `"with_pm"`, `("defer", m)` (tests
   `crates/wafertwin-sim/tests/policy_context.rs`). Mini fab 60 days,
   calibrated, 1 h PM / 12 h: CT 13.63 -> 13.46 h, availability 90.9 ->
   91.2 %; defer no effect. Python policies run by the engine done 2026-12-13
   (`simulate(policy=obj)`, registered under `scenario.maintenance_policy`;
   wafertwin-py `PyPolicy` on the shared `PyPlugin` guard;
   `MaintenancePolicy::failed`, `SimError::PolicyFailed` -> RuntimeError
   with the cause; a Python `after_job` policy gives `predictive`'s events
   exactly).
4. Sensor realism: done 2026-12-12, schema 0.15.0. `SensorSpec.aging_per_day`
   (since the last PM end or repair), `SensorSpec.fault` (stuck | offset,
   stream `fault:{sensor}` per tool, intervals to the events' horizon),
   `SensorReading.sensor_fault` (CSV column only with a fault model, so the
   CSV parity holds; Parquet column always), false condition alarms
   (`false_alarms_per_week`, stream "false_alarm", no `value`, only while up),
   `alarm_stats` (tests `crates/wafertwin-sensors/tests/realism.rs`). Example
   60 days: sensor alarms detect ~all failures (recall 0.9-1.0, lead 3.5-8.9 h;
   synthetic precursors are strong), false alarms only FURNACE 2.0 and LITHO
   0.9 per week; monitoring set from them + `predictive`: failures 68 -> 1,
   131 maintenances (53 false), CT 13.37 -> 12.57 h. Done 2026-12-14,
   schema 0.32.0: `SensorFaultKind::Noise` (`SensorFault.noise_std`, own
   stream `burst:{sensor}`, readings outside bursts unchanged) and
   `Dropout` (no reading, no limit check); `GroupKpi.false_alarm_maintenances`
   (maintenance whose tool's latest condition alarm had no value): the
   example above 52 of 131. Common-cause faults done 2026-12-15, schema
   0.33.0: `SensorFault.common` (intervals per tool and cause from stream
   `fault:common:{name}`, drawn with the first sensor's fault; equal
   per_week/duration_h checked in `EquipmentType` validation, Rust and
   pydantic; tests `realism.rs` `sensors_with_a_common_cause_fail_together`).
5. Vehicle contention done 2026-12-12, schema 0.16.0
   (`Scenario.vehicle_contention`, `AmhsGraph.vehicles`, CLI `--vehicles N`;
   nearest free vehicle to the highest-rank, oldest request; empty runs on
   the shortest path without handling, none from the line start or with a
   fixed `transport_min`; vehicles start spread over the bays; no rail
   blocking; `Kpis.transport`; tests `crates/wafertwin-sim/tests/vehicles.rs`).
   Example 14 days: 2 vehicles wait 0.31 min mean (utilization 0.12), CT
   13.19 vs 13.17 h: the mini fab is too small to congest. Viewer draws the
   vehicles (scene.json `vehicles`, only with contention; checked in
   headless Chrome 2026-12-12; tests `crates/wafertwin-viewer/tests/vehicles.rs`).
   Line stocker done 2026-12-12 (no schema change: `NodeKind::Stocker`
   existed): `wafertwin_amhs::add_stocker`, CLI `--stocker`; lots start at
   and return to the stocker before shipping, so vehicles no longer jump
   (example 14 days, 4 vehicles: 0 jumps; tests
   `crates/wafertwin-amhs/tests/stocker.rs`, `vehicles.rs`).
   Intrabay rails done 2026-12-12 (no schema change: `port` nodes with
   `tool_id` existed): `wafertwin_amhs::add_intrabay` (two-way aisle rail
   from the bay port to the last tool, the aisle = widest free gap across the
   bay; load port `tool-{id}` on the tool's face; rebuilds junctions as
   `r{n}` through `rail_graph`, so add stockers first), `rail_graph` (rails
   + ports, SNAP_M 0.05, T-junction splits, spurs, issues), CLI `--intrabay`.
   Sim: `Tool.intrabay` = (in, out) minutes = HANDLING_MIN + rail time
   between `port-{bay}` and the load port; job `prod_at = now + max(setup,
   in)`, state `LOAD` while only delivering; `Lot.from_tool` adds `out` to
   the next move (also the loaded run under contention: a simplification);
   `SimError::NoIntrabayPath`. Example 14 days: CT 13.17 -> 13.53 h (tests
   `crates/wafertwin-amhs/tests/rails.rs`, `crates/wafertwin-sim/tests/intrabay.rs`).
   Rail blocking done 2026-12-12, schema 0.17.0: `Scenario.rail_blocking`
   (`RailBlocking.spacing_m` 2.0; needs contention, else
   `SimError::BlockingWithoutContention`); sim `RailState` (edge minutes,
   cap = max(1, floor(len / spacing)), occupancy, FIFO waiters, cached
   `shortest_path_edges`), `Vehicle.trip/on/waits_for`, `Action::Hop`;
   vehicles at ports are off the rail; a woken waiter moves at once
   (`leave` -> `hop`, recursive); fetch then carry, handling + intrabay out
   time after the loaded run; `move_end.value` = blocked minutes (only in
   this mode), `Transport.mean_blocked_min`; `stuck_vehicles` (pure, unit
   test) -> `SimError::RailDeadlock` stops the run (Python RuntimeError).
   With room on the rail the ship times equal the non-blocking contention
   model within 1e-6. Mini fab: no blocking to speak of (tests
   `crates/wafertwin-sim/tests/blocking.rs`).
   Bay buffers done 2026-12-13, schema 0.20.0: `Scenario.bay_buffer`
   (`BayBuffer.lots` + `lots_per_tool` x the bay's tools, at least 1; CLI
   `--bay-buffer K` = K per tool plus lane stockers). Counted per bay: lots
   whose move there started (incl. gate-held) until track-in. A move to a
   full bay goes to `park_at[bay]` (stocker with the shortest rail to the
   bay; all stocker ports, the line's included, registered only with
   buffers) unless super hot or already there: `Lot.park`, `Action::Park`
   (move_end at the stocker, event `store`), `parked[bay]`; a track-in
   frees places and `unpark` sends the top rank, first stored (`retrieve`,
   value = minutes) through `transport`. `SimError::BufferWithoutStocker`
   (Python KeyError). `wafertwin_amhs::add_lane_stockers(graph, prefix)`:
   one `{prefix}-{k}` per lane with bay junctions, in the gap between the
   two middle bays, port level with the bay ports. `Kpis.storage` (stores,
   mean/max stored min, max stored lots, stored at end). A fixed small
   buffer per bay starves batch tools (2 lots, furnace batch 4: line
   jammed), hence per tool. Large fab spine, 95 % plan, 60 vehicles: 1 per
   tool 18.9 k stores, mean 22 min, moves +9 %, CT 154.8 -> 155.7 h; 2 per
   tool 4.2 k stores, CT unchanged (tests
   `crates/wafertwin-sim/tests/buffer.rs`). Stocker capacity and handling
   done 2026-12-13, schema 0.21.0: `BayBuffer.stocker_lots` (counted from
   the move's start to the crane's hand-out; `park_at[bay]` = stockers
   nearest first; a full one: the next, but never one farther than the
   stocker the lot is in; all full: the bay) and `handling_min` (one crane
   per stocker, `crane_free`, FIFO; `Action::Stored`/`Retrieved`; the bay
   place is taken at the retrieval request, `Lot.placed`); CLI
   `--stocker-lots`, `--stocker-handling`. Large spine fab, 2 per tool: a
   1 min crane costs 0.5 h CT. A 2 min crane collapses the busy aisle's
   stocker after a burst on day 12: 675 vs 1,244 shipped, because lots
   waiting for the crane hold bay places. A 20-lot cap spreads the lots
   and prevents it. Cranes and load-aware choice done 2026-12-13, schema
   0.22.0: `BayBuffer.cranes` (`crane_free[s]` per crane, earliest free
   books), CLI `--stocker-cranes`; stocker = least (crane backlog + rail
   minutes stocker -> bay) among those with room before the lot's own,
   strict `<` so equals keep the nearest (without handling: unchanged).
   2 per tool, crane 2 min: 1,243 shipped (was 675); 1 per tool, crane
   2 min: 1,205, with 2 cranes 1,237 (tests `buffer.rs`). Origin holding
   done 2026-12-13, schema 0.26.0: `BayBuffer.hold_at_origin` (CLI
   `--hold-at-origin`, no lane stockers then; no stocker needed, amhs
   optional): in `transport` a full bay -> `Lot.held`, `store` event at
   `location(lot)` (bay or `__start__`), `parked[bay]`; `unpark` sends a
   held lot at once (`retrieve` event, no crane). The held lot does not
   occupy its tool's port (simplification). Large spine fab 30 days: moves
   -8 % at 1 per tool, CT within noise (154.4 vs 155.0 h). Port occupancy
   done 2026-12-13, schema 0.27.0: `BayBuffer.port_lots` (needs
   hold_at_origin; CLI `--port-lots`): `Lot.port` (tool whose port it is
   on), `Tool.on_port`/`blocked`; `release_tool` with a full port -> state
   BLOCKED (not free); `leave_port` at the held lot's retrieve unblocks via
   `release_tool`; PmDue, condition alarms and failures `unblock` (a
   repair/PM end re-checks); `port_deadlock()` (greatest fixpoint: groups
   with all tools blocked whose port lots all wait for full bays of such
   groups) at each block -> `SimError::PortDeadlock` (py RuntimeError).
   `GroupKpi.blocked_share`. A -> B -> A test line with 1 per tool jams
   whatever the ports (tests `buffer.rs`); large spine fab 30 days, 1 per
   tool, 2 per port: 1,198 vs 1,245 shipped, CT 159.0 vs 155.0 h, no jam.
   Look-ahead batching done 2026-12-13, schema 0.23.0:
   `Scenario.batch_policy` (`BatchPolicy::MaxWait` default | `LookAhead`;
   CLI `--batch-policy`). Sim: `batching[g]`, `due[g]` (lot -> eta; set in
   `transport` = now + `move_min`, at job start for the next step = end +
   `move_min`, removed at Arrive or when it parks; `Lot.due_at`), and per
   first-step group the pre-scheduled `releases` (+ `release_min`, cursor
   `released`). `waiting_pays`: wait iff some k-th due lot within the
   deadline gives `(eta - now + P) / (b + k)` < `P / b`. A first version
   that started whenever nothing was due made the mini fab worse (13.17 ->
   13.97 h, half-full 240-min furnace runs) and did not see releases
   (FURNACE is the first step). Mini fab 60 days: 13.37 -> 12.83 h (WET
   queue 24 -> 0 min); large fab ~0.3 h (tests
   `crates/wafertwin-sim/tests/batching.rs`). Several steps done
   2026-12-15, schema 0.45.0: `Scenario.look_ahead_steps` (CLI
   `--look-ahead-steps`, py `look_ahead_steps`; > 1 needs look_ahead):
   `Sim::ahead(route, step)` = first batching group within the steps
   and minutes (queue x per-lot / tools + process + move each step
   before); used in `transport` and at job start only when > 1 (else the
   old code: goldens hold); `ahead_releases` (t, minutes) per group;
   forecasts < now dropped. Test X/A/B: 1.33 -> 2 lots a job. No gain on
   mini (12.83 h), large (138.1 h), HVLM seeds 0-2 (787.7 / 786.3 /
   785.5 h at 1/2/3). Wait weight done 2026-12-15, schema 0.46.0:
   `Scenario.batch_wait_weight` (CLI `--batch-wait-weight`, py
   `batch_wait_weight`; > 0 needs look_ahead): `waiting_pays_weighted`
   ((wait + P + W x lot-min waited) / lots < P / n; W 0 runs the old
   `waiting_pays`). A pure lot-wait rule (start when another tool is
   free, else compare waits until the next free tool) lost capacity at
   moderate load (2 furnaces 75 %: queue 85 vs 66 min max_wait) and was
   dropped before commit. Mini 12.83 h at all W; large 138.2 -> 137.5 h
   at W 3; HVLM seeds 0-2: 787.7 (W 0), 782.3 (0.1, one seed diverging),
   787.5 h (3). Capacity-aware batching tried 2026-12-16, not kept
   (README): planned load per group at full batches, threshold 0.9,
   spare -> lot-wait rule; large fab 139.2 vs 138.2 h, mini and HVLM
   unchanged. Measured too (2026-12-16, not kept): load / (1 - lost
   share), lost = DOWN/PM/SETUP/BLOCKED as a 24 h moving average from
   `emit_tool_state`: large 139.0 h (look-ahead 138.2), mini 12.83 h.
   Early partial batches lose at 70-90 % load; nothing qualifies below.
   Dispatcher `winq` done 2026-12-13 (no schema change; plugin API:
   `QueueEntry.next_work_min`, `Dispatcher::needs_next_work` default false):
   sim keeps `work[g]` (process min per lot of lots moving to / queued at g:
   added in `transport` once per step via `Lot.work_at`, removed at
   track-in) and `members[g]`; `next_work` = (running jobs' rest + work) /
   tools, set on the queue entries before a pick only in groups whose
   dispatcher wants it. CLI `--dispatch RULE`. Split job shop: CT 80 -> 72
   min (tests `crates/wafertwin-sim/tests/winq.rs`). Large re-entrant fab,
   95 %: fifo 154.7 h is best; winq 164.1, edd 166.3, lifo 161.7 (991
   lots), spt 242.1 (833), cr 344.6 (846); PT+WINQ 216.8 and thresholded
   WINQ 154.6 dropped. Conclusion: release control (CONWIP, workload),
   not dispatching, is the lever for CT here.
   CONWIP done 2026-12-13, schema 0.24.0: `Scenario.release_control`
   (`ReleaseControl.wip_lots`, CLI `--conwip N`); sim `wip_cap`,
   `in_line` (release to ship), `orders` (product, n, planned t);
   `release()` / `ship()` (both ship sites); held release's
   `lot_release.value` = wait (0 when not held, None without control);
   `Kpis.release_hold`. Look-ahead batching still expects releases at
   their planned times (a simplification). Mini fab 60 days: cap 18 CT
   13.37 -> 13.00 h, hold 42 min; exponential releases cap 20: 15.0 ->
   13.81 h. Large fab 95 %, 90 days: natural WIP ~360; cap 350 CT 163.2 ->
   158.8 h, -1 % output, hold 12 h; caps >= 400 never bind (tests
   `crates/wafertwin-sim/tests/release.rs`).
   Workload release done 2026-12-13, schema 0.25.0:
   `ReleaseControl.bottleneck_h` / `bottleneck` (wip_lots now optional, one
   required; CLI `--bottleneck-h`, `--bottleneck`); sim `bn_cap` (min, all
   tools), `bn_load`, `bn_after[route][step]` (expected_min / batch from
   the step on, all re-entrant visits), `Lot.bn_left` set at release
   (step 0), track-in (step + 1), rework (to); `Action::Open` at the same
   time after a track-in lowered it, `admit` at ships; default bottleneck
   = highest `utilization_planned`, else most minutes per tool
   (`fn bottleneck`); `SimError::UnknownBottleneck` (Python KeyError).
   `ReleaseHold.mean_lead_time_h` (planned release to ship). Honest
   result: no limit beat the uncontrolled lead time (mini 13.37 h vs
   13.68 workload / 13.70 CONWIP; large 163.2 vs 167.0 / 169.5 at ~-1 %
   output); CT -3 %. Large fab bottleneck limit binds below ~112 h.
   Python dispatchers run by the engine done 2026-12-13 (no schema change):
   `simulate(..., dispatchers={rule: obj})`, `sim.run` passes the groups'
   non-built-in rules; `QueueEntry` pyclass (all fields, `[0]`/`[1]` =
   (lot_id, arrival_t)); `needs_next_work` attribute honoured; trait
   `Dispatcher::failed` (default false), sim field `deadlock` renamed
   `halt`. Python fifo/edd/winq give the built-ins' events exactly; ~1 us
   a decision (large fab 30 days 0.28 -> 0.47 s). Example
   `examples/minifab/dispatcher.py` (least slack, in CI).
   Acceleration done 2026-12-15, schema 0.36.0: `AmhsGraph.vehicle_accel_m_s2`
   / `vehicle_decel_m_s2`, `AmhsGraph::ramp_min(travel_m)` (+0.0 when
   unset, so bits hold) added in travel_time_min, empty_min, intrabay
   in/out/own_in, park_at; blocking: `start_trip` schedules the first Hop
   ramp later; add_intrabay carries the fields; SMAT reads ACCELERATION /
   DECELERATION (2 / 3.5 m/s²); CLI `--vehicle-accel/--vehicle-decel`
   (1e9 = off for SMAT). HVLM SMAT 500 veh 90 days: move 3.17 -> 3.23
   min, 2,640 / 788.1 vs 2,628 / 792.8 h (noise). Test
   `acceleration_costs_the_same_with_and_without_blocking` needs a light
   load: at 8 min, float ties flip decisions between the two models.
   Intrabay vehicles done 2026-12-15, schema 0.39.0:
   `Scenario.intrabay_vehicles` (per bay with intrabay tools; not with
   deliver_to_tool_bay; CLI `--intrabay-vehicles N` needs --intrabay or
   --smat); sim `ib` (IbVehicle at a rail node), `ib_queue` FIFO per
   `tool_bay`, `ib_empty` cache (travel_path_m + ramp), `request_leg` /
   `dispatch_ib` / `Action::IntrabayDone`; inward: try_start `ib_in` makes
   a waiting job (as deliver_to_tool_bay; `at_tool(tool, now, in_min)`
   shared with `delivered`); outward: `transport` first asks for a ride
   while `from_tool` has intrabay, then clears it. No ride out when the
   lot ships from its last step without a stocker (as before). Event
   `intrabay_move`, `Kpis.intrabay`. HVLM SMAT 500 veh 90 days: 1/2/4/6/8
   a bay 382 / 1,232 / 2,547 / 2,610 / 2,591 shipped vs 2,640 without.
   Intrabay blocking done 2026-12-15, schema 0.41.0:
   `Scenario.intrabay_blocking: Option<RailBlocking>` (needs
   intrabay_vehicles; CLI `--intrabay-blocking M`,
   `--intrabay-ports-on-line`): sim `ib_rail` (own `RailState`, built by
   `RailState::new`, shared `hold_edge`, `path`), `ib_flat`, IbVehicle
   leg/trip/on/waits_for/stopped_since/blocked, `ib_start_trip` (empty
   then loaded, ramp first), `ib_hop`, `ib_leave`, `ib_hold`/`ib_unhold`,
   `ib_end_trip` (event `intrabay_arrive`, value = blocked min; then
   handling -> IntrabayDone), `ib_check_deadlock`; Actions IbHop,
   IbUnhold, IbCarry. Main-line vehicles do not see intrabay ones; two-way
   aisles are two lanes. Fix (same commit): `leave`/`ib_leave` wake
   waiters while the edge has room (a woken one stopped behind a loader
   kept the place: one-vehicle "deadlock" on HVLM 6/8 a bay; goldens
   hold). HVLM 500 veh 90 days, 4/6/8 a bay: spacing 2 m 2,565 / 2,605
   / 2,613 shipped (blocked 0.0 min), + ports on the line 2,348 / 2,547 /
   2,568 (0.25-0.41 min) vs free 2,547 / 2,610 / 2,591 (tests
   `intrabay.rs`, incl. ports on a one-way loop as in SMAT; small scenes
   never hit the wake bug).
   Viewer bay vehicles done 2026-12-15 (no schema change):
   `Scene.intrabay_vehicles` (`IbRun` = (t0, t1, loaded, points)) from
   `intrabay_move` (+ `intrabay_arrive` sets the loaded run's end);
   direction from the lot's last TrackIn/TrackOut, inward start = port of
   the lot's last MoveEnd bay; times = travel_path_m / speed + ramp
   (viewer depends on wafertwin-amhs); index.html draws them along the
   polyline, `?t=H` starts paused (checked in headless Chrome, mini fab
   2 a bay; test `crates/wafertwin-viewer/tests/vehicles.rs`).
   Single track done 2026-12-15, schema 0.42.0:
   `RailBlocking.single_track` (CLI `--single-track` needs
   `--rail-blocking`, `--intrabay-single-track` needs
   `--intrabay-blocking`): `RailState.twin` (reverse edge, only then),
   `lock` / `lock_waiters`; `reserve(path, i, locked)` takes the run of
   two-way edges unless a twin is locked, `release` at `leave`/`ib_leave`
   retries the lock waiters (not in `waits_for`: the deadlock check
   ignores them); `Vehicle`/`IbVehicle.locked`, `lock_since`. SMAT rails
   have no two-way edges; large generated fab 30 days, 60 line vehicles,
   2/3/4 a bay: one track <= 0.01 min blocked, + ports on the line
   0.06/0.15/0.25 vs lanes 0.05/0.11/0.15, CT within ~1 h (tests
   `intrabay.rs` single track). Lanes done 2026-12-15, schema 0.43.0:
   `RailBlocking.lanes` (CLI `--lanes`, `--intrabay-lanes`; py `lanes`,
   `intrabay_lanes`): `RailState.lanes`, cap x lanes, a held edge stops
   followers only while `held >= lanes` (hop/unhold, ib too). HVLM SMAT
   500 veh 90 days, ports on the intrabay line, 4/6/8 a bay: 2 lanes
   2,568 / 805.5, 2,590 / 794.5, 2,624 / 798.8 h vs 1 lane 2,348 / 846.6,
   2,547 / 810.1, 2,568 / 807.0 (= free); tests `blocking.rs`,
   `intrabay.rs` lanes. Lanes per edge done 2026-12-15, schema 0.44.0:
   `AmhsEdge.lanes` (Option; `RailState.lanes`/cap per edge),
   `wafertwin_amhs::widen_at_ports` (edges into nodes that are not
   junctions or are `port-*`, or into a spur end's junction from
   elsewhere, as `RailState::hold_edge`), CLI `--port-lanes N` (after
   intrabay; needs a blocking), py `port_lanes`. First version took only
   Port nodes: SMAT bay ports are junctions, the bay entries (InterBay ->
   B*_1, 1.5 m) kept one lane and held ~90 % of the blocked time (found
   with per-edge counters). HVLM: 1,124 of 4,588 edges; 4/6/8 a bay
   2,487 / 815.1, 2,606 / 797.8, 2,588 / 798.0 h, blocked 0.01-0.02
   min = two lanes everywhere; seeds 0-2 at 4: 2,517 / 808.0 vs all
   2,551 / 807.2 vs free 2,546 / 803.3 (tests
   `crates/wafertwin-amhs/tests/lanes.rs`, `intrabay.rs`
   passing_lanes_*).
   Synthetic fabs done 2026-12-12: `wafertwin generate`
   (`wafertwin_ingest::synthetic::generate`, Python `ingest.synthetic_fab`;
   ingest now depends on capacity and numeric): nine families, groups split
   by work share (capped at the family's steps), steps to the least loaded
   group, +/- 20 % times from `PyRandom(seed)`, site sized from
   `capacity::plan` (bay 13 m = 2 x 5 m depth + 3 m aisle). Default: 30
   groups, 251 tools, 441 steps, 490 x 36 m; 30 days ~10 s. Study (README):
   30 vehicles saturate (wait 70 min, CT 258 h), 40 suffice (0.9 min);
   intrabay +8 h CT over 147 steps; rail blocking ~0 even at 8 m spacing
   because loading vehicles leave the rail (tests
   `crates/wafertwin-cli/tests/synthetic.rs`).
   Ports on the line done 2026-12-12, schema 0.18.0:
   `RailBlocking.ports_on_line` (CLI `--ports-on-line`, needs
   `--rail-blocking`): at a fetch the vehicle stands HANDLING_MIN/2 then
   `Action::Carry`; at a delivery HANDLING_MIN/2 (+ intrabay out) instead of
   HANDLING_MIN, so a lone vehicle's times are unchanged; meanwhile the edge
   it stands at the end of is held (`RailState.held`, `Action::Unhold`):
   vehicles reaching that edge's end wait in `stopped` (not counted by the
   deadlock check). The held edge is the one into the spur's junction when
   the port ends a spur (`spur_end`), else the edge into the port. Large
   fab, 60 vehicles: blocked 0.0 -> 0.12 min a move, CT 145.9 -> 146.3 h
   (tests `crates/wafertwin-sim/tests/blocking.rs`).
6. Floor-plan images done 2026-12-12 (Python, ADR 0004: `wafertwin.ingest.floorplan`,
   extra `image` = NumPy + OpenCV, also in the dev group): `read_floorplan`
   reads a drawing convention (black wall, bay frames in `Legend.bay`, tools
   filled in their type's colour, AMHS front at the bottom; scale from
   `metres_per_px` or the cleanroom width) into `FloorPlan` (site,
   tool_groups, layout in bay-grid coordinates, issues); `render_floorplan`
   draws one. Lines get 1.5 x the colour tolerance and a 5 x 5 closing, areas
   a 3 x 3 opening. Round trip exact; JPEG 60 + blur + noise within 1 px
   (tests `tests/test_floorplan.py`; example `examples/minifab/drawing.py`,
   `floorplan.png`, run in CI). DXF done 2026-12-12: `wafertwin.ingest.cad`
   (extra `cad`, ezdxf also in dev): `read_dxf` (tools = block inserts,
   block name or `blocks` map = type, block extent = footprint, rotation from
   the insert, `ID`/`TAG`/`TOOL_ID` attribute = tool id; closed polylines on
   `BAY`/`WALL`, layer names case-insensitive; `$INSUNITS`, mm if unset),
   `write_dxf`; both readers share `floorplan.assemble` (world metres, y up,
   front = lowest bay y). Tests `tests/test_cad.py`. Scanned line drawings
   done 2026-12-12: `wafertwin.ingest.scan.read_scan` (Otsu, deskew from the
   largest outline's minAreaRect, 4-connected background regions not
   touching the border = closed outlines, widened by the measured line width;
   leaves = tools, their smallest parent = bay, a leaf in the room is a tool
   if its size fits a footprint else an empty bay; tag OCR via RapidOCR
   recognition only (`use_det=False`), extra `ocr`, also in dev; its models
   (~30 MB) download from modelscope.cn on first use; `parse_tag`; footprint
   fallback, ambiguity reported). Tests `tests/test_scan.py` (OCR tests skip
   without rapidocr). DXF AMHS done 2026-12-12: layers `RAIL` (one way),
   `RAIL2`, `PORT` (point in a tool block or within 0.5 m of a tool = load
   port, else nearest bay's port), `STOCKER`; `FloorPlan.amhs`, `origin_m`;
   ingest calls the engine's `rail_graph` directly (no import of `amhs`);
   `write_dxf(amhs=...)` skips zero-length spurs. IFC done 2026-12-13
   (Python, `wafertwin.ingest.ifc`, ifcopenshell in extra `cad` and dev):
   `read_ifc` (tools = `TOOL_CLASSES` incl. subtypes, type = `ObjectType`
   else type object name, `types` map, id = `Tag` else `Name`; local body
   extent = size, placement matrix = rotation; spaces `BAY...` = bays,
   `CLEANROOM` else largest other space else extent; geometry via
   `ifcopenshell.geom` in metres, `metres_per_unit` from the units) into
   `floorplan.assemble`; `write_ifc` (IFC4, mm, low-level entities, not
   `ifcopenshell.api`); round trip exact (tests `tests/test_ifc.py`,
   `examples/minifab/floorplan.ifc`). AMHS from IFC done 2026-12-13:
   `IfcAmhs` names (`ObjectType` RAIL / RAIL2 / PORT / STOCKER, any
   `IfcElement`, kept out of the tools), rails from the `Axis`
   representation (IfcPolyline, IfcIndexedPolyCurve) x placement x unit
   scale, ports/stockers at the placement origin; shared
   `floorplan.attach_amhs` (DXF uses it too; `PORT_REACH_M`, `_gap`,
   `_outline` moved there); `write_ifc(amhs=)` one IfcTransportElement per
   edge (two-way once) + per port/stocker; round trip: same paths and the
   same events. Cluttered scans done 2027-01-02 (Python, no schema change):
   `read_scan(method="auto"|"outlines"|"lines")`: auto = the region reader when
   it says `clean` (walls whole, no notes), else `_read_lines`
   (`ingest/_lines.py`: `Lines` = long h/v strokes with prefix sums, `skew`,
   `sized` = footprint rectangles, `around` = bay / room candidates,
   `weight` = ink across the thinnest side at the 10 % quantile, blur-proof:
   dimension lines are thinner than walls; `extends` = a rectangle plus the
   strip to its dimension line; `_hatching` by Hough + line offsets,
   `tag_crops` cleaned and plain, best score wins); scale from the cleanroom
   width = the wall candidate at which footprints fit best. `SURE_OCR_SCORE` 0.9
   and fewer-figures notes. `Clutter` + `render_scan(clutter=)` for tests
   (`tests/test_scan.py`). Mini fab, all clutter: 0 -> 14 of 14 named, drawn and
   scanned; tags across hatching 12-14; 99-tool generated fab 97 / 95 (8 wrong names, all
   reported). `floorplan.check_numbers` (in `read_scan` with OCR: numbers of a type
   not 1..n -> the missing ones and the tools to look at) and `check_plan`
   (tool_groups, routes, tool_ids) done 2027-01-02. Lines as
   heavy as walls done 2027-01-02 (`Clutter.line_px`): bays trimmed by strips
   `bay.extends(b)` <= `DIMENSION_M` 2 m, first where no tool edge lies on the
   inner side (`fits_in`), then where the strip is as wide as a sure one, asking
   the bay's other tools too; left over -> note "bay may be ..."; tools: whole
   sides before line ends, the tag's footprint, the same size inside the bay.
   Mini + 4 generated fabs: bays 54 -> 64 of 64, tools 278 -> 293 of 293. Other outlines done
   2027-01-02 (`Clutter.outline`): `Lines.cornerless` (each side's longest inked
   stretch >= LOOSE 0.5, missing corners flood-filled: closed when <= CORNER 0.2 of
   the footprint), weight at the 40 % quantile of the stretches, ranked after
   whole rectangles; untagged leftovers across a tagged tool go. Mini fab mixed 4 -> 14
   of 14; five generated fabs 350 of 350, as heavy as walls 348. Open:
   round tools, notches, learned detectors. Real drawings done
   2027-01-02 (`ingest/_plotted.py` `find_tools`, `method="names"`, `RapidOcr.page`
   -> `Word`s; docs "On real drawings"): local ink, `Lines.sized(cover=0.5)`, name in
   / beside (`_named`: best run of lines), pier = all sides >= 0.65 of the walls'
   weight, only when walls >= 2 x tools; unnamed outlines only to `issues`. Public,
   never committed: A = NBS SP 400-53 fig. 1 (dev): 1 -> 27 of 31; B = NBSIR
   85-3149 fig. 1 (held out): in place 46 -> 33 of 50, right type 18 -> 30,
   false 18 -> 10. Findings drawn over the image done
   2027-01-02 (Python, no schema change): `ingest/overlay.py` `draw_findings(image, plan,
   issues=)`; `FloorPlan.marks` (`Mark` kind tool | bay | outline | name | place, box in
   layout metres unrounded, id, issues), `image_px`, `turned_deg`; readers pass `Note`s
   (kind + box, else the tool standing there) to `assemble`, `numbering` + `flag` for the
   tags; docs picture `docs/guide/findings.png` from `_lab` of `tests/test_scan.py`. Right
   of blue / orange: A 20/21, 5/6; B 21/22, 9/21. Corrections done 2027-01-03 (Python,
   no schema change): `ingest/corrections.py` `apply_corrections(plan, json)` (`Corrections`
   reading / ok / remove / tools / bays / room_px, pixels of the image as given) on
   `FloorPlan.reading` (`Reading` = the inputs of `assemble`; refused when `corrected`);
   ids as read stay (marks o / n / b / p + number, `Note.id`), `reading_id` = crc32 of the
   marks; `assemble(numbered=, bay_names=, checked=, known=)`; image plans only. To all tools
   right: A 11, B 39 entries. Open: bays (NIST NanoFab layout: doors split and widen them,
   open bays missed), room, tool numbers, names by arrows.
7. Layout solver `bay-rows` done 2026-12-12 (no schema change;
   `SolveContext.flows` is a Rust plugin struct, default empty): rows of
   bays (per row = floor(width / pitch), spread evenly; row pitch = longest
   bay + `ROW_GAP_M` 5), all fronts towards lower y, so intrabay rails work
   unchanged. Order: pairwise-swap local search on sum flow x loop distance
   between slot ports (distances from `build_loop` on dummy bays of the
   longest length), from the groups' order and from a greedy chain along the
   heaviest flows; the better wins. Without flows (or `optimize: false`) and
   one row it equals `bay-grid` exactly. `build_loop` with several bay y's:
   serpentine (`k-w{r}`/`k-e{r}` corners `ROW_TURN_M` 6 m outside, even row
   count closes along the west side, odd along BACK_Y with j-return-*);
   `add_stocker` splits the edge into the first bay/out of the last when it
   is not j-return-*. Large fab: flow distance 104 -> 48 M lot-m/month,
   move 4.62 -> 3.08 min, CT 145.9 -> 141.8 h (tests
   `crates/wafertwin-layout/tests/rows.rs`).
   Spine done 2026-12-13, schema 0.19.0: `Bay.faces` (south default, skipped
   when south, so all fixtures hold; north = front at y_m + length_m,
   `Bay::front_y`; `fill_bay(tg, x, front_y, faces, ...)`, the first tools
   nearest the front). `bay-spine`: rows as in bay-rows, even rows face
   north, odd rows south `SPINE_AISLE_M` 6 above, spine pitch 2 x longest +
   6 + `ROW_GAP_M`; same optimiser (slots = (x, front y, facing)).
   `build_loop` -> `build_spines` when any bay faces north: a north row
   pairs with the south row more than 4 m above its front, else alone;
   per spine a south leg east at front + 2, a north leg west at front - 2,
   corners `k{s}-sw/se/ne/nw` at bays +/- 6 m, two-way crossovers at every
   bay column (`x{s}-{c}-s/n` where a leg has no bay), trunks `k{s}-nw` ->
   `k{s+1}-sw` and `k{s+1}-se` -> `k{s}-ne`. `add_stocker` on it: split the
   spine 0 south leg, port 2 m below. `add_intrabay`: rail from the front
   to the farthest tool either way. Large fab, flow-ordered, 60 vehicles:
   2 rows 33.5 -> 12.5 M lot-m/month, move 2.93 -> 2.36 min, CT 141.3 ->
   139.7 h; 4 rows 43.7 -> 17.5, CT 141.5 -> 140.2 h; blocking + ports on
   the line: 0.1 min blocked, no deadlock (tests
   `crates/wafertwin-layout/tests/spine.rs`).
   Annealing and row counts done 2026-12-13 (no schema change):
   `rows::optimize` runs `anneal` (ANNEAL_RUNS 4 from the best so far,
   `PyRandom::new(run)`, 4000 swaps a group, T0 = mean uphill delta of
   20 n random swaps, geometric to 1e-3) + `swaps` polish, kept only if
   shorter; matches brute force on 7 groups (test
   `annealing_finds_the_best_order_of_a_small_line`); 10x the moves gain
   nothing. `Rows` (Fewest default | Fixed(r) | Best: counts whose bays
   fit, least `flow_distance_m`), solver field `rows`, registry config
   `{"rows": n|"fewest"|"best"}` (`rows_of`), `generate_with`, CLI
   `--layout-rows`, Python `BayRowsSolver(rows=)`; bay-grid rejects
   config. Large fab: flow distance ~-10 %, moves -3-5 %, CT within noise;
   2 rows best for rows and spine (example `layout_bench`). Open: RL
   solvers, bay length/shape objectives.
