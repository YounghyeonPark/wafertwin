# wafertwin

Open-source 3D digital twin of a semiconductor fab: from customer requirements
and drawings to a generated production line, a release-to-ship simulation and
a 3D playback.

> Status: **0.x, pre-alpha.** The end-to-end pipeline runs on a synthetic fab.
> Every module is deliberately simple so it can be replaced piece by piece.

```text
requirements ─► M1 ingest ─► M2 process ─┐
drawings                    M3 equipment ┴► M4 capacity ─► M5 layout ─► M6 AMHS
                                                              │
                         M10 connect (live) ─┐                ▼
                                             ├─► SimEvent ◄─ M7 simulation
                                             ▼
                                  M8 viewer (3D)   M9 analytics ─► back to M4/M5
```

All modules depend only on **M0 `wafertwin-core`**: the canonical schema, ids,
plugin registry and event bus. The schema is published as JSON Schema in
[`spec/`](https://github.com/YounghyeonPark/wafertwin/tree/main/spec) so tools in other languages can use the same contract.

## Quick start

One distribution, `wafertwin`: the Python API (`python/wafertwin`) and the
Rust engine (`crates/`) as the extension module `wafertwin._engine`.
Prebuilt wheels are on PyPI for Linux (x86_64, aarch64), Windows and macOS
(arm64, x86_64), Python 3.11 and later: `pip install wafertwin`.
The Rust crates are on crates.io under the same version: the command-line
tool with `cargo install wafertwin-cli` (binary `wafertwin`), the engine as
libraries (`wafertwin-core`, `wafertwin-sim`, ...; see ADR 0008 for building
their types).
From a checkout, building the engine needs a Rust toolchain
(<https://rustup.rs>).

```bash
uv sync                                   # builds the engine and installs wafertwin (or: pip install .)
uv run python examples/minifab/run.py     # writes examples/minifab/out/
uv run pytest
cargo run --release -p wafertwin-cli -- run examples/minifab/fabspec.json   # the same without Python
python -m http.server                     # then open:
# http://localhost:8000/apps/viewer/?scene=../../examples/minifab/out/scene.json
```

Add `&t=H` to open the viewer paused at hour H.

`examples/minifab/out/fab.usda` opens in usdview, NVIDIA Omniverse or Blender.

## What it does

The guide is at <https://younghyeonpark.github.io/wafertwin/>: every feature with
the studies behind its numbers, what did not work included.

| Command | Question | Guide |
| --- | --- | --- |
| `wafertwin run SPEC` | What does this line ship, and how fast? | [equipment](https://younghyeonpark.github.io/wafertwin/guide/equipment/), [dispatching](https://younghyeonpark.github.io/wafertwin/guide/dispatching/), [transport](https://younghyeonpark.github.io/wafertwin/guide/transport/), [sensors](https://younghyeonpark.github.io/wafertwin/guide/sensors/) |
| `wafertwin import`, `generate` | Where do I get a realistic fab? | [SMT2020](https://younghyeonpark.github.io/wafertwin/guide/smt2020/), [synthetic fabs](https://younghyeonpark.github.io/wafertwin/guide/synthetic-fab/) |
| `wafertwin tune` | How many lots should the line hold? | [release control](https://younghyeonpark.github.io/wafertwin/guide/release-control/) |
| `wafertwin tune-pm`, `tune-joint` | How often should PMs come? | [PM intervals](https://younghyeonpark.github.io/wafertwin/guide/pm-search/), [with the limit](https://younghyeonpark.github.io/wafertwin/guide/joint-search/) |
| `wafertwin downtime` | What do PMs, failures and setups cost? | [downtime](https://younghyeonpark.github.io/wafertwin/guide/downtime/) |
| `wafertwin improve` | A tool more, shorter setups, fewer failures: what first? | [levers](https://younghyeonpark.github.io/wafertwin/guide/improve/), [objectives](https://younghyeonpark.github.io/wafertwin/guide/improve-objectives/), [budgets](https://younghyeonpark.github.io/wafertwin/guide/improve-sets/) |
| `wafertwin keep-up`, `load-curve` | What release plan can the line follow? | [release plans](https://younghyeonpark.github.io/wafertwin/guide/release-plans/) |
| `wafertwin break-even` | When does a PM pay? | [break-even](https://younghyeonpark.github.io/wafertwin/guide/break-even/) |
| `wafertwin fit` | What does an event log say about failures? | [the fit](https://younghyeonpark.github.io/wafertwin/guide/failure-fit/), [several logs](https://younghyeonpark.github.io/wafertwin/guide/failure-logs/), [PM plans](https://younghyeonpark.github.io/wafertwin/guide/pm-plans/) |

`wafertwin --help` lists every option. The same functions are in Python
(`wafertwin.*`, `wafertwin._engine`) and as Rust crates. Floor plans can also be
read from images, DXF, IFC and scans ([drawings](https://younghyeonpark.github.io/wafertwin/guide/drawings/)).

Equipment types carry their failures, maintenance and sensors:

```json
{
  "id": "ETCH", "name": "Plasma etcher", "footprint_m": [2.5, 3.5],
  "mtbf_h": 150, "mttr_h": 4, "failure_dist": "weibull", "weibull_shape": 1.8,
  "degradation_window_h": 12,
  "sensor_template": "etch",
  "sensors": [{"id": "endpoint_oes", "name": "Endpoint OES intensity", "unit": "a.u.",
               "level": {"PROD": 850, "IDLE": 0}, "noise_std": 12,
               "drift_to_failure": -180, "low_limit": 720, "drift_states": ["PROD"]}]
}
```

A failure shows in the synthetic sensor data before it comes, and every reading
has its label (`minutes_to_failure`). All numbers in the examples are illustrative.

Runs are fast enough to search with: 90 days of SMT2020's HVLM (1,443 tools,
14 million events) simulate in about 3 s, and with `--stream` a year of a
251-tool fab stays within 1 GB ([large runs](https://younghyeonpark.github.io/wafertwin/guide/large-runs/)).

## Modules

| Python / crate | Module | What it does now | Next |
| --- | --- | --- | --- |
| `core` / `wafertwin-core` | M0 | Pydantic schema, `fab://` ids, plugin registry, event bus, JSONL log | NATS adapter |
| `ingest` / `wafertwin-ingest` | M1 | `fabspec-json` reader, SMT2020 workbooks (`smt2020-xlsx`), SMAT2022 floors and OHT networks (`smat2022`), floor-plan images (`floorplan`), DXF (`cad`), IFC (`ifc`), scanned line drawings with OCR tags (`scan`) | tools that are not rectangles in drawings, requirement documents |
| `process` / `wafertwin-process` | M2 | Route analysis (re-entrancy, raw process time) | SMT2020 import, ViennaPS plugin |
| `equipment` / `wafertwin-equipment` | M3 | Catalog, reliability models (exponential/Weibull failures, lognormal repairs) | USD asset library, AAS (BaSyx) |
| `sensors` / `wafertwin-sensors` | M3 | Sensor sets per equipment type, synthetic readings with failure precursors, recipes, ageing, sensor faults, alarms, RUL and fault labels, alarm statistics, common-cause faults, run-to-run control | Faults learned from real sensor data |
| `capacity` / `wafertwin-capacity` | M4 | Static capacity model → tool counts | Product mix, setup losses |
| `layout` / `wafertwin-layout` | M5 | `bay-grid` solver, `bay-rows` solver (rows of bays ordered by lot flow), `bay-spine` solver (rows facing each other across an AMHS aisle), `.usda` export | RL solvers, bay-length objectives |
| `amhs` / `wafertwin-amhs` | M6 | Interbay OHT loop, line stocker, intrabay rails with tool load ports, networks from drawn rails, shortest-path travel time with speed limits and acceleration | Single-track two-way rails, several stockers a bay |
| `sim` / `wafertwin-sim` | M7 | Heap-based DES, batching, dispatchers (FIFO, LIFO, SPT, EDD, critical ratio, least setup, critical queue time first, work in next queue), lot priorities and super hot lots, setups and setup campaigns, LTL dedication, rework, critical queue times with start control, random process/PM/release times, breakdowns (preempt-resume), PM, condition-based maintenance policies, AMHS vehicle contention, bay buffers with stockers, sampling | Product-specific setup matrices, several lanes |
| `analytics` / `wafertwin-analytics` | M9 | Cycle time, throughput, utilization, availability, failures, MTTR, alarms, queue time | Dashboards, scenario comparison |
| `connect` / `wafertwin-connect` | M10 | Replay a log as live data | MES, SECS/GEM, OPC UA adapters |
| `viewer` / `wafertwin-viewer` | M8 | Scene export for `apps/viewer` (Three.js): tool states, lots in transit, AMHS vehicles, bay vehicles on the intrabay rails | Omniverse backend |

## Extending

Every swappable part is a plugin found through Python entry points, or a trait in
`wafertwin_core::plugins` for Rust: ingest, layout solvers, dispatchers,
maintenance policies, viewers and live sources. Dispatchers and maintenance
policies written in Python run inside the engine ([how to](https://younghyeonpark.github.io/wafertwin/guide/extending/)).

```python
class LeastSlack:
    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].due_t - now - queue[i].remaining_process_min)


registry.register("dispatchers", "least-slack", LeastSlack)
```

## Repository layout

```text
crates/     the Rust engine: one crate per module, the `wafertwin` CLI, the PyO3 bindings
python/     the Python API, namespace package `wafertwin.*` (built with crates/wafertwin-py by maturin)
tests/      Python tests against the engine and the frozen fixtures
apps/       viewer (static web app), api (planned)
spec/       generated JSON Schemas, the cross-language contract
examples/   runnable end-to-end examples on synthetic data
docs/       mkdocs site: the guide (docs/guide) and architecture decision records (docs/adr)
```

## Data policy

Never commit customer, fab or production data, including "anonymised" data.
Examples use synthetic fabs only. See [CONTRIBUTING.md](https://github.com/YounghyeonPark/wafertwin/blob/main/CONTRIBUTING.md).

## License

Apache-2.0. Third-party datasets (for example SMT2020) and 3D assets keep their
own terms and are not redistributed here.
