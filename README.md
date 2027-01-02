# wafertwin

Open-source 3D digital twin of a semiconductor fab: from customer requirements
and drawings to a generated production line, a release-to-ship simulation and
a 3D playback.

> Status: **0.1, pre-alpha.** The end-to-end pipeline runs on a synthetic fab.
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
[`spec/`](spec/) so tools in other languages can use the same contract.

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

## A realistic fab: SMT2020

The SMT2020 testbed (Kopp, Hassoun, Kalir and Mönch, IEEE Trans. Semicond.
Manuf. 33(4), 2020) describes four fabs at production scale, e.g. HVLM: 106
tool groups, 1,443 tools, two routes of 583 and 343 steps. Its workbooks
carry no license, so they are not in this repository. Download them from
the authors (FernUni Hagen) or the
[SMAT2022 repository](https://github.com/kwoo-lee/SMAT2022) and run one
directly:

```bash
wafertwin run SMT_2020_Model_Data_-_HVLM.xlsx --horizon-h 4320 --out out-smt
wafertwin import SMT_2020_Model_Data_-_HVLM.xlsx   # or: convert to a fab spec and list what is not modelled
```

In Python, `ingest.load(path)` reads the workbook. Its `tool_groups` replace
`capacity.plan`, and `ingest.read_smt2020(path)` also returns the notes.

### Its floor and rails: SMAT2022

SMAT2022 (Lee, Song, Chang and Park, WSC 2023) adds the floor and the OHT
network to each SMT2020 model. Each model has a workbook with the sheets
`Address`, `Rail`, `Bay`, `Equipment`, `Port`, `VehicleType`, `Vehicle`,
`PortType` and `ZCU`. It has no license either. Pass it along with the
SMT2020 workbook of the same model:

```bash
wafertwin run SMT_2020_Model_Data_-_HVLM.xlsx --smat SMAT_2022_Model_Data_-_HVLM.xlsx --vehicles 500
```

The SMAT2022 workbook supplies the parts of the run that are otherwise
generated:

- The bays are the intrabays. Each is the box around its rails and tools.
- The tools stand where the `Equipment` sheet puts them, under their own
  names.
- The rails come from `Address` and `Rail`, in millimetres. They are split
  at the ports: the first port of each tool, the in-port of each bay
  stocker, and the first `COMMIT` port, where lots start and ship.
- There are 500 vehicles at 5 m/s.

Each bay gets a port where the rail enters it from an interbay. The
simulator keeps one bay per tool group, but 30 of the 106 HVLM groups stand
in two or more bays. A group's queue is in the bay with most of its tools.
A lot for one of its tools elsewhere rides on from there over the rails,
and when it is done it leaves from that tool's own bay. With
`--deliver-to-tool-bay` that ride is a move of its own after track-in:
with `--vehicles` a vehicle carries the lot to the tool's bay, and the
tool loads until the job's last lot is there. HVLM, 500 vehicles, 90 days:
moves +17 % (1.48 -> 1.73 M), 2,659 lots / 780.8 h against 2,628 / 792.8
h; LVHM_E 3,786 / 664.2 h against 3,792 / 663.5 h, within the noise.
`--send-to-free-tool` (with it) sends a lot to the bay of a free tool of
its group when none is free in the group's bay, and a free tool takes the
lots in its own bay first, so fewer lots ride on after track-in. HVLM, same
setting, mean of seeds 0-2: moves -5 % (1.73 -> 1.64 M for seed 0),
2,625 lots / 790.9 h against 2,624 / 790.6 h. `--pre-dispatch` (with
`--deliver-to-tool-bay`, `Scenario.pre_dispatch`) binds a lot at its move's
start to the tool of its group ready for it first: the later of its
arrival at the tool's bay and the end of the tool's job plus the work
already bound to it. The lot goes to that tool's bay and only that tool
runs it; a failure or PM of the tool lets its lots go to any tool. HVLM,
same setting, seeds 0-2: moves 1.72 -> 1.49 M (-14 %, as many as without
the ride after track-in), 2,662 lots against 2,638 (seeds 2,660-2,663
against 2,626-2,662), cycle time 791.7 against 790.3 h (within the noise);
`--send-to-free-tool` here 1.64 M, 2,636 / 790.8 h. The `Delay` groups have no tools
on the floor. They wait in the bay of the group most often run just before
them.

Not modelled, and listed with the layout issues:

- zone control units
- the side-track and under-track buffers
- the other ports of a tool
- the length of curves (taken along their chord; their 1 m/s speed limit
  is modelled, as `AmhsEdge.max_speed_m_s`)
- the vehicles' minimum distance (`--rail-blocking` spacing stands for it)

The vehicle type's acceleration and deceleration (2 and 3.5 m/s² at 5 m/s)
are read: every trip starts and ends at a standstill and takes ~2 s
longer. HVLM, 500 vehicles, 90 days: mean move 3.17 -> 3.23 min, 2,640
lots / 788.1 h against 2,628 / 792.8 h (within the noise; without vehicles
2,611 / 792.5 against 2,620 / 786.9).
`--vehicle-accel A` (`--vehicle-decel D`) sets them on any graph.

All four models over 90 days, FIFO. Each cell gives lots shipped / mean
cycle time in hours:

| model | tools | generated layout, travel times | SMAT2022 rails, travel times | SMAT2022 rails, 500 vehicles | move (min) | vehicles busy |
| --- | --- | --- | --- | --- | --- | --- |
| HVLM | 1,443 | 2,637 / 791.4 | 2,620 / 786.9 | 2,628 / 792.8 | 3.17 | 8 % |
| LVHM | 1,313 | 2,987 / 699.3 | 2,949 / 699.9 | 2,942 / 696.0 | 3.16 | 7 % |
| HVLM_E | 1,535 | 3,538 / 711.7 | 3,445 / 718.4 | 3,444 / 716.7 | 3.17 | 10 % |
| LVHM_E | 1,468 | 3,893 / 651.5 | 3,840 / 657.7 | 3,792 / 663.5 | 3.15 | 10 % |

With the PM phases staggered over each group's tools (`--pm-stagger`,
see `wafertwin downtime` below; the workbooks give every tool the same
first PM), HVLM ships 3,035 +/- 8 lots at 717.3 h instead of 2,669 +/- 32
at 786.7 h (generated layout, 5 seeds).

A run takes 6-11 s with travel times only and 18-24 s with vehicles.
Transport limits none of the four fabs. The SMAT2022 floor costs at most
2 % of cycle time against the generated layout, and a lot waits about
0.25 min for a vehicle.

The `_E` models add engineering lots. Their workbooks list these lots one
by one on a `Lotrelease ... Engineering` sheet: over 2018-2025, 1-10
wafers each. wafertwin releases each such lot type at a constant interval
(the span divided by the lots), with the mean wafers a lot and the mean
due allowance. The notes say so.

Two corrections led there. First, lots used to go back through their
queue's bay before leaving: 2,612 lots shipped at 784.2 h with travel
times only. Leaving from the tool's own bay gave 2,663 lots at 775.5 h.
Second, curves were run at the vehicle speed. Their 1 m/s limit makes the
mean HVLM move 8 % longer (2.94 -> 3.17 min with 500 vehicles). Vehicles
take the fastest path, not the shortest. With rail blocking as well
(`--rail-blocking 1` or `2`, 30 days), vehicles are blocked 0.0 min a
move: zone control units, which stop vehicles at merges, would have
nothing to resolve at this load. A lot waits 0.25 min for a vehicle, and the vehicles are busy 7 % of the time. Transport is not
what limits this fab.

## A large synthetic fab

The mini fab is too small to congest an AMHS. `wafertwin generate` writes a
synthetic fab spec of any size: nine process families (litho, etch, CVD,
PVD, wet, furnace, implant, CMP, metrology) split into `--tool-types` tool
groups by their share of the work, `--products` routes of `--layers` mask
layers (front end, contacts, metal), each step on its family's least
loaded group, process times +/- 20 % drawn from `--seed`, and a cleanroom
sized for the capacity plan. The numbers are illustrative.

```bash
wafertwin generate --out large.json      # 30 groups, 3 products x 20 layers (147 steps), 40,000 wafers a month
wafertwin run large.json --horizon-h 720 --format parquet --scene-hours 24     --vehicles 60 --stocker --intrabay --rail-blocking 2
```

In Python: `ingest.synthetic_fab(tool_types=30, layers=20, ...)` returns the
document. The default fab has 251 tools in a 490 m x 36 m cleanroom; 30 days
(seed 0, with failures) take ~10 s:

| AMHS | lots shipped | mean CT (h) | vehicle wait (min) | vehicle util. | blocked (min) |
| --- | --- | --- | --- | --- | --- |
| travel time only | 1,299 | 138.0 | - | - | - |
| 60 vehicles, stocker | 1,293 | 138.3 | 0.18 | 0.30 | - |
| 30 vehicles, stocker, intrabay, blocking 2 m | 751 | 257.9 | 69.5 | 0.89 | 0.0 |
| 40 vehicles, stocker, intrabay | 1,273 | 147.6 | 0.91 | 0.67 | - |
| 60 vehicles, stocker, intrabay | 1,277 | 145.9 | 0.22 | 0.39 | - |
| 60 vehicles, ..., blocking 2 m | 1,275 | 146.6 | 0.22 | 0.39 | 0.0 |
| 120 vehicles, ..., blocking 8 m | 1,273 | 145.9 | 0.04 | 0.19 | 0.02 |
| 40 vehicles, ..., blocking 2 m, ports on the line | 1,267 | 148.7 | 1.39 | 0.71 | 0.15 |
| 60 vehicles, ..., blocking 2 m, ports on the line | 1,274 | 146.3 | 0.28 | 0.40 | 0.12 |
| 120 vehicles, ..., blocking 2 m, ports on the line | 1,275 | 146.1 | 0.05 | 0.19 | 0.07 |

Intrabay transport adds ~8 h over 147 steps (~3 min a step). Too few
vehicles saturate the fleet and the line (30 vs 40). Rail blocking stays
negligible while a vehicle loading at a port stands off the rail. With ports
on the main line, moves wait 0.07-0.15 min for vehicles stopped ahead
(about 3 % of a 4.6 min move, ~0.4 h of cycle time over 147 steps); the
loop has one lane, so there is no overtaking.

The `bay-rows` solver (`--solver bay-rows`) puts the bays in as many rows
as the cleanroom's width holds, and the AMHS loop snakes along the rows'
fronts. It orders the bays by lot flow: `capacity.group_flows` gives the
lots a month between tool groups, and pairwise swaps (from the groups'
order and from a greedy chain along the heaviest flows), then simulated
annealing (seeded, ~0.1 s for 30 groups) shorten the flow-weighted
distance on the loop (`layout.flow_distance_m`).
`wafertwin generate --rows 3` sizes the cleanroom for three rows
(170 m x 98 m instead of 490 m x 36 m). Same fab, 30 days, 60 vehicles,
stocker, intrabay:

| layout | flow distance (M lot-m a month) | mean move (min) | mean CT (h) |
| --- | --- | --- | --- |
| `bay-grid`, one row, group order | 104.4 | 4.62 | 145.9 |
| `bay-rows`, one row, by flow | 48.9 | 3.34 | 142.6 |
| `bay-rows`, three rows, group order | 96.2 | 3.77 | 143.4 |
| `bay-rows`, three rows, by flow | 42.4 | 3.00 | 142.0 |

Ordering by flow halves the distance and saves ~3 h of cycle time; rows
save a little more on top. Annealing after the swaps (in all tables here)
shortens the distance by another ~10 % (swaps alone: 55.6 and 47.9) and the
mean move by 3-5 %. The cycle time stays within its run-to-run noise
(+/- 0.3 h), because transport is a small part of it.

The `bay-spine` solver (`--solver bay-spine`) pairs the rows: the first
row of a pair faces north (`Bay.faces`), the second south, across a 6 m
aisle (a spine). Each aisle has a racetrack, east past one side and west
past the other, with crossovers at every bay column, so a move rarely goes
round the loop; spines are joined at the west and east ends. Same fab, 30
days, 60 vehicles, stocker, intrabay, both ordered by flow:

| layout | flow distance (M lot-m a month) | mean move (min) | mean CT (h) |
| --- | --- | --- | --- |
| `bay-rows`, two rows (250 m x 67 m) | 29.9 | 2.82 | 141.0 |
| `bay-spine`, one spine | 12.4 | 2.35 | 139.8 |
| `bay-rows`, four rows (138 m x 129 m) | 39.0 | 2.95 | 141.4 |
| `bay-spine`, two spines | 15.8 | 2.44 | 140.3 |

The spine cuts the distance by ~60 % and vehicle utilization by a fifth
(0.24 -> 0.20); with rail blocking and ports on the line moves are blocked
0.1 min each, with no deadlock at the crossovers.

Both solvers take the number of rows as a setting (`--layout-rows R`,
`{"rows": R}`, Python `layout.BaySpineSolver(rows=R)`); `best` tries every
row count whose bays fit the cleanroom and keeps the one with the least
flow distance. More rows are not shorter by themselves. Flow distance in M
lot-m a month by row count, same fab, the cleanroom's size left aside
(`cargo run --release -p wafertwin-cli --example layout_bench -- SPEC`):

| rows | 1 | 2 | 3 | 4 | 5 | 6 |
| --- | --- | --- | --- | --- | --- | --- |
| `bay-rows` | 48.9 | 29.9 | 42.4 | 39.0 | 46.5 | 44.5 |
| `bay-spine` | 23.8 | 12.4 | 18.2 | 15.8 | 18.5 | 18.9 |

Two rows are best for this fab. Even counts suit the spine, which leaves an
odd last row without a partner. The bays' area changes by less than 20 %
over these counts.

Bay buffers (`--bay-buffer K`, `Scenario.bay_buffer`) give each bay room for
K lots per tool, counting the lots queued there and on their way; a lot
whose bay is full goes to the nearest stocker (`--bay-buffer` adds one in
the middle of each AMHS lane) and comes back when a place frees (`store` /
`retrieve` events, `kpis.json` `storage`). Same spine fab planned at 95 %
utilization, 30 days, 60 vehicles:

| bay buffer | lots stored | mean stored (min) | moves | mean CT (h) |
| --- | --- | --- | --- | --- |
| none | 0 | - | 208,019 | 154.8 |
| 2 lots per tool | 4,230 | 31.0 | 212,239 | 154.6 |
| 1 lot per tool | 18,870 | 21.7 | 226,544 | 155.7 |

A fixed room smaller than a batch starves batch tools (2 lots a bay jams
the line at the 4-lot furnaces), hence the room per tool.

Stockers can be limited too: `--stocker-lots N` (`BayBuffer.stocker_lots`)
caps a stocker at N lots, those on their way included (a full one passes
the lot to the next nearest; with all full it goes to its bay anyway), and
`--stocker-handling MIN` (`BayBuffer.handling_min`) and `--stocker-cranes N`
(`BayBuffer.cranes`, default 1) give each stocker N cranes that store and
retrieve one lot at a time each. A lot goes to the stocker with room where
the cranes' backlog plus the rail minutes to its bay is least (without
handling: the nearest). The spine fab has three stockers (the line's and
one per aisle), and one aisle's buffer is the nearest for most bays. Same
run:

| bay buffer, stockers | lots shipped | lots stored | mean stored (min) | mean CT (h) |
| --- | --- | --- | --- | --- |
| 2 per tool, no handling | 1,244 | 4,230 | 31.0 | 154.6 |
| 2 per tool, crane 2 min, nearest stocker only | 675 | 7,607 | 1,374 | 191.8 |
| 2 per tool, crane 2 min | 1,243 | 3,905 | 32.0 | 155.2 |
| 2 per tool, 2 cranes of 4 min | 1,243 | 3,951 | 37.1 | 154.5 |
| 1 per tool, no handling | 1,240 | 18,870 | 21.7 | 155.7 |
| 1 per tool, crane 2 min | 1,205 | 17,538 | 59.8 | 156.2 |
| 1 per tool, 2 cranes of 2 min | 1,237 | 18,066 | 22.4 | 155.5 |

With only the nearest stocker (the first version), a 2-minute crane at the
busy aisle's stocker keeps up until a burst on day 12. After that, lots
waiting for the crane hold their bay places, so more lots are stored than
it can hand out, and the line does not recover. Weighing the crane backlog
spreads the lots over the stockers and avoids the collapse. With 1 lot per
tool a second crane is needed.

`--hold-at-origin` (`BayBuffer.hold_at_origin`) keeps a lot for a full bay
where it is instead: on the port of the tool it left, or at the line's
stocker before its first step. It moves straight to its bay when a place
frees. Its wait is recorded as `store` / `retrieve` at that location, and no
buffer stockers are needed. By default, a held lot blocks nothing at its
tool. Same run, with the current layout solver:

| bay buffer | lots stored or held | mean wait (min) | moves | mean CT (h) |
| --- | --- | --- | --- | --- |
| none | 0 | - | 207,899 | 154.7 |
| 1 per tool, stockers | 17,551 | 22.6 | 225,222 | 154.4 |
| 1 per tool, at origin | 18,792 | 24.1 | 208,079 | 155.0 |
| 2 per tool, stockers | 4,191 | 32.8 | 212,253 | 155.0 |
| 2 per tool, at origin | 4,208 | 34.7 | 207,798 | 154.5 |

Holding at the origin saves the detour through a stocker (8 % fewer moves
at 1 lot per tool) for the same cycle time. A lot then waits a little
longer, because its trip to the bay starts only when the place frees.

In a real fab, a held lot takes up the tool's load port. `--port-lots N`
(`BayBuffer.port_lots`) lets a tool's port hold N such lots. A tool whose
port is full takes no job and goes to state `BLOCKED` until a lot leaves.
`GroupKpi.blocked_share` gives the share of time in that state. A PM, a
maintenance or a failure can still start on a blocked tool.

Blocking can jam the line for good. Take a route A -> B -> A: A's tools
wait with lots for a full bay B, while B's tools wait with lots for a full
bay A. The simulator finds such a circle when a tool blocks and stops with
`SimError::PortDeadlock` (a `RuntimeError` in Python). Small test lines
with one place per tool jam within hours.

On the large spine fab over 30 days, 1 lot per tool and 2 per port, blocking
costs 4 % of the output (1,198 vs 1,245 lots shipped) and 4 h of cycle time
(159.0 vs 155.0 h), and the WET groups are blocked 4-5 % of the time.
With 2 lots per tool and 4 per port the run is back to 1,239 lots and
154.8 h. No run on that fab jammed.

## From a floor-plan drawing

`wafertwin.ingest.floorplan` reads an existing line from a floor-plan image
(`pip install wafertwin[image]`: NumPy and OpenCV). It reads a drawing made to
a simple convention: a cleanroom wall, a frame around each bay with the
bays' front (the AMHS side) at the bottom, and each tool as a filled
rectangle in its equipment type's colour. Text and thin lines are ignored.
The scale comes from `metres_per_px` or from the cleanroom's known width.
The result has the layout (in the `bay-grid` solver's coordinates), the
tool groups and the site; they take the place of `capacity.plan` and
`layout.generate`:

```python
from wafertwin.ingest.floorplan import Legend, read_floorplan

legend = Legend(tools={"LITHO": (200, 40, 160), "ETCH": (40, 170, 90)})
plan = read_floorplan("plan.png", legend, cleanroom_width_m=120, equipment=fab.equipment)
plan.issues  # tools in no bay, unknown colours, footprints that do not match, touching tools
events = sim.run(
    fab.products, fab.routes, plan.tool_groups, plan.layout, scenario, amhs.build_loop(plan.layout), fab.equipment
)
```

`render_floorplan` draws a layout to the same convention.

CAD drawings are read from DXF (export DWG to DXF;
`pip install wafertwin[cad]`) by `wafertwin.ingest.cad.read_dxf`: each tool
is an insert of a block named after its equipment type (or mapped to one,
`blocks={"ASML_NXT": "LITHO"}`), whose extent is the footprint, with an `ID`
attribute for the tool's name; bays are closed polylines on layer `BAY`, the
cleanroom on `WALL`; units from `$INSUNITS`. Other blocks (doors, columns)
are skipped and listed in `issues`, as are tools whose block differs from
the catalogue footprint. `write_dxf` writes a layout that way. A drawing may
also carry the AMHS: rails as lines or polylines on `RAIL` (one way, in
drawing direction) or `RAIL2` (both ways), ports as points on `PORT` (in a
tool block, or within 0.5 m of a tool: its load port; else the nearest
bay's port) and stockers on `STOCKER`; `FloorPlan.amhs` is then the
network, ready for the simulator. `examples/minifab/floorplan.dxf` draws the
loop, a stocker and intrabay rails; read back, it gives the same rail
distances and the same simulation as the network it was drawn from.

BIM models are read from IFC (IFC2X3, IFC4, IFC4X3; `pip install
wafertwin[cad]` brings ifcopenshell) by `wafertwin.ingest.ifc.read_ifc`:
tools are building element proxies, furnishing or distribution elements
(e.g. `IfcFlowTerminal`) whose `ObjectType`, or else type object name, is
the equipment type (or mapped to one, `types={"ASML_NXT": "LITHO"}`), with
`Tag` (else `Name`) as the tool's name; footprint and rotation come from the
body and its placement; bays are spaces named `BAY...`, the cleanroom the
space named `CLEANROOM` (else the largest other one). Units follow the
model. `write_ifc` writes a layout that way (IFC4, millimetres; the mini fab
is `examples/minifab/floorplan.ifc`), and it reads back exactly. The AMHS
comes from elements of any class whose `ObjectType` is `RAIL` (one way, in
point order) or `RAIL2` (both ways), each with an `Axis` polyline, and
`PORT` and `STOCKER` elements at their placement point. Ports go to tools or
bays as in DXF, and `FloorPlan.amhs` is the same network. `write_ifc(amhs=)`
writes rails, ports and stockers as `IfcTransportElement`. The mini fab's
model holds its interbay loop, a stocker and intrabay rails, and simulates
exactly as the network it was drawn from.

Plotted or scanned line drawings (black outlines, no colours) are read by
`wafertwin.ingest.scan.read_scan`. The regions closed outlines enclose nest:
the largest is the cleanroom, one holding tool-sized regions a bay, one
holding none a tool. A tool's type and name come from the tag written in it
(`LITHO-02`), read by OCR (`pip install wafertwin[ocr]`: RapidOCR on ONNX
Runtime, which downloads its models, ~30 MB, on first use; or pass any
`ocr` callable). OCR's usual confusions (0/O, 1/I) are undone and the type
is matched to the catalogue. Without a readable tag the type comes from the
footprints the outline fits; where several fit (ETCH and CVD in the mini
fab), `issues` says so. A skewed scan is straightened first; the mini fab,
turned 1.2°, blurred, JPEG-compressed and noisy, reads back to within
0.1 m with every tag right (`examples/minifab/floorplan_scan.png`,
`drawing.py --scan`).
`examples/minifab/drawing.py` reads `examples/minifab/floorplan.png` (the mini
fab, 20 px per metre), `floorplan.dxf` or `floorplan.ifc` and simulates it; edit the drawing
to move or add tools.
A rendered plan reads back exactly; after JPEG compression (quality 60),
blur and noise, positions are within one pixel. Scanned CAD drawings with
hatching, symbols and dimension lines need more than this convention; that
is the next step.

**What is modelled:**
- tool counts, batching, loading times and cascading tools;
- exponential breakdowns;
- one product per lot type, with SMT2020's release rate and due date
  (`due_flow_factor`);
- sampled metrology steps (`sampling_probability`: that share of lots runs
  them, the others skip them);
- preventive maintenance (sheet `PM`), time based or by wafer count, at the
  mean duration;
- lot priorities (`PRIORITY`) and super hot lots (`SUPERHOTLOT`);
- setups: each step's setup state and time, the sequence-dependent times of
  sheet `Setups` with their minimal runs (setup campaigns), and
  `Setupavoidancerule` as the `ls` dispatcher (so is a `Least Setuptime`
  ranking in a group with setups). The `Setup_Matrix_*` sheets give setup
  times from step to step; the import checks them against the setup states
  and notes the result (in the published workbooks 237 of 238 agree);
- LTL dedication (`STEP FOR LTL DEDICATION`): the later of the two steps
  runs on the tool that ran the earlier one. The published workbooks give
  it at the earlier step, pointing forward (HVLM 18 steps, LVHM 73, HVLM_E
  29, LVHM_E 105);
- rework (`REWORK PROBABILITY`, back to `STEP FOR REWORK`) and critical queue
  times (`CQT`): a late track-in is recorded as a `queue_time_violation`
  event and counted in the KPIs; the lot carries on;
- random times: uniform process times and PM durations (mean +/- `OFFSET`)
  and exponential release intervals;
- transport (`Transport`, 7.5 +/- 2.5 min uniform): the AMHS model sets the
  travel times; `run --transport-min 7.5 --transport-offset 2.5`
  (`Scenario.transport_min`, `transport_offset_min`) uses SMT2020's instead.
  HVLM 90 days: fixed 7.5 min 2,677 lots / 796.2 h, uniform 2,657 / 795.9
  h, the generated AMHS 2,637 / 791.4 h.

Super hot lots (`SuperHotLotFIRST_and_Reservation`) go first in every
queue and hold a tool at their next step from their move there; with
`run --reserve-ahead` they hold it from their track-in at the current step
(SMT2020's reservation). On HVLM (90 days) that changes little: a super hot
lot's 726 h are 620 h of processing and 56 h of transport.

**Not modelled yet** (listed by `import`): other distributions than
uniform and exponential (their means are used; all setup times in the
workbooks are constant).

At this scale, write Parquet and keep the 3D scene short:

```bash
wafertwin run SMT_2020_Model_Data_-_HVLM.xlsx --horizon-h 4320 --format parquet --scene-hours 24
```

With these options, 180 days of HVLM take about 20 s. The run makes 31
million events: 200 MB as `events.parquet` instead of 3.9 GB as JSONL, and
`scene.json` shrinks from 489 MB to 0.2 MB. Mean cycle time is 578 h and the
bottleneck is `Diffusion_FE_100`, with FIFO everywhere. That figure
predates the import of the PM sheet. With its weekly, monthly and quarterly
PMs, `Planar_FE_77` and `Planar_FE_79` are down 17 % of the time and run
95 % of the rest. The line then ships fewer lots than it releases: 6,425
shipped of 10,298 in 180 days, with a mean cycle time of 1,072 h. WIP grows
from 2,514 lots at 90 days to 3,873 at 180 and 5,398 at 360. The other three
models grow too (180 days, FIFO: LVHM 6,875 of 10,300 shipped, HVLM_E
8,603 of 11,330, LVHM_E 9,586 of 12,364).

By default, all events stay in memory during a run. Their ids and states
are shared (`Arc<str>`, one allocation per distinct text), about 145 bytes
per event. On the large synthetic fab over 365 days (19 million events, 89
million sensor readings) the run peaks at 4.6 GB. When every event held its
own strings, the peak was 9.9 GB, with byte-identical output.

`--stream` (with `--format parquet`; Python `run(stream=True)`) holds no
events. The simulator writes them to a temporary Parquet file. Meanwhile,
each event goes into a per-tool index of what the sensors need: tool states,
jobs, failures, repairs and maintenances. A second pass over the file then
merges in the sensor alarms, writes `events.parquet` and computes the KPIs.
The output is the same byte for byte. On the same 365-day run, the peak
drops from 4.5 GB to 1.0 GB. The run takes 112 s instead of about 105 s,
because the events are written twice and read back once.

`--alarms-apart` (Python `run(alarms_apart=True)`) writes the sensor alarms
to their own file, `alarms.parquet` (or `alarms.jsonl`), in time order.
`events.parquet` then holds only the simulator's events. Merging the two
by time, alarms after events of the same time, gives the merged file
exactly (`wafertwin_cli::merge_alarms`). The KPIs and `scene.json` stay the
same. With `--stream` the second pass goes away: the temporary file becomes
`events.parquet`, and the KPIs and the scene window are taken while the
simulator runs. The same 365-day run takes 97 s instead of 118 s, and its
peak drops from 0.98 GB to 0.59 GB.

In Python, `sim.run_log(...)` keeps the events in the engine as an
`EventLog`:
- `analytics.compute`, `sensors.write_csv` and `sensors.write_parquet`, and
  the viewer take it like a list;
- `log.write_parquet(path)` and `EventLog.read_parquet(path)` save and load
  it;
- iterating it yields `SimEvent`s.

For HVLM over 90 days (14 million events) that is 3 s of simulation and
1 s of KPIs.

## Equipment failures and sensor data

Reliability and sensors are part of each equipment type in the fab spec:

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

- The simulator breaks tools down at random (calendar-time MTBF, sampled per
  tool from a reproducible seed); a batch in process resumes after repair.
  With an equipment type's `scrap_on_failure` (schema 0.57.0; 0 to 1,
  default 0) a failure during processing scraps the job with that
  probability: each of its lots leaves the line with a `lot_scrap` event
  (`value` = its wafers) and the tool is empty after the repair. A failure
  in a setup, a PM or an idle tool scraps nothing, no lot is released in
  its place, and the capacity plan does not allow for the loss. KPI
  `lots_scrapped`, in all and per group; `wip_end` leaves scrapped lots
  out, and `keep-up` and `load-curve` compare the lots shipped with those
  released and not scrapped.
- Failures that damage the tool: with an equipment type's `major_failure`
  (schema 0.58.0) a failure is a major one with `probability`, and its
  repair then takes that `mttr_h` on average instead of the type's. With
  `from_age_h` only failures of a tool that has run so long since a repair
  or a PM that restores it can be: PMs in time then prevent the major ones.

  ```json
  "major_failure": {"probability": 0.1, "mttr_h": 168, "from_age_h": 120}
  ```

  The `failure` event of a major one has the repair's hours as its `value`;
  KPI `major_failures` per group, `load-curve` counts them too. The
  capacity plan and `plan_pm` take the mean repair over both kinds (with
  `from_age_h` the share of major ones of a tool renewed by repairs alone).
  The lever `repairs:F` and `break-even` scale both kinds.
- Tools unlike their type: an equipment type's `tools` (schema 0.59.0) gives
  single tools, by id, their own `mtbf_h`, `failure_dist`, `weibull_shape`,
  `mttr_h`, `repair_dist`, `repair_cv`, `major_failure` or `pm` plans; what is
  left out is as the type has it (a tool with its own `mttr_h` has major
  failures only if they are given with it).

  ```json
  "tools": {"ETCH-02": {"mtbf_h": 50, "pm": [{"name": "clean", "every_h": 60, "duration_h": 1}]}}
  ```

  An id that is not one of the type's tools in the line stops the run. The
  capacity plan takes all tools as like the type. Levers, `tune-pm` and
  `break-even` change these tools with the others, and the lever `alike` makes
  them like the others: what it is worth to find and mend the cause. HVLM,
  one tool failing 8 times as often (every 21 h) in each of 12 types at once,
  mended one type at a time (180 days, 95 % of the release plan, PMs
  staggered, 10 seeds):

  | type | tools | cycle time saved, h | lots |
  | --- | --- | --- | --- |
  | Planar_FE_77 | 2 | 33.5 +/- 7.7 | +192 +/- 47 |
  | Dielectric_FE_130 | 4 | 6.8 +/- 4.3 | -2 +/- 23 |
  | Implant_128 | 10 | 4.7 +/- 3.8 | +20 +/- 25 |
  | Planar_FE_79 | 5 | 3.8 +/- 3.4 | +46 +/- 25 |

  The other eight (5 with 20 tools or more) are not clear. One bad tool
  counts where the group is the bottleneck and small.
- Preventive maintenance: an equipment type's `pm` plans stop each tool for
  `duration_h`, every `every_h` calendar hours (first after `first_h`) or
  every `every_wafers` wafers. A PM that falls due during processing or a
  breakdown starts when the tool would turn idle, and a failure that falls
  during a PM waits for its end. The tool state is `PM`, and KPI
  availability counts it as down time.

  ```json
  "pm": [{"name": "weekly", "every_h": 168, "duration_h": 4, "first_h": 24},
         {"name": "chamber clean", "every_wafers": 2000, "duration_h": 1}]
  ```
- Condition-based maintenance (ADR 0007): an equipment type's `monitoring`
  raises a `condition_alarm` `lead_h` before a share `recall` of its
  failures. The scenario's `maintenance_policy` answers it: `predictive`
  maintains the tool once its current job ends, `predictive-now` at once
  (the job resumes afterwards). A maintenance takes `maintenance_h` in state
  `PM` and averts the failure (a `predictive_maintenance` event); without a
  policy alarms are only recorded. `kpis.json` counts `condition_alarms` and
  `predictive_maintenances` per group, so policies can be compared on
  failures, availability and cycle time. `predictive-pm` maintains in the
  tool's next time-based PM when that comes within the lead time (one stop,
  as long as the longer of the two), `predictive-defer` waits up to half
  the lead while the group's queue holds more lots than tools up.

  ```json
  "monitoring": {"lead_h": 4, "recall": 0.8, "maintenance_h": 1.5}
  ```
  On the example (60 days, every type monitored as above) `predictive` cuts
  failures from 68 to 17 and mean cycle time from 13.4 h to 12.5 h.
  `false_alarms_per_week` adds alarms without a failure coming (no
  `value`); a policy acts on them too, so they cost maintenance time.
  `sensors.alarm_stats(events, alarms, tools)` measures recall, median lead
  and false alarms per week of the synthetic sensor alarms per equipment
  type, the numbers to set `monitoring` from. Mini fab, 60 days,
  monitoring set from them, a 1 h PM every 12 h on every type: no policy
  CT 14.95 h / availability 90.2 %, `predictive` 13.63 h / 90.9 %,
  `predictive-pm` 13.46 h / 91.2 %; `predictive-defer` changes nothing
  here (the queues seldom exceed the tools up).
- Vehicle contention: with `Scenario.vehicle_contention` (CLI `--vehicles
  N`) every move needs one of the AMHS graph's `vehicles`. A lot asks for
  one (`move_request`); the free vehicle nearest to it drives empty to its
  bay, loads it (`move_start` with `vehicle_id`) and delivers it. When none
  is free, lots wait, the highest priority first, then in request order.
  `kpis.json` gets a `transport` section: moves, mean and longest wait,
  mean empty run, mean move time and vehicle utilization, to size the fleet.
  The 3D viewer shows each vehicle above the rail, blue when loaded (from
  `scene.json`'s `vehicles`). Vehicles do not block each other on the rail
  yet. Without a stocker, fetching a lot from the line's start takes no
  empty run (they jump there in the viewer).
- Acceleration: `AmhsGraph.vehicle_accel_m_s2` and `vehicle_decel_m_s2`
  (CLI `--vehicle-accel A --vehicle-decel D`, Python `run(vehicle_accel_m_s2=)`;
  read from SMAT2022 workbooks) make every trip, loaded or empty, interbay
  or intrabay, start and end at a standstill: a trapezoidal speed profile,
  a triangular one when the trip is too short to reach full speed
  (`AmhsGraph::ramp_min`). Speed limits count as longer rail, so the ramps
  are those of full speed. With rail blocking the vehicle sets off later
  by the ramps' minutes and then drives edge by edge at full speed.
- Line stocker: `amhs.add_stocker(graph, name, x_m)` (CLI `--stocker`, which
  puts `STOCKER` in front of the first bay) adds a stocker port on the loop.
  Lots are released there and carried back there to ship, so every move,
  the first and the last too, is a real AMHS move with an empty run; the
  viewer draws the stocker.
- Intrabay rails: `amhs.add_intrabay(graph, layout, tool_groups, equipment)`
  (CLI `--intrabay`) runs a two-way rail up the middle of each bay's aisle
  and gives every tool a load port on its face towards the aisle. A job then
  starts when its lots have ridden from the bay's port to the tool (handling
  plus rail time; tool state `LOAD`, light blue in the viewer), and a lot's
  next move starts with the way back. On the mini fab (14 days) cycle time
  grows from 13.17 to 13.53 h. With `Scenario.intrabay_vehicles` N (CLI
  `--intrabay-vehicles N`, with `--intrabay` or `--smat`; not with
  `deliver_to_tool_bay`) each bay has N vehicles of its own for those
  rides: a job's lots ask for one at track-in and the job starts when the
  last is at the load port; a lot asks for one at track-out before its
  next move. First come first served, the free vehicle nearest to the
  ride's start (empty runs over the rail). `intrabay_move` events (value =
  minutes waited) and `kpis.json` `intrabay` (rides, vehicles, mean and
  longest wait). Mini fab 14 days: 1 a bay CT 13.53 -> 13.78 h (wait 0.38
  min), 2 a bay 13.56 h. HVLM on the SMAT rails, 500 vehicles, 90 days, 39
  bays of ~37 tools: 1 a bay jams (382 lots shipped, wait 9.5 min), 2
  a bay 1,232 lots, 4 a bay 2,547 / 802.6 h (wait 0.3 min), 6 and 8 a bay
  2,610 / 797.6 and 2,591 / 803.7 h against 2,640 / 788.1 h riding
  without vehicles. With `Scenario.intrabay_blocking` (a `RailBlocking`;
  CLI `--intrabay-blocking M`, `--intrabay-ports-on-line`; needs
  `intrabay_vehicles`) those vehicles drive edge by edge as under rail
  blocking, on a rail state of their own (the main line's vehicles do not
  see them): an edge holds `max(1, floor(L / spacing_m))`, and with
  ports on the line a vehicle loading or unloading stops the ones behind
  it. Each ride ends in an `intrabay_arrive` event (value = minutes
  blocked; only in this mode), `kpis.json` `intrabay.mean_blocked_min`.
  Two-way aisle rails are two lanes (no head-on conflicts). A lone
  vehicle takes as long as without blocking. HVLM, same runs, shipped /
  CT h (blocked min a ride):

  | vehicles a bay | free | spacing 2 m | + ports on the line |
  | --- | --- | --- | --- |
  | 4 | 2,547 / 802.6 | 2,565 / 808.0 (0.00) | 2,348 / 846.6 (0.25) |
  | 6 | 2,610 / 797.6 | 2,605 / 801.3 (0.00) | 2,547 / 810.1 (0.35) |
  | 8 | 2,591 / 803.7 | 2,613 / 795.4 (0.00) | 2,568 / 807.0 (0.41) |

  Spacing alone costs nothing (as on the main line); loading on the rail
  does: 4 a bay lose 8 % of the output (the wait for a vehicle grows from
  0.3 to 1.0 min), and 6 to 8 are needed to come within 3 %, where more
  vehicles wait more behind each other but less for a free one.
  `RailBlocking.lanes` (CLI `--lanes N` with `--rail-blocking`,
  `--intrabay-lanes N` with `--intrabay-blocking`; default 1) gives every
  edge N one-way lanes: it holds N times the vehicles, and a vehicle
  loading on the line stops the ones behind it only while every lane of
  its edge is held, so the others overtake it. HVLM, same runs, ports on
  the line, shipped / CT h (blocked min a ride):

  | vehicles a bay | one lane | two at the ports | two lanes | free |
  | --- | --- | --- | --- | --- |
  | 4 | 2,348 / 846.6 (0.25) | 2,487 / 815.1 (0.01) | 2,568 / 805.5 (0.01) | 2,547 / 802.6 |
  | 6 | 2,547 / 810.1 (0.35) | 2,606 / 797.8 (0.02) | 2,590 / 794.5 (0.02) | 2,610 / 797.6 |
  | 8 | 2,568 / 807.0 (0.41) | 2,588 / 798.0 (0.02) | 2,624 / 798.8 (0.02) | 2,591 / 803.7 |

  Two lanes everywhere win back the whole loss of loading on the rail: 4
  vehicles a bay do as well as without blocking (the wait for a vehicle
  falls from 1.0 to 0.3 min). `AmhsEdge.lanes` sets one edge's lanes
  (None: `RailBlocking.lanes`); `wafertwin_amhs::widen_at_ports(graph,
  n)` (CLI `--port-lanes N`) gives N lanes to the edges where vehicles
  stop to load: the edges into each port (a tool's load port, a stocker
  or a bay's `port-{bay}`, a junction on SMAT2022 rails), or into a
  spur's junction when the port ends a spur. On HVLM that is 1,124 of
  4,588 edges (2.85 of 11.2 km). There ("two at the ports" above) the
  blocked time is that of two lanes everywhere; seeds 0-2 at 4 a bay:
  2,517 lots shipped / CT 808.0 h, two lanes everywhere 2,551 / 807.2,
  free 2,546 / 803.3 (seeds spread +/- 25 lots). Without the bay ports
  (first version) the busy bay entries stayed one lane and 4 a bay lost
  half the blocked time only.
  `RailBlocking.single_track` (CLI `--single-track` with
  `--rail-blocking`, `--intrabay-single-track` with
  `--intrabay-blocking`) makes a two-way rail one track: a vehicle
  reserves the whole run of two-way edges ahead of it for its direction
  before it enters, and waits in front of it while an oncoming vehicle
  holds it (counted as blocked time). Off, nothing changes. On the
  generated large fab (30 days, 60 line vehicles, intrabay rails, 88 of
  106 aisle edges two-way; no bay vehicles 1,277 / 145.9 h), shipped /
  CT h (blocked min a ride):

  | vehicles a bay | free | two lanes | one track | lanes + ports on the line | track + ports on the line |
  | --- | --- | --- | --- | --- | --- |
  | 2 | 1,171 / 167.6 | 1,178 / 167.9 (0.00) | 1,169 / 169.7 (0.01) | 1,160 / 169.6 (0.05) | 1,167 / 169.6 (0.06) |
  | 3 | 1,270 / 148.2 | 1,269 / 148.2 (0.00) | 1,265 / 148.4 (0.01) | 1,267 / 149.4 (0.11) | 1,266 / 149.8 (0.15) |
  | 4 | 1,275 / 146.3 | 1,278 / 146.7 (0.00) | 1,275 / 146.3 (0.01) | 1,271 / 147.7 (0.15) | 1,269 / 148.9 (0.25) |

  A bay aisle is a dead-end spur, so oncoming vehicles meet rarely: one
  track costs at most ~1 h CT, less than loading on the rail. 1 a bay
  jams whatever the rail (436-438 shipped). The viewer draws the bay vehicles along the intrabay rail, teal when loaded
  (scene.json `intrabay_vehicles`: per vehicle `[t0, t1, loaded, [[x,
  y], ...]]` along the rail nodes; times as the simulator's for the rail
  distance, the loaded run ending at `intrabay_arrive` with blocking).
  `amhs.rail_graph(rails, ports)` builds a
  network from drawn rails: points within 5 cm join, a rail ending on another
  splits it, each port gets a spur to the nearest rail; ports cut off from
  the others are reported.
- Rail blocking: with `Scenario.rail_blocking` (CLI `--rail-blocking M`, with
  `--vehicles`) vehicles drive their path edge by edge. An edge of length L
  holds `max(1, floor(L / spacing_m))` vehicles; a vehicle that finds the
  next edge full waits at the end of its own, in arrival order, holding up
  the ones behind it. A vehicle at a port stands off the rail. Each move's
  `move_end.value` is the minutes its vehicle was blocked (fetching and
  carrying the lot), `kpis.json` `transport.mean_blocked_min` their mean.
  Vehicles that wait for each other in a circle stop the run with an error
  (`RuntimeError` in Python). The mini fab hardly blocks (0.0 min a move with
  4 vehicles at 10 m); on a small two-bay loop with one vehicle an edge, 50
  of 1,863 moves wait. With `RailBlocking.ports_on_line` (CLI
  `--ports-on-line`) the ports stand on the main line: a vehicle loading or
  unloading stops on the rail for half the handling minute each, and the
  vehicles behind it wait (a spur port counts as standing at its junction).
  A lone vehicle's times stay the same.
- A step with `sampling_probability` p < 1 runs for that share of lots
  (metrology sampling); the others skip it. Capacity planning and due dates
  use the expected time.
- Lots of a product with a higher `priority` go first: a tool group's
  dispatch rule chooses only among the waiting lots of the highest priority.
  `super_hot` lots go before all others, never wait for a fuller batch, and
  while one is on its way, its next tool group keeps a free tool for it.
  With every priority at 0 (the default) nothing changes.
- A batch tool waits for a full batch for at most `max_batch_wait_min`
  (`batch_policy: "max_wait"`, the default). With `"look_ahead"` (CLI
  `--batch-policy look_ahead`) it starts at once unless waiting for the lots
  due at its group before then takes fewer tool minutes per lot:
  `(wait + process time) / lots` below `process time / lots now`. Due lots
  are those on their way, those in process whose next step is there (at
  the job's end plus the move), and those still to be released there. In
  the mini fab, over 60 days, the WET pairs stop waiting for partners that
  arrive too late, and the 4-lot furnaces still fill:

  | max wait | CT, `max_wait` | CT, `look_ahead` |
  | --- | --- | --- |
  | 60 min | 13.37 h | 12.83 h |
  | 120 min | 13.88 h | 13.06 h |
  | 240 min | 14.82 h | 13.99 h |

  On the large synthetic fab (30 days, spine, 60 vehicles) the gain is
  small: 139.8 -> 139.4 h at 85 % planned utilization, 154.7 -> 154.5 h at
  95 %. Its batches fill quickly anyway. `Scenario.look_ahead_steps` N
  (CLI `--look-ahead-steps N`, with the look-ahead; default 1) also counts
  lots up to N steps back on their route: due at their arrival at the step
  they head for plus, for each step before the batching one, its queue
  (lots queued x minutes a lot / tools), its process time and the move on;
  a forecast already past is dropped (the lot is held up), and releases
  count where their first batching step within N lies. It pays where a
  batch step follows short single-lot steps (test: X 30 min, A 5 min, B
  batches of 2 for 120 min: 1.33 -> 2 lots a job). On the fabs here it
  changes nothing measurable: mini fab 60 days 12.83 h at 1, 2 and 3
  steps; large fab 30 days 138.2 / 138.1 / 138.1 h (max wait 138.0);
  HVLM 90 days, seeds 0-2, 2,669 / 787.7 h at 1 step, 2,668 / 786.3 at 2,
  2,671 / 785.5 at 3 (seed spread +/- 25 lots, 4 h); 5 steps 2,675 / 789.9
  (seed 0). Their batch steps are fed by queues whose waits the forecast
  guesses, so the lots it adds are rarely in time.
  `Scenario.batch_wait_weight` W (CLI `--batch-wait-weight W`, with the
  look-ahead; default 0) weighs the lots' waiting as well: waiting for the
  k-th due lot pays when `(wait + process time + W x lot-minutes waited) /
  lots` is below `process time / lots now`, where the waiting lots and the
  k - 1 earlier arrivals wait until it comes. A rule weighing only the wait
  (start whenever another tool is free) was tried first and dropped: two
  furnaces at 75 % ran half-empty batches and queued 85 min against 66
  with `max_wait`. With the weight a batch starts sooner when the wait is
  long against the gain (test: B pairs at W 0 and 1, runs single lots at
  2). On the fabs here: mini fab 12.83 h at W 0 to 3; large fab 138.2 /
  138.0 / 137.8 / 137.6 / 137.5 h at W 0 / 0.1 / 0.3 / 1 / 3; HVLM seeds
  0-2 2,669 / 787.7 h at 0, 2,675 / 782.3 at 0.1 (seeds 1 and 2 unchanged,
  seed 0 diverges: 775.4), 2,653 / 787.5 at 3. No robust gain: where the
  batch tools are the bottleneck, starting sooner costs the capacity it
  would save in waiting. A capacity-aware rule was tried and not kept:
  look-ahead where a group's planned load (lots a minute x minutes a lot
  at full batches / tools) with this step's batches at the lots waiting
  reaches 90 %, else at once unless waiting costs the lots less waiting
  than the due lots would meet for the next free tool. It kept a 75 %
  group's decisions and ran single lots at 40 % in tests, but changed
  nothing on the mini fab (12.83 h), cost the large fab 1 h (139.2 vs
  138.2 h; at a 70 % threshold no group qualifies and it equals the
  look-ahead) and stayed within the seed spread on HVLM (seeds 0-2
  2,650 / 784.3 h vs 2,669 / 787.7). Planned load leaves out downtime
  and setups; dividing it by the share of tool time not lost (down, PM,
  setup, blocked; measured in the run, moving average over 24 h) cut the
  large fab's loss to 0.8 h (139.0 h) but did not remove it, mini fab
  unchanged. Groups at 70 to 90 % load lose more by early partial batches
  than their lots save in waiting, and below that none batch partly here.
- The `winq` dispatcher (work in next queue) picks the lot whose next
  step's tool group has the least work waiting per tool: what its running
  jobs have left, plus the lots queued there or on their way. It keeps tools
  downstream from starving where routes split. In a job shop where one tool
  feeds two others, it cuts the mean cycle time by ~9 % (80 -> 72 min,
  test `crates/wafertwin-sim/tests/winq.rs`). CLI `--dispatch RULE` sets
  one rule for every group. On the large synthetic fab (re-entrant, 147
  steps, 95 % planned, 30 days) no rule beats FIFO:

  | rule | lots shipped | mean CT (h) |
  | --- | --- | --- |
  | `fifo` | 1,243 | 154.7 |
  | `winq` | 1,201 | 164.1 |
  | `edd` | 1,180 | 166.3 |
  | `lifo` | 991 | 161.7 |
  | `spt` | 833 | 242.1 |
  | `cr` | 846 | 344.6 |

  Rules that favour short steps or urgent lots starve the long ones, and
  WIP piles up in front of them. In a re-entrant line FIFO keeps the flow
  even. Variants tried and dropped: process time + WINQ (936 lots, 216.8 h),
  and FIFO with lots for a nearly idle next group first (154.6 h, no gain).
  In such lines the cycle time is set more by how lots are released than by
  how they are dispatched.
- Release control (`Scenario.release_control`) holds planned releases back
  as orders while the line is full. When it has room again, the oldest
  order goes in. "Full" is one of two limits, or both:
  - `wip_lots` (CLI `--conwip N`, CONWIP): N lots between release and ship.
  - `bottleneck_h` (CLI `--bottleneck-h H`, workload regulation): H hours of
    work per bottleneck tool that the lots in the line still bring to the
    bottleneck and it has not started. `bottleneck` (`--bottleneck GROUP`)
    names the group; the default is the one of the highest planned
    utilization. A lot counts the expected minutes of all its bottleneck
    steps still ahead, every re-entrant visit, so H must cover several
    visits per lot.

  The `lot_release` event carries the wait in minutes. `kpis.json` gives
  `release_hold`: released, held, mean and max hold, and the mean lead time
  from planned release to ship. The cycle time counts from the actual
  release, so it leaves out the wait before release; the lead time does
  not. A limit above the line's natural load never binds and changes
  nothing.

  | case | limit | shipped | CT (h) | hold (min) | lead time (h) |
  | --- | --- | --- | --- | --- | --- |
  | mini fab, 60 days | none | 1,587 | 13.37 | - | 13.37 |
  | | CONWIP 18 | 1,587 | 13.00 | 42 | 13.70 |
  | | FURNACE 7 h | 1,587 | 12.95 | 43 | 13.68 |
  | mini fab, exponential releases | none | 1,583 | 15.00 | - | 15.00 |
  | | CONWIP 20 | 1,583 | 13.81 | 85 | 15.25 |
  | | FURNACE 8 h | 1,583 | 13.68 | 89 | 15.17 |
  | | CONWIP 15 | 1,582 | 13.27 | 856 | 27.67 |
  | large fab, 95 % plan, 90 days | none | 4,440 | 163.2 | - | 163.2 |
  | | CONWIP 350 | 4,399 | 158.8 | 721 | 169.5 |
  | | bottleneck 104 h | 4,406 | 157.9 | 598 | 167.0 |
  | | CONWIP 300 | 4,141 | 146.0 | 4,538 | - |

  Both limits move waiting from inside the fab to before its door. The
  cycle time drops by a few per cent at the same output, but in these
  synthetic fabs the lead time does not: no limit beat the uncontrolled
  line. The gain is less WIP on the floor (fewer lots exposed to queue-time
  limits, smaller stockers) for a slightly longer quoted time. At the same
  output the workload limit is a little better than CONWIP. Too tight a
  limit starves the bottleneck's batches and the output drops (mini fab
  FURNACE 4 h: 1,287 lots).

  On an overloaded line, a limit pays. All four SMT2020 models (FIFO, no
  AMHS) release more than they ship (see above). Over 360 days, each cell
  gives lots shipped / mean cycle time in hours / WIP at the end / on-time
  share; "bottleneck" is the workload limit on the default group:

  | model | none | bottleneck limit | CONWIP |
  | --- | --- | --- | --- |
  | HVLM | 15,197 / 1,604 / 5,398 / 13 % | 200 h: 15,340 / 1,016 / 1,916 / 40 % | 2,000: 15,043 / 1,011 / 2,000 / 45 % |
  | LVHM | 15,782 / 1,391 / 4,817 / 19 % | 200 h: 15,680 / 844 / 1,716 / 82 % | 2,000: 15,838 / 947 / 2,000 / 44 % |
  | HVLM_E | 19,600 / 1,049 / 3,057 / 28 % | 700 h: 19,301 / 901 / 2,329 / 77 % | 2,500: 19,441 / 941 / 2,500 / 53 % |
  | LVHM_E | 21,274 / 993 / 3,447 / 48 % | 500 h: 21,297 / 871 / 2,476 / 90 % | 2,500: 21,303 / 872 / 2,500 / 89 % |

  Without a limit the queues grow without end, and so does the cycle time.
  A limit that keeps the output within 1-2 % cuts the cycle time by 10-40 %
  and lifts the on-time share; the excess waits as orders before the door
  instead of as lots in the fab. On the `_E` models even the lead time
  (planned release to ship) does not get longer: LVHM_E 991 h at the 500 h
  limit against 993 h without, HVLM_E 1,043 h at CONWIP 2,500 against
  1,049 h. Too tight a limit costs output (HVLM_E at 200 h: 8,890 lots).
  The right limit differs by model (bottleneck 200 h for HVLM and LVHM,
  500-700 h for the `_E` models). Limiting on HVLM's busiest group
  (`--bottleneck Planar_FE_79`) is no better than the default over 180
  days. The on-time share counts due dates from the actual release, so it
  flatters the limits; the order's wait before release is in
  `release_hold`.

  `wafertwin tune` finds such a limit by simulation: it runs the line
  without control, then searches the tightest limit that still ships at
  least 99 % (`--max-loss 0.01`) as many lots, bracketing and bisecting
  to 5 % (`--tolerance`; CONWIP: one lot). It writes no outputs and takes
  the run options (`--bottleneck`, `--smat`, ...). It prints every run,
  the tightest limit, and the limit with the shortest lead time among
  those that ship enough:

  ```bash
  wafertwin tune SMT_2020_Model_Data_-_HVLM.xlsx --horizon-h 8640            # workload
  wafertwin tune SMT_2020_Model_Data_-_HVLM.xlsx --horizon-h 8640 --control conwip
  ```

  | model (360 days) | tightest workload limit | shipped | CT h | lead time h |
  | --- | --- | --- | --- | --- |
  | HVLM | 184 h | 15,067 (none 15,197) | 963 (1,604) | 1,580 (1,604) |
  | LVHM | 200 h | 15,673 (15,782) | 871 (1,391) | 1,416 (1,391) |
  | HVLM_E | 735 h | 19,442 (19,600) | 929 (1,049) | 1,036 (1,049) |
  | LVHM_E | 437 h | 21,083 (21,274) | 808 (993) | 1,000 (993) |

  `--seeds N` runs every limit on N seeds in parallel, compares the mean
  output and prints means +/- 95 % intervals. With 5 seeds the limits hold
  except LVHM's (200 h ships too few on average; 209 h):

  | model (360 days, 5 seeds) | limit | shipped (none) | CT h (none) | lead time h (none) |
  | --- | --- | --- | --- | --- |
  | HVLM | 184 h | 15,197 ±113 (15,244 ±79) | 985 ±17 (1,622 ±21) | 1,589 ±9 (1,622 ±21) |
  | LVHM | 209 h | 15,766 ±59 (15,820 ±63) | 886 ±12 (1,376 ±12) | 1,392 ±17 (1,376 ±12) |
  | HVLM_E | 735 h | 19,369 ±63 (19,526 ±86) | 935 ±4 (1,063 ±14) | 1,058 ±17 (1,063 ±14) |
  | LVHM_E | 437 h | 21,085 ±16 (21,242 ±72) | 807 ±1 (997 ±8) | 998 ±3 (997 ±8) |

  With the PM phases staggered (`--pm-stagger`), HVLM ships more and
  queues less, so the limits move (5 seeds, workload, 1 % loss):

  | HVLM | PMs | none: shipped / CT h / WIP end | tightest limit: shipped / CT h / lead h | 192 h: shipped / CT h / lead h |
  | --- | --- | --- | --- | --- |
  | 90 days | together | 2,669 / 786.7 / 2,482 | 124.5 h: 2,661 / 707.4 / 799.2 | 2,674 / 769.0 / 782.7 |
  | 90 days | staggered | 3,035 / 717.3 / 2,116 | 135.8 h: 3,009 / 673.2 / 721.6 | 3,033 / 711.0 / 717.1 |
  | 360 days | together | 15,244 / 1,622 / 5,351 | 183.9 h: 15,197 / 985 / 1,589 | 15,273 / 1,013 / 1,586 |
  | 360 days | staggered | 16,604 / 1,187 / 3,991 | 154.6 h: 16,579 / 800 / 1,197 | 16,948 / 880 / 1,152 |

  Staggered, the line still releases more than it ships (WIP 3,991 after
  360 days), but 9 % more lots get out and the cycle time without a
  limit is 27 % shorter. A limit now pays on all counts over a year: at
  192 h the line ships 2 % more than without one (16,948 +/- 80 vs
  16,604 +/- 65) with a shorter lead time (1,152 vs 1,187 h).

  `--max-seeds K` (above N) decides a limit seed by seed: the paired
  difference of lots shipped from the run without control on the same
  seeds against `-max_loss` of its mean, adding N seeds to both while the
  95 % interval holds the threshold, up to K (then the mean decides).

  The cycle time falls by 12-39 % at the same lead time (shorter on HVLM):
  the wait moves from the fab to the order book.

  Each search takes 11-13 runs (HVLM: a few minutes). On LVHM the
  shortest lead time came at 228 h (15,908 shipped, more than without a
  limit; 1,362 h). Throughput is taken as rising with the limit, which a
  single seed only roughly obeys. On the mini fab the search finds a
  limit that cuts the cycle time, but none beats running without control
  on lead time.

  From Python the engine runs the same search and returns JSON (trials
  with their runs and 95 % half-widths, `tightest`, `best`); the other
  keywords are those of `run`:

  ```python
  import json
  from wafertwin import _engine

  tuned = json.loads(_engine.tune("fab.xlsx", control="workload", seeds=5, progress=print, horizon_h=8640))
  print(tuned["tightest"]["limit"], tuned["best"]["lead_time_h"])
  ```
- A step may need a `setup` state (a reticle, an implant species). A tool in
  another state is set up first: state `SETUP` for `setup_min`, or for the
  time the equipment type's `setup_changes` give for that change
  (sequence-dependent). `setup_always` sets up before every job. Free tools
  already in the right state are used first, and the `ls` dispatcher (least
  setup) runs the lots of the tool's current state first; `lsm` does the
  same and, when every lot needs a setup, changes to the state most lots
  wait for. `kpis.json` gives each group with setups its `setup_share` of
  tool time.

  ```json
  "steps": [{"id": "S7", "name": "litho M1", "tool_group": "LITHO", "process_time_min": 40,
             "setup": "M1", "setup_min": 25}],
  "setup_changes": [{"from": "M1", "to": "V1", "setup_min": 10}]
  ```
- `wafertwin.sensors` turns the event stream into `sensors.csv`
  (`t, tool_id, sensor_id, value, state, minutes_to_failure`): value by tool
  state, a drift ramp in the window before each failure, Gaussian noise.
  Leaving a limit raises an `alarm` event.
- Not every alarm is a precursor. `aging_per_day` lets a sensor creep since
  the tool's last PM or repair (a drift unrelated to failures), and `fault`
  gives the sensor faults of its own: `stuck` (holds its last reading),
  `offset` (reads `offset` away), `noise` (a burst with `noise_std` more
  noise, drawn apart so the readings outside it stay the same) or `dropout`
  (no readings, so no limit checks) for `duration_h`, `per_week` on average
  per tool. Readings during a fault carry `sensor_fault` (`stuck`,
  `offset`, `noise`), a label for sensor fault detection; the CSV gets that
  column only when some sensor has a fault model. Faults that name the same
  `common` cause (a shared module, cable or power supply; same `per_week`
  and `duration_h`) come at the same times on all those sensors of a tool,
  each in its own kind: a common-cause fault to tell apart from a tool
  problem.
- Run-to-run control: a sensor's `apc` (`weight`, optional
  `max_correction`) is an EWMA controller of the process it measures.
  After each job the tool's correction moves by `weight` x the job's mean
  deviation from the targets; readings in the drift states show the
  corrected process, and a PM or repair resets it. It cancels slow
  deviations (ageing, tool offsets, setting errors) and so false alarms,
  but it also chases the precursor ramp before a failure. Mini fab, 60
  days, APC on every sensor: false alarms 49 -> 7 / 4 / 3 at weight 0.05 /
  0.1 / 0.3, failures detected 67 -> 68 / 67 / 10 of 68, median lead per
  type 3.5-8.9 h -> 2.1-6.1 / 1.5-5.1 / 0.2-3.7 h.
  Monitoring re-set from those alarms (seeds 0-2, `predictive`, no PM):
  maintenances of false alarms 52 / 33 / 56 -> 7 / 6 / 10 at weight 0.05,
  cycle time 12.57 / 12.47 / 12.52 h -> 12.39 / 12.38 / 12.40 h,
  availability +0.2-0.3 points; the shorter leads (1.5 h and up) still
  leave time for a 1.5 h maintenance. Weight 0.1 gains nothing more (one
  seed lets 4 failures through). With a 1 h PM every 12 h, `predictive-pm`
  beats `predictive` by 0.04-0.24 h without APC but not with it (13.44-13.49
  h either way): its gain was folding false-alarm maintenances into PMs.
  `alarm_correction` watches the controller's effort instead of the
  corrected readings: an alarm `{sensor}:apc` (value = the correction)
  when the correction reaches it, once until the next PM or repair. Set it
  above the correction a tool needs as a matter of course (its offset and
  gain), or every cycle ends in a false alarm. Mini fab, weight 0.1,
  threshold 20 % of each sensor's `drift_to_failure`, monitoring re-set
  from the alarms, `predictive`, seeds 0-2: failures detected 67 / 76 / 79
  -> 68 / 79 / 81, the shortest median lead 1.5-1.8 -> 1.8-2.3 h, failures
  left 0 / 4 / 2 -> 0 / 1 / 0, but false-alarm maintenances 4 / 6 / 10 ->
  21 / 22 / 19 and availability -0.1-0.2 points; cycle time unchanged
  (12.37-12.44 h). At 40 % it changes little. On this fab, where the
  readings already foretell nearly every failure, the correction adds a
  few catches at the price of false maintenances. Most of those come from
  tools whose own offset or gain the controller cancels all the time:
  `baseline_jobs` N takes the correction after N jobs from the start or a
  PM or repair as the tool's baseline and alarms on the change from it.
  Same study, baseline 10 jobs: false-alarm maintenances 21 / 22 / 19 ->
  7 / 8 / 11 (4 / 6 / 10 without correction alarms), failures detected
  still 68 / 79 / 81, failures left 0 / 2 / 0 (0 / 4 / 2 without),
  availability as without; cycle time unchanged. A threshold of 10 % with
  a 5-job baseline lengthens the median lead to 4.2-7.6 h but raises 24-32
  false alarms.
- Process drift and APC in the simulator (ADR 0009): an equipment type's
  `drift` (`rework_per_day`, `max_rework` default 0.5, `apc` 0..1) adds
  `rework_per_day` x days since the tool's last renewal (end of a repair,
  PM or predictive maintenance) x (1 - `apc`) to the rework probability of
  every rework loop it runs in (a step with `rework_to`; the largest drift
  among the loop's tools counts, capped at `max_rework`). A loop with
  `rework_to` but no `rework_probability` reworks through drift alone; the
  `rework` event's value is the probability drawn with. The simulator
  still knows no sensors: `apc` is the share of the drift the run-to-run
  controller cancels, not a sensor's `apc`. Mini fab, 60 days, seeds 0-2,
  METRO reworking 2 % back to the second LITHO step, drift 1 % a day on
  LITHO, ETCH, CVD and CMP:

  | case | reworks | CT h |
  | --- | --- | --- |
  | no drift | 35 | 13.58 |
  | drift, no APC | 281 | 14.46 |
  | APC 0.5 | 147 | 13.95 |
  | APC 0.9 | 58 | 13.65 |
  | PM 2 h every 168 h | 92 | 13.91 (no drift 13.70) |
  | PM every 72 h | 58 | 13.96 (13.90) |
  | PM every 24 h | 42 | 14.52 (14.49) |

  Output is the same in all (1,586 lots; the line has room for the extra
  passes). Without APC a weekly PM is the best of these intervals: a
  daily one renews the process but costs more tool time than the reworks
  it saves. APC 0.9 leaves 0.07 h of the drift's 0.88 h.

  ```json
  {"id": "ETCH", "drift": {"rework_per_day": 0.01, "apc": 0.5}}
  ```

  A PM plan can fall due on drift: `{"name": "clean", "at_drift": 0.05,
  "duration_h": 2}` starts a PM when the tool's drift adds 5 % (with APC,
  later), counted from its last repair, PM or predictive maintenance, so
  a repair postpones it. Same study, 5 seeds, 2 h PMs:

  | case | reworks | PMs | CT h |
  | --- | --- | --- | --- |
  | no PM | 298 | 0 | 14.78 |
  | every 120 / 168 / 240 h | 75 / 95 / 121 | 103 / 72 / 49 | 14.13 / 14.15 / 14.17 |
  | at drift 0.03 / 0.05 / 0.07 / 0.10 | 74 / 104 / 127 / 156 | 136 / 71 / 41 / 19 | 14.13 / 14.11 / 14.17 / 14.25 |
  | APC 0.5, no PM | 151 | 0 | 14.20 |
  | APC 0.5, every 168 h | 61 | 72 | 14.02 |
  | APC 0.5, at drift 0.03 / 0.05 | 71 / 93 | 51 / 19 | 13.98 / 14.04 |

  Without APC the drift trigger is as good as the best interval, no
  better: the cycle time is flat between 3 and 7 % of drift (or 5 and 10
  days). With APC 0.5, at 0.03 beats the weekly PM on every seed (by
  0.01-0.06 h) with 51 PMs instead of 72, because it follows the slower
  drift and skips PMs a repair made needless.

  On SMT2020 HVLM (90 days, seeds 0-2) the 14 rework loops are all
  lithography (exposure, metrology, registration; 0.5-1.8 % each, back two
  steps). Drift of 1 % a day on the exposure tools (`Litho_FE_*`,
  `Litho_BE_*`, which already fail about weekly and have a weekly 6.65 h
  PM):

  | case | reworks | litho PMs | shipped | CT h |
  | --- | --- | --- | --- | --- |
  | no drift | 207 | 1,451 | 2,658 | 786.7 |
  | drift | 667 | 1,452 | 2,671 | 784.6 |
  | APC 0.5 / 0.9 | 446 / 258 | 1,452 | 2,664 / 2,663 | 788.1 / 786.9 |
  | + 1 h calibration at drift 0.01 / 0.02 | 313 / 393 | 7,536 / 4,118 | 2,690 / 2,679 | 789.5 / 785.0 |
  | weekly PM at drift 0.05 / 0.07 instead | 640 / 785 | 1,235 / 833 | 2,682 / 2,710 | 783.3 / 778.9 |
  | APC 0.5, weekly PM at drift 0.035 | 497 | 832 | 2,683 | 780.1 |

  Tripling the reworks moves neither output nor cycle time beyond the seed
  spread (+/- 4 h): a rework repeats two cheap steps, and HVLM's cycle
  time is made in its saturated planar groups. What does show is the PM
  trigger: the weekly PM on drift at 0.07 (7 days after the last renewal)
  runs 833 instead of 1,451 PMs, because the weekly failures renew the
  tools too, and gives +52 lots and -7.8 h on every seed. That gain is
  the PM time saved; it holds only if the weekly PM serves the drift
  alone (by default PMs do not change the failure times).

- A PM plan with `"as_good_as_new": true` renews the tool's failure age
  too: the failure due is cancelled and a new time to failure is drawn at
  the PM's end. Only wear-out failures (Weibull, shape above 1) become
  rarer for it; exponential ones have no age. Mini fab, 60 days, 5 seeds,
  a 1 h PM on its Weibull types (FURNACE shape 2, ETCH 1.8, CMP 2.5):

  | PM every | none | 168 h | 96 h | 72 h | 48 h | 24 h | 12 h |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | failures | 45.4 | 29.4 | 17.6 | 13.0 | 10.4 | 6.0 | 2.4 |
  | CT h | 13.69 | 13.64 | 13.65 | 13.63 | 13.74 | 13.82 | 14.21 |

  (without renewal the failures stay at 45.4 and every PM only costs:
  13.73 / 13.87 / 14.06 h at 168 / 48 / 24 h). The classic age-replacement
  trade-off; the optimum, near 72 h, gains little on this fab with room to
  spare. On HVLM with the litho exposure tools' failures made Weibull
  (shape 2, same MTBF) and drift 1 % a day, seeds 0-2:

  | case | litho failures | litho PMs | shipped | CT h |
  | --- | --- | --- | --- | --- |
  | weekly PM, not renewing | 1,132 | 1,453 | 2,666 | 787.1 |
  | weekly PM, renewing | 639 | 1,453 | 2,676 | 783.6 |
  | PM at drift 0.07, renewing | 755 | 862 | 2,685 | 777.3 |
  | PM at drift 0.05, renewing | 584 | 1,362 | 2,708 | 777.4 |

  The drift trigger keeps its lead when PMs also prevent failures: at 0.05
  it has fewer PMs and fewer failures than the weekly plan (a failure
  renews the tool and postpones the next PM), and both drift cases beat
  it on every seed.
- Real PMs restore part of a tool's condition: `"restoration": r` takes
  that share off the tool's virtual age (Kijima type I; 1 = as good as
  new), and the next failure is drawn from the failure distribution given
  the age left. Mini fab as above, failures / CT h:

  | restoration \ PM every | 168 h | 96 h | 72 h | 48 h | 24 h |
  | --- | --- | --- | --- | --- | --- |
  | 0.25 | 42.6 / 13.79 | 38.0 / 13.80 | 38.2 / 13.75 | 32.4 / 13.79 | 24.2 / 13.91 |
  | 0.5 | 39.8 / 13.74 | 33.4 / 13.71 | 28.4 / 13.72 | 20.2 / 13.80 | 13.4 / 13.85 |
  | 0.75 | 35.2 / 13.69 | 25.0 / 13.67 | 19.4 / 13.63 | 14.2 / 13.75 | 9.2 / 13.83 |
  | 1 | 29.6 / 13.64 | 17.4 / 13.65 | 13.0 / 13.63 | 10.6 / 13.74 | 6.0 / 13.82 |

  Without PMs: 45.4 / 13.69. A PM that restores half the age or less
  still prevents failures but never pays for its own downtime here; from
  0.75 on, the 72 h optimum appears. On HVLM (as above, restoration 0.5)
  the drift trigger keeps its lead: weekly 786.4 h (891 failures, 1,452
  PMs), at drift 0.07 781.1 h (981, 790), at 0.05 778.2 h (881, 1,249),
  both better than weekly on every seed. (Before the two fixes below this
  read 782.0 / 778.8 / 780.3 h, mixed per seed: back-to-back PMs, three
  plans on each litho tool, renewed the tool fully.)
- The drift can drive a sensor: `drift.sensor` names one of the type's
  sensors (its own or its template's) and `drift.sensor_change` the
  sensor's change per unit of rework probability, so the sensor ages
  `rework_per_day` x `sensor_change` a day from the same renewals (in place
  of its own `aging_per_day`, which must stay 0). When that sensor has
  `apc`, `sensors.drift_apc_shares(events, tools)` (Rust
  `wafertwin_sensors::drift_apc_shares`) gives the `drift.apc` that matches
  it: the EWMA run on the sensor's ageing alone, job by job (a job's mean
  ageing less the correction, the correction moved by `weight` x that,
  reset at renewals, no update after a job a failure cut short), and
  share = 1 - corrected / uncorrected ageing over processing time. On
  hand-made jobs it matches the corrected readings within 0.01.

  ```python
  first = sensors.sensors_for(eq)[0]
  eq = eq.model_copy(
      update={
          "drift": ProcessDrift(rework_per_day=0.01, sensor=first.id, sensor_change=1.0),
          "sensors": [first.model_copy(update={"apc": Apc(weight=0.1)})],
      }
  )
  equipment = {**fab.equipment, eq.id: eq}
  events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, equipment)
  shares = sensors.drift_apc_shares(events, sensors.tool_equipment(line, groups, equipment))
  ```

  The share depends on the jobs (more, shorter jobs: higher), so run once
  with `apc` 0 and again with the shares; a second round moves them by
  0.03 at most. Mini fab, 60 days, seeds 0-2, the drift study above (1 %
  a day on LITHO, ETCH, CVD, CMP, each linked to its first sensor):

  | APC weight | apc LITHO / ETCH / CVD / CMP | reworks | CT h |
  | --- | --- | --- | --- |
  | none | 0 | 281 | 14.46 |
  | 0.05 | 0.91 / 0.77 / 0.84 / 0.74 | 69 | 13.70 |
  | 0.1 | 0.95 / 0.87 / 0.91 / 0.85 | 53 | 13.64 |
  | 0.3 | 0.98 / 0.96 / 0.97 / 0.95 | 39 | 13.60 |

  (No drift: 35 reworks, 13.58 h.) An EWMA controller follows a linear
  drift with a constant lag (weight 0.05: 20 jobs' worth), so even a
  light controller removes most of a slow drift; the earlier guesses of
  0.5 and 0.9 were pessimistic for this fab. A share scales the drift
  linearly by (1 - `apc`): the mean added rework matches, its growth after
  a renewal does not, because the corrected process levels off.
  `drift.apc_lag_days` (L, not with `apc`) models that: the drift adds
  `rework_per_day` x L x (1 - exp(-days / L)), levelling off at
  `rework_per_day` x L, and an `at_drift` PM above that level never falls
  due. `drift_apc_shares` also returns `lag_days`, the L with the same mean
  corrected ageing over the same jobs; it comes out near the job gap /
  weight (test: 2 h jobs, within 20 %). Same study, the shares and lags
  from one recalibrated run per seed:

  | APC weight | lag days LITHO / ETCH / CVD / CMP | reworks share / lag | CT h share / lag |
  | --- | --- | --- | --- |
  | 0.05 | 0.72 / 1.08 / 1.42 / 1.44 | 69 / 59 | 13.70 / 13.66 |
  | 0.1 | 0.36 / 0.54 / 0.72 / 0.73 | 53 / 46 | 13.64 / 13.61 |
  | 0.3 | 0.12 / 0.18 / 0.24 / 0.24 | 39 / 37 | 13.60 / 13.59 |

  The lag gives fewer reworks at the same mean: a loop reworks with the
  largest drift among its tools, and the share lets a tool long without a
  renewal (no PM here) keep growing. With weight 0.05 a PM at drift 0.01
  runs 66 times with the share and 164 with the lag (CT 13.67 vs 13.75 h:
  the levels of ETCH, CVD and CMP sit just above 0.01, so the PM falls due
  late in every renewal); at 0.02 the share still runs 19, the lag none,
  as no level reaches it. With APC, set `at_drift` from the lag's level,
  not from the uncontrolled rate.

  HVLM again (90 days, seeds 0-2; litho exposure Weibull 2, PMs restoring
  0.5, drift 1 % a day linked to a sensor `overlay` with APC, calibrated
  per seed from a run without `apc`): weight 0.1 gives a share of 0.73-0.80
  and a lag of 0.56-0.78 days (level 0.006-0.008), weight 0.02 a share of
  0.33-0.42 and a lag of 2.8-3.8 days (level 0.03-0.04).

  | case (weekly PM on the exposure tools, or `at_drift` instead) | weight 0.1: reworks / PMs / CT h | weight 0.02 |
  | --- | --- | --- |
  | no APC, weekly | 676 / 1,452 / 786.4 | same |
  | share, weekly | 312 / 1,453 / 784.9 | 498 / 1,452 / 784.9 |
  | share, at 0.05 | 408 / 302 / 777.9 | 610 / 654 / 777.5 |
  | lag, weekly | 313 / 1,453 / 782.1 | 498 / 1,453 / 788.8 |
  | lag, at 0.05 (above the level: never due) | 325 / 302 / 780.8 | 586 / 302 / 781.7 |
  | lag, at 0.95 x level | 291 / 3,412 / 784.2 | 576 / 481 / 783.1 |
  | lag, at 0.99 x level | 308 / 2,176 / 780.6 | 582 / 319 / 781.4 |

  (PMs: all PMs of the exposure tools, 302 = the other plans alone.) With
  a calibrated lag the drift trigger is no lever: under APC the drift
  levels off within days, so a trigger below the level runs more PMs than
  the weekly plan and one above it never runs. What the earlier drift-PM
  result gained was the weekly PM's tool time: dropping it costs ~190 more
  failures and gains 2-7 h of cycle time (by the lag model, every seed at
  weight 0.02, two of three at 0.1). The share model credits the drift
  trigger with ~3 h more than the lag model, inside the seed spread
  (+/- 5 h).

  Drift-aware tool choice, tried 2026-12-18 and not kept: of several free
  tools of a drifting group, start the job on the one renewed last. Mini
  fab (5 seeds, drift study above): reworks 298 -> 283 and CT 14.78 ->
  14.71 h without APC or PM, nothing with a weekly PM (95 / 94, 14.15 /
  14.14 h) or an APC lag of 1 day (51 / 52, 13.87 / 13.85 h). HVLM
  (seeds 0-2, drift 1 % a day on the exposure tools, SMT2020's PMs):
  reworks 667 -> 676, CT 784.6 -> 789.8 h, worse on every seed. A busy
  group seldom has two tools free, and PMs and repairs keep its tools'
  drift alike; the choice only moves work between tools.
- `wafertwin tune-pm SPEC` (Rust `wafertwin_cli::tune_pm`, Python
  `_engine.tune_pm`) searches PM intervals by simulation: type by type
  (most PM hours in the line first; `--types` limits them) it multiplies
  the intervals of the plans by time or wafers by each factor (default 0,
  0.5, 0.75, 1.5, 2, 3; 0 drops them; plans due on drift stay), with the
  other types at their best so far, and keeps the factor of the shortest
  mean cycle time that ships at least 1 - `--max-loss` (0.01) of the lots,
  if it cuts the best by more than `--min-gain`. `--out` writes the tuned
  types. A PM only pays where it renews something: without `restoration`,
  `as_good_as_new` or drift a PM is downtime alone, and the search drops it.

  ```bash
  wafertwin tune-pm hvlm.json --horizon-h 2160 --types Litho_FE_92,Litho_BE_93 \
      --seeds 3 --confirm-seeds 5 --out tuned.json
  ```

  The search keeps the least of many noisy means, so its own figures
  flatter the best; `--confirm-seeds M` runs the PMs as given and the best
  again on M later seeds. HVLM, 90 days, the seven exposure types as in
  the drift study (Weibull 2, PMs restoring 0.5, drift 1 % a day, no
  APC), 42 trials:

  | search | its best | confirmed on 5 other seeds (as given / best) |
  | --- | --- | --- |
  | 3 seeds, min gain 0 | 5 types changed (two PMs dropped, three stretched 1.5-3x): 786.4 -> 772.4 h | 784.8 +/- 6.7 / 777.0 +/- 9.6 h |
  | 5 seeds, min gain 0.5 % | `Litho_BE_93` x 3: 785.3 -> 781.2 h | 784.5 +/- 6.8 / 784.3 +/- 7.1 h |

  About half of the first search's gain was selection; what holds is the
  few hours from fewer exposure PMs seen before. With 95 % intervals of
  +/- 7-10 h on 3-5 seeds, gains below that need more seeds per trial.

  `--max-seeds K` (above `--seeds N`) makes the search sequential and
  paired: a change is kept only when the 95 % interval of its cycle time
  minus the best so far's, seed by seed on the same seeds, lies below
  `-min_gain` of the best's, with the output within the loss on the same
  footing against the PMs as given; while either is unclear, the trials
  get N seeds more, up to K, and a change still unclear then is dropped.
  The confirmation prints the paired difference too. Same HVLM case,
  `--seeds 3 --max-seeds 15 --confirm-seeds 5`:

  | search | runs | kept | confirmed on 5 other seeds |
  | --- | --- | --- | --- |
  | min gain 0 | 492 (fixed 3 seeds: 129) | `Litho_FE_92` x 1.5, `Litho_BE_110` x 0, `Litho_FE_111` x 0: 786.4 -> 775.9 h (15 seeds) | 782.2 +/- 8.1 -> 776.1 +/- 10.7 h, -6.1 +/- 5.1 h seed by seed |
  | min gain 0.5 % | 483 | nothing | - |

  Seeds go where the differences are small, which on HVLM is almost
  everywhere: of 42 trials, 25 (21) ran all 15 seeds, clearly worse or
  short-shipping ones stopped at 3-12. It costs about four times the fixed
  3-seed search and keeps only changes it can tell apart; an indifference
  zone (`--min-gain`) did not stop trials early here, because a paired
  interval of +/- 3 h around a 1-2 h cut lies neither below nor above
  -3.9 h.

  `--objective shipped` (Rust `PmTuning.objective`, py
  `objective="shipped"`; `tune-joint` too) keeps a change for the lots it
  ships more instead of the hours it cuts; `--min-gain` is then a share of
  the lots. Where failures scrap lots (`scrap_on_failure`) the two can
  disagree: on the mini fab, 30 days, ETCH wearing out (Weibull 4, 40 h),
  each failure scrapping its lots and a 3 h PM renewing the tool, 3 seeds,
  `--max-loss 0.05`:

  | ETCH's PM | shipped | cycle time h | kept by |
  | --- | --- | --- | --- |
  | every 48 h, as given | 768 | 13.85 | |
  | none | 755 | 13.36 | cycle time |
  | every 24 h | 785 | 14.40 | lots shipped |

  In `tune-joint` the limit search would spend the lots gained on a tighter
  limit, so there the target rises to 1 - `--max-loss` of what the PMs
  found ship without control, when that is more than the baseline's.

  On HVLM the choice matters less and lots are not always the better guide
  even for lots. 360 days at 95 % of the plan, `--pm-stagger`, every type
  Weibull 3 with PMs as good as new (`restoration` 1) and scrap p; eight
  types' PMs, `--seeds 3 --max-seeds 12`, confirmed on the same 20 later
  seeds, against the PMs as given:

  | p | objective | changes | runs | lots shipped | cycle time h |
  | --- | --- | --- | --- | --- | --- |
  | 0.03 | cycle time | 7 (5 PMs dropped, 2 stretched) | 450 | +329 +/- 36 | -96.4 +/- 6.5 |
  | 0.03 | shipped | 2 (planar FE_77, FE_79 x 3) | 513 | +261 +/- 42 | -58.3 +/- 7.3 |
  | 0.03 | shipped first | 7 (4 dropped, 3 stretched) | 504 | +333 +/- 36 | -92.3 +/- 6.0 |
  | 0.1 | cycle time | 6 (5 dropped, 1 stretched) | 435 | +49 +/- 28 | -49.9 +/- 2.7 |
  | 0.1 | shipped | 2 (Planar_FE_77 dropped, Planar_BE_75 x 0.5) | 489 | +80 +/- 27 | -19.5 +/- 1.9 |
  | 0.1 | shipped first | 6 (3 dropped, 2 stretched, Planar_BE_75 x 0.5) | 507 | +80 +/- 23 | -39.9 +/- 2.9 |

  Set against set, the shipped objective ships 69 +/- 25 lots fewer at
  0.03 and 32 +/- 25 more at 0.1. Most changes move the lots by less than
  12 seeds can tell, while their hours are clear: judged by lots, the
  search leaves those small gains out, and at 0.03 they add up. The
  output limit (`--max-loss`) guards the cycle-time search against the
  worst.

  `--objective shipped-first` (`Objective::ShippedFirst`, py
  `"shipped_first"`; at least two seeds a trial; for `improve` see
  there) looks at both, seed by seed: a change that clearly ships more is kept, one that
  clearly ships fewer dropped; between the two it is kept when its mean
  loses no lots and its cycle time is clearly shorter. It ships what the
  better of the other two ships in either case: at 0.03 4 +/- 20 lots more
  than the cycle-time search and 73 +/- 21 more than the shipped one, at 0.1
  32 +/- 22 more and 0 +/- 29 fewer. Its lines are 4.1 +/- 3.1 and 10.0 +/-
  2.7 h slower than the cycle-time search's and 34 and 20 h faster than the
  shipped one's, for 12 % more runs than the cycle-time search at 0.03
  and 17 % at 0.1. With scrap, search with it. Two cases of one line, with
  scrap rates made up.

  An early stop for futility was tried (2026-12-19) and not kept: stop
  adding seeds when the distance of the mean from the threshold is below
  F x the 95 % half-width the most seeds would give (spread so far), and
  then only reject (drop the change, count the limit as shipping too
  few). Same HVLM case, confirmed on 5 later seeds, paired:

  | search | runs | result |
  | --- | --- | --- |
  | tune-pm, no early stop | 490 | 3 changes, CT -6.1 +/- 5.1 h |
  | tune-pm, F 1 or 0.5 | 151 | `Litho_FE_92` x 1.5 only, CT +0.9 +/- 6.5 h |
  | tune-pm, F 1 from 6 seeds on | 238 | the same |
  | tune-joint, no early stop | 1,110 | 3 changes, 124.5 h, CT -71.7 +/- 9.4 h |
  | tune-joint, F 1 | 414 | 1 change, 228.3 h, CT -5.9 +/- 7.1 h |

  The changes worth keeping here gain about 1 h (0.1 %), which 3-6 seeds
  put on the wrong side of the cut as often as not, so the early stop
  drops exactly them; in the limit search every limit near the allowed
  loss is rejected and the bisection ends at a loose one. Accepting on the
  mean when stopped (the first version) kept a change that shipped 1 %
  too few on the confirmation. The sequential search spends its seeds
  where they decide something.

  `--from-plan` (py `from_plan=True`, `PmTuning.from_plan`) starts the
  search from PM plans: it runs the PMs as given once, fits failures per
  type at the restoration of the type's most frequent time-based plan
  and plans its interval (`plan_pm`, below). The plan's interval over
  that plan's is the type's factor (0 for `no_gain` / `no_ageing`; all
  of the type's plans scale with it). The planned factors are tried as
  one trial right after the PMs as given and kept as a change is; the
  factors then multiply each type's planned one. `--passes 0` only
  checks the plan. HVLM litho (all `no_gain`), 3 seeds, confirmed on 5
  later seeds, paired:

  | search | runs | result |
  | --- | --- | --- |
  | tune-pm, 3 seeds | 129 | 5 changes, CT -7.8 h |
  | `--from-plan --passes 0` | 7 (16 s) | plan kept, CT -12.2 +/- 3.9 h |
  | `--from-plan` | 142 | plan + 2 changes, CT -11.0 +/- 6.9 h |
  | `--from-plan --max-seeds 15` | 566 | plan + 1 change, CT -8.6 +/- 4.3 h |
  | `--max-seeds 15` (no plan) | 490 | 3 changes, CT -6.1 +/- 5.1 h |

  The plan makes the one large move (every litho PM dropped) that the
  coordinate search makes type by type and only partly; the search after
  it chases noise of about 1 h.

  PMs counted in wafers are planned too: the planning run gives the
  wafers a type's tools processed per calendar hour (track-outs x lot
  size, `PmTuned.wafers_per_h`), the type's most frequent plan is the
  one of fewest hours at that rate, and the planned hours turn back into
  wafers at it. 71 of HVLM's 106 types count wafers (1.7 to 32.7 wafers
  an hour). All PM types, `--from-plan --passes 0`, 3 seeds (25 s): 88
  `no_ageing`, 17 `no_gain` (the 7 litho types and 10 exponential ones
  whose ageing test fired by chance); every PM dropped, 3,594 shipped,
  CT -170.6 +/- 6.5 h on 5 later seeds (as given 2,688 / 784.8 h). This
  is the model, not advice: SMT2020's PMs are downtime that restores
  nothing and its failures are random, so a PM can only cost time there.
  A PM pays in the simulator only with `restoration` or
  `as_good_as_new` on ageing failures.

  These searches ran with every tool's PMs starting together, as the
  spec gives them (see `--pm-stagger` below). With the PM phases
  staggered, HVLM 90 days, 3 seeds, confirmed on 5 later seeds, paired:

  | search | PMs together | staggered |
  | --- | --- | --- |
  | as given (shipped / CT h) | 2,688 / 784.8 | 3,025 / 717.8 |
  | litho, tune-pm (129 runs) | -7.8 h | -2.7 +/- 5.4 h (1 change) |
  | litho, `--from-plan --passes 0` | -12.2 +/- 3.9 h | -6.5 +/- 9.5 h |
  | all types, `--from-plan --passes 0` | -170.6 +/- 6.5 h | -103.6 +/- 20.2 h |

  Without PMs the line is the same either way (3,594 shipped, CT 611-614
  h); about 40 % of the gain from dropping every PM, and half the litho
  gain, was the PMs falling due together. The litho plan is no longer
  clearly better than the PMs as given.
- `wafertwin downtime SPEC [--types A,B] [--causes pm,failures,setups] [--seeds N]`
  (Rust `wafertwin_cli::downtime_costs`, Python `_engine.downtime`) prices
  each cause of downtime: it takes the PMs (by time or wafers; drift
  plans stay), the failures or the setup times (the type's setup matrix
  becomes a zero change into each state its steps need: states still
  change, campaigns go) away from each equipment type in turn, and
  from all types at once, and runs the line on the same seeds. Per cause
  and type: the cycle time the cause adds and the lots it costs, paired
  by seed with 95 % intervals. Each tool draws its own random numbers,
  so the other tools see the same ones; still a change makes a run
  diverge, so every row shares the baseline's noise. HVLM 90 days:

  | cause | seeds | all types: CT h | shipped | single types above 0 | sum of single types |
  | --- | --- | --- | --- | --- | --- |
  | PMs | 3 | +175.6 +/- 6.2 | +940 | 10 of 105 (+/- 6.4 h) | +166.4 h |
  | PMs | 10 | +172.6 +/- 3.1 | +906 +/- 41 | 19 (+/- 3.0 h) | +162.0 h |
  | failures | 3 | +6.1 +/- 8.8 | -45 | 3 (+/- 7.2 h) | +110.4 h |
  | failures | 10 | +3.0 +/- 4.8 | -69.6 +/- 38.1 | 4 (+/- 3.3 h) | +79.0 h |

  PMs cost about 1.5 h of cycle time a type and add up: no single type
  stands out (the most, WE_FE_83, 7.7 +/- 3.9 h on 10 seeds). Failures
  cost nothing in all: taken from every type the line ships 70 lots
  fewer, and taken from Planar_BE_75, WE_FE_108, DE_FE_86, TF_FE_104 or
  Diffusion_FE_120 alone it ships fewer too (paired intervals below 0;
  the five together -38.8 +/- 20.4 lots, -47.4 +/- 26.0 on seeds
  100-109, also under workload control). The single-type rows sum to
  more than the all-types row because each carries the baseline's
  noise, about +1 h here.

  The cause: every tool starts the run with its PM counters at zero, so
  a group's tools (balanced by the dispatcher) reach their counter-based
  PMs together, and the time-based ones fall due at the same hour.
  Planar_BE_75's 20 tools have a 17 h weekly PM every 3,250 wafers: all
  20 stood in PM at once 0.2 % of the time, 10 or more 4.4 %. Failures
  shift the tools' counters apart; without them the PMs stay together
  (all 20: 0.8 %, 10 or more: 6.8 %) and the group's queue grows (+22.5
  +/- 5.3 min) although it lost its downtime. `Scenario.pm_stagger` (CLI
  `--pm-stagger`, py `pm_stagger=True`) starts the k-th of a group's n
  tools k/n of the way into each counter- or time-based PM interval, as
  in a line that has run for a while (time-based: the first PM k/n of
  the interval earlier, wrapped). HVLM 90 days, 10 seeds:

  | PMs | shipped | CT h | all PMs cost | all failures cost | failure rows with fewer lots |
  | --- | --- | --- | --- | --- | --- |
  | together (as given) | 2,683.9 | 784.9 | +172.6 h, 906 lots | +3.0 h, -70 lots | 5 |
  | staggered | 3,029.9 | 715.5 | +103.2 +/- 8.0 h, 560 lots | +55.0 +/- 6.2 h, 205 lots | 0 |

  Staggering alone ships 13 % more and cuts CT by 69 h. With it the
  failure rows add up (sum of types 55.5 h = all 55.0 h) and none lowers
  output; the PM rows no longer do (sum 37.6 h, all 103.2 h): each
  type's PMs cost little when spread, all together they take the
  capacity of a full line. The most: Planar_FE_77 (2 tools) +9.6 +/- 2.6
  h. The PM numbers of the studies above were measured with the PMs
  together, as the spec gives them.

  Setups, staggered, same 10 seeds: all +34.0 +/- 3.8 h and 124 +/- 26
  lots, the single types summing to 29.9 h. Three groups carry it, the
  implanters with 72 min changes in campaigns of 7 runs: Implant_132
  +10.4 +/- 3.3 h, Implant_91 +8.5 +/- 2.6, Implant_128 +8.3 +/- 2.3;
  the other six (LithoTrack, DE_BE) are within +/- 1.2 h. Next to PMs
  (+103 h) and failures (+55 h) setups are the third cause, and a
  narrow one: three groups of 24 tools.
- `wafertwin tune-pm SPEC --campaigns` (Rust `PmTuning.knob =
  Knob::Campaigns`, `scale_campaigns`; Python `tune_pm(campaigns=True)`;
  `tune-joint --campaigns` too) runs the same search on the setup
  campaigns: a factor scales the minimal runs (`SetupChange.min_runs`) of
  the changes with a campaign, rounded, 0 or below one run meaning no
  campaign; types are visited by tools x setup minutes, the PMs stay as
  given. HVLM 90 days, staggered, 3 -> 15 seeds paired, confirmed on 5:
  as given (the implanters dispatch `ls`, least setup) every factor gives
  the same events to the bit. `ls` already takes a lot keeping the
  tool's state whenever one waits, which is all a campaign asks, so the
  campaign never binds. With `--dispatch fifo` it does: without
  campaigns the implanters thrash (1,095-1,480 lots shipped vs 2,770),
  campaigns of 4-5 runs still lose output, and longer is better: 21, 21
  and 10.5 runs (factors 3, 3, 1.5) ship 2,999 / 718.4 h vs 2,770 / 761.1
  h, confirmed -42.0 +/- 6.0 h. That is where `ls` is anyway (3,030 /
  713.3 h on the same seeds): under least-setup dispatching the
  campaign length is no lever, under FIFO it stands in for it.

  Tried 2026-12-22, not kept: a queue wait limit for `ls` (a group
  field: while a lot has waited M minutes for another setup state, the
  tool changes to the longest waiting one's state, before a campaign;
  also tried: the rule picks among the late lots only, and the oldest
  late lot first, which turns `ls` into FIFO once several are late and
  thrashed: 641 -> 506 lots on one tool). It does what it says only
  where setups are rare: one tool, X every 11 min, Y every 50 h, Y's
  longest wait 220 -> 60 min, X's 49 -> 65, output equal. Where they
  are not, `ls`'s long waits are what gathers lots into one setup: a
  limit splits them, the extra setups grow the backlog past the limit
  and every wait gets longer (X every 12.5 min, Y every 100: Y's longest
  300 -> 380 min at 120). HVLM 90 days, staggered, seeds 0-2: CT 713.3
  h without, 727.1 h at 480 min, 717.3 h at 720; the implanters' mean
  waits 2-4 x longer, their longest not shorter (Implant_91 1,951 ->
  1,597 min on seed 0, 1,433 -> 2,033 on seed 2).

  Larger runs instead: the `lsm` dispatcher (least setup, most lots) is
  `ls` until every lot in the queue needs a setup, then takes the oldest
  lot of the setup state most lots wait for (least setup time among equal
  counts). `QueueEntry.setup` gives dispatchers, Python ones too, each
  lot's setup state. HVLM 90 days, staggered, 10 seeds (`--dispatch`,
  all groups): spec 3,030 / 715.5 h, `ls` 3,034 / 714.5, `lsm` 3,035 /
  715.4; paired `lsm - ls` +0.9 +/- 3.0 h and +0.7 +/- 13.1 lots. The
  implanters rarely choose between setup states with more than one lot
  waiting: nothing to gather.
- `wafertwin improve SPEC [--types A,B] [--levers tool,setups:F,repairs:F,failures:F,scrap:F,pm:F,split:N:H,merge:W:H,cover:G,alike] [--combo T=L+T=L]... [--greedy N [--rerank K] [--cost [T=]L=C]... [--budget B] [--budgets B,..] [--worths W,..] [--refine N [--refine-seeds K]] [--tune workload|conwip] [--confirm-seeds M]] [--seeds N [--max-seeds K]]`
  (Rust `wafertwin_cli::improve_line`, Python `_engine.improve`) weighs
  improvements as `downtime` prices causes: one tool more in each group
  of a type (`tool`: it stands where the group's last tool does, so the
  layout and the rails stay, and draws its own random numbers) or the
  type's setup times times F (`setups:F`, without `:F` 0.5: matrix and
  steps; states still change, campaigns stay), its mean repair time
  (`repairs:F`, the spread scales with it) or its PM durations and their
  offsets (`pm:F`; F above 0 for both; default: all four at 0.5), its
  failures (`failures:F`) or the lots they scrap (`scrap:F`), each
  type in turn on the
  same seeds; per lever and type the cycle time saved and the lots added,
  paired, most cycle time first. With `--pm-stagger` a group's PMs
  spread over one tool more. HVLM 90 days, staggered, 10 seeds (as given
  3,030 / 715.5 h), the implanters:

  | type | tools | a tool more: CT saved h | setups x 0.5 | setups x 0 |
  | --- | --- | --- | --- | --- |
  | Implant_132 | 8 | +4.8 +/- 2.6 | +6.3 +/- 3.3 | +11.9 +/- 3.4 |
  | Implant_91 | 6 | +4.7 +/- 2.4 | +4.6 +/- 2.2 | +8.8 +/- 3.2 |
  | Implant_128 | 10 | +3.7 +/- 2.2 | +5.4 +/- 3.5 | +7.5 +/- 2.0 |

  Halving the setups gains about what a ninth, seventh or eleventh tool
  does (on Implant_132 and _128 more), removing them twice that; lots
  added +9 to +29, intervals +/- 12 to 23. Setups x 0 differs from
  `downtime --causes setups` (+10.4 / 8.5 / 8.3 h) because the campaigns
  stay. A tool more on every type (106 cases, 8 min): only four gain
  clearly, Planar_FE_77 (2 tools, the costliest PMs when spread) +10.5
  +/- 3.3 h and the three implanters; the other 102 lie within their
  intervals of 0 (-1.9 to +2.2 h). In this line a tool helps only
  where a group of few tools loses much of its time; elsewhere capacity
  is no lever, as release control and the PM spread showed. Under FIFO
  on the mini fab with LITHO setups a furnace more costs 5.5 +/- 5.4 h:
  it feeds the setup-bound LITHO in another order.

  Shorter PMs and repairs, same 10 seeds:

  | type | a tool more | PMs x 0.5 | repairs x 0.5 | setups x 0.5 |
  | --- | --- | --- | --- | --- |
  | Planar_FE_77 | +10.5 +/- 3.3 | +9.0 +/- 4.1 | +2.8 +/- 2.1 | - |
  | Implant_132 | +4.8 +/- 2.6 | +2.6 +/- 3.8 | +1.0 +/- 2.6 | +6.3 +/- 3.3 |
  | Implant_91 | +4.7 +/- 2.4 | +2.2 +/- 3.3 | +0.3 +/- 3.3 | +4.6 +/- 2.2 |
  | Implant_128 | +3.7 +/- 2.2 | +3.2 +/- 3.0 | +1.2 +/- 3.2 | +5.4 +/- 3.5 |

  On Planar_FE_77 halving its PMs gains about what a third tool does; on
  the implanters the setups are the lever, PMs and repairs come after.
  Over all 105 types with PMs or failures (210 cases, 17 min): PMs x 0.5
  gains clearly on three (Planar_FE_77, Implant_128 +3.2 +/- 3.0,
  WE_FE_83 +2.4 +/- 2.0), the single types summing to 46.7 h (all PMs
  cost 103.2 h); repairs x 0.5 only on Planar_FE_77, summing to 15.0 h
  (all failures 55.0 h). The other rows lie within their intervals of
  0: one lever on one type moves this line little, except on the few
  groups named here.

  `--combo TYPE=LEVER+TYPE=LEVER` (repeatable; Rust
  `ImproveOptions.combos`, `parse_combo`, `Combo`; py `combos=[...]`)
  pulls its levers together and runs each part alone too (without
  `--types`/`--levers` only the parts): the combination's gain, the sum
  of its parts' and, per seed, together minus parts (above 0 the levers
  help each other, below 0 they overlap). Same 10 seeds:

  | together | CT saved h | lots | parts alone | together minus parts |
  | --- | --- | --- | --- | --- |
  | Planar_FE_77 PMs x 0.5 + three implanters' setups x 0.5 | +26.9 +/- 2.1 | +80.6 +/- 18.8 | +25.2 | +1.7 +/- 9.6 |
  | a tool more on Planar_FE_77 and the three implanters | +22.4 +/- 4.8 | +72.9 +/- 19.9 | +23.6 | -1.2 +/- 6.4 |
  | three implanters' setups x 0.5 | +15.6 +/- 2.7 | +49.7 +/- 10.8 | +16.2 | -0.6 +/- 5.8 |
  | Planar_FE_77 a tool more + PMs x 0.5 | +10.3 +/- 4.3 | +33.4 +/- 16.3 | +19.4 | -9.2 +/- 4.5 |
  | Implant_132 a tool more + setups x 0.5 | +9.5 +/- 3.8 | +29.2 +/- 23.5 | +11.1 | -1.7 +/- 3.4 |

  Levers on different groups add up; on one group they overlap: with a
  third tool Planar_FE_77 no longer waits, and halving its PMs adds
  nothing (10.3 h, the tool alone 10.5). Without new tools, halving
  Planar_FE_77's PMs and the implanters' setups saves 26.9 h (3.8 %) and
  ships 81 lots more (2.7 %); together the interval is narrower than any
  part's, as the noise of separate runs does not add.

  `--greedy N` (Rust `ImproveOptions.greedy`, `GreedyStep`,
  `Improvement::greedy_set`; py `greedy=N`) builds a set of at most N
  levers from those clear alone (95 % interval above 0), most gain first:
  each is pulled on top of the set so far and runs on the same seeds
  (the set's runs are not run again); it stays only when what it adds is
  clear of 0. Same 10 seeds, all 106 types and the four levers (325
  cases, then 11 steps; 17 min on 32 threads):

  | step | lever | adds h | set saves h | lots |
  | --- | --- | --- | --- | --- |
  | kept | Planar_FE_77 a tool more | +10.5 +/- 3.3 | +10.5 | +17.8 |
  | left | Planar_FE_77 PMs x 0.5 | -0.2 +/- 3.3 | | |
  | kept | Implant_132 setups x 0.5 | +7.2 +/- 2.9 | +17.6 | +50.7 |
  | kept | Implant_128 setups x 0.5 | +7.7 +/- 2.3 | +25.4 | +58.2 |
  | left | Implant_132 a tool more | +2.0 +/- 2.3 | | |
  | left | Implant_91 a tool more | +1.3 +/- 1.7 | | |
  | kept | Implant_91 setups x 0.5 | +3.0 +/- 2.9 | +28.4 | +80.4 |
  | kept | Implant_128 a tool more | +3.8 +/- 2.5 | +32.2 +/- 4.2 | +91.0 +/- 18.0 |
  | left | Implant_128 PMs x 0.5, Planar_FE_77 repairs x 0.5, WE_FE_83 PMs x 0.5 | -0.5 to +0.5 | | |

  Five levers save 32.2 h (4.5 %) and ship 91 lots more (3.0 %), two of
  them tools. The order matters: the tool on Planar_FE_77 came first, so
  halving its PMs (+9.0 alone, +26.9 with the implanters' setups in the
  combination above) adds nothing. A lever left out by a narrow margin
  (Implant_132 a tool more) may still pay; the build keeps only what the
  seeds show clearly.

  `--cost [TYPE=]LEVER=C` (repeatable; LEVER as `tool`, `setups`, ... or
  with its factor; the most specific key wins; Rust
  `ImproveOptions.costs`, py `costs={...}`) orders the build by cycle
  time saved per cost (cost 0 first) and needs a cost for every lever
  tried; `--budget B` (`budget`) skips a lever that would spend more than
  B on the set, cheaper ones are still tried; `GreedyStep.cost`,
  `Improvement::greedy_cost`. The costs below are made up (a tool 10, any
  lever halving a time 2), on the five types with clear gains (18 cases):

  | step | lever | cost | adds h | set saves h | lots |
  | --- | --- | --- | --- | --- | --- |
  | kept | Planar_FE_77 PMs x 0.5 | 2 | +9.0 +/- 4.1 | +9.0 | +15.3 |
  | kept | Implant_132 setups x 0.5 | 2 | +4.9 +/- 3.2 | +13.9 | +39.4 |
  | kept | Implant_128 setups x 0.5 | 2 | +6.8 +/- 2.8 | +20.6 | +60.7 |
  | kept | Implant_91 setups x 0.5 | 2 | +6.3 +/- 3.1 | +26.9 | +80.6 |
  | kept | Implant_128 PMs x 0.5 | 2 | +2.9 +/- 2.2 | +29.9 +/- 3.9 | +83.4 +/- 25.7 |
  | left | Planar_FE_77 repairs, WE_FE_83 PMs x 0.5 | 2 each | -0.9, +0.5 | | |
  | left | a tool more on the four types | 10 each | -0.4 to +3.1 | | |

  For 10 the set saves 29.9 h; the unpriced build's set (two tools,
  three setups: 26 at these prices) saved 32.2 h. After the cheap levers
  no tool adds clearly, so budgets of 10 and 20 give the same set.

  `--tune workload|conwip` (with `--max-loss`, `--tolerance`; Rust
  `ImproveOptions.tune`, `TunedSet`, py `tune=`, `max_loss=`,
  `tolerance=`) then searches the release limit as `wafertwin tune` does,
  on the same seeds, on the line as given and with the set; the set's
  limit must ship on each seed what the line as given ships without
  control, less the loss (paired), so the extra capacity may go to a
  tighter limit. The set above, workload control, 1 % loss (3 min):

  | line | trial | limit h | shipped | CT h | lead time h |
  | --- | --- | --- | --- | --- | --- |
  | as given | best | 192.0 | 3,023 | 709.5 | 715.2 |
  | as given | tightest | 130.0 | 3,004 | 662.8 | 722.9 |
  | with the set | best | none | 3,113 | 685.7 | 685.7 |
  | with the set | tightest | 109.3 | 3,012 | 616.3 | 713.2 |

  Lead time saved 29.6 +/- 3.6 h (paired, best vs best). The capacity
  the set frees buys a tighter limit (109 h) and 93 h less cycle time at
  the old volume, but the lots then wait before release: lead time is
  shortest without control, shipping 90 lots more. Release control moves
  the waiting out of the line; it does not shorten it.

  Over 360 days (10 seeds, 3 min; `--horizon-h 8640 --combo ...`) the
  line as given ships 16,603 lots at 1,179.4 h, its WIP growing; both
  sets save more there, and their parts add up:

  | lever or set | CT saved h | lots |
  | --- | --- | --- |
  | Planar_FE_77 a tool more | +61.1 +/- 6.8 | +338.8 +/- 30.1 |
  | Planar_FE_77 PMs x 0.5 | +57.3 +/- 9.1 | +339.4 +/- 37.8 |
  | Implant_91 setups x 0.5 | +9.1 +/- 3.5 | +15.9 +/- 27.2 |
  | Implant_132 setups x 0.5 | +9.0 +/- 3.9 | +15.2 +/- 26.6 |
  | Implant_128 a tool more | +5.9 +/- 4.4 | +35.8 +/- 22.9 |
  | Implant_128 setups x 0.5 | +5.3 +/- 4.2 | +33.9 +/- 29.1 |
  | Implant_128 PMs x 0.5 | +4.7 +/- 5.3 | +9.5 +/- 25.8 |
  | unpriced set (two tools, three setups) | +92.6 +/- 9.3 | +421.6 +/- 35.9 |
  | priced set (five halvings, 10) | +88.9 +/- 9.7 | +394.3 +/- 32.8 |

  The sets save 7.9 and 7.5 % of the cycle time (4.5 and 4.2 % over 90
  days) and ship 2.5 and 2.4 % more; together minus parts +2.1 +/- 9.2
  and +3.4 +/- 13.0 h. Planar_FE_77 carries most of it: the planar
  group's backlog grows with the horizon (planar groups ~95 % of
  available time), so a tool or halved PMs there pay about six times
  their 90-day gain, the implanters' setups only two to three times. Its
  PM halving now matches the tool. The 90-day build chose levers that
  still hold over a year, and the cheap set stays within 4 h of the
  unpriced one.

  But they are not the year's best. Searched again over 360 days (all
  types and levers on 3 seeds, 325 cases, 27 min; then the six types with
  clear gains, `--greedy 10` on 10 seeds, 15 min each), a second planar
  group shows: Planar_FE_79 (5 tools) a tool more +38.8 +/- 6.0 h or PMs x
  0.5 +40.4 +/- 5.7 h, ~350 lots, invisible over 90 days. Behind
  Planar_FE_77 it is the next bottleneck: on top of that group's tool its
  PM halving adds +66.9 +/- 8.9 h, more than alone.

  | step | unpriced: lever | adds h | priced: lever (cost) | adds h |
  | --- | --- | --- | --- | --- |
  | 1 | Planar_FE_77 a tool more | +61.1 | Planar_FE_77 PMs x 0.5 (2) | +57.3 |
  | 2 | Planar_FE_79 PMs x 0.5 | +66.9 | Planar_FE_79 PMs x 0.5 (2) | +69.1 |
  | 3 | Planar_FE_79 a tool more | +9.1 | Implant_91 setups x 0.5 (2) | +7.5 |
  | 4 | Implant_132 setups x 0.5 | +9.0 | Implant_132 setups x 0.5 (2) | +10.4 |
  | 5 | Implant_91 a tool more | +9.9 | Planar_FE_79 a tool more (10) | +7.2 |
  | 6 | Implant_132 a tool more | +6.6 | Implant_128 setups x 0.5 (2) | +9.0 |
  | 7 | Implant_128 a tool more | +7.4 | Implant_91 PMs x 0.5 (2) | +7.3 |
  | 8 | Implant_128 setups x 0.5 | +11.6 | EPI_38 a tool more (10) | +10.6 |
  | 9 | | | Implant_128 a tool more (10) | +7.5 |
  | set | five tools, three halvings (56) | +181.7 +/- 15.8 h, +1,053 lots | three tools, six halvings (42) | +185.9 +/- 14.1 h, +1,074 lots |

  Both sets save about twice the 90-day sets' 89-93 h over the same year
  (15.4 and 15.8 % of the cycle time, +6.3 and +6.5 % shipped); the two
  planar PM halvings alone, for 4, save 126.4 +/- 14.3 h. Repairs x 0.5
  add nothing once the planar groups' PMs are halved. The line as given
  does not keep up over a year (its WIP grows), so gains measured on it
  grow with the horizon: search on the horizon that is to be planned for.

  The priced 360-day set with `--tune workload` (1 % loss, 24 min with
  the build):

  | line | trial | limit h | shipped | CT h | lead time h |
  | --- | --- | --- | --- | --- | --- |
  | as given | none | | 16,603 | 1,179.4 | 1,179.4 |
  | as given | best | 192.0 | 16,934 | 876.0 | 1,148.0 |
  | as given | tightest | 148.1 | 16,456 | 773.3 | 1,214.5 |
  | with the set | best | none | 17,677 | 993.5 | 993.5 |
  | with the set | tightest | 119.2 | 16,500 | 696.8 | 1,166.0 |

  Over a year the line as given gains from control (192 h ships 331
  lots more and cuts the lead time by 31 h: its WIP no longer swamps
  the bottleneck), as `wafertwin tune` found before; over 90 days it did
  not. With the set the best is again no control: lead time 154.5 +/-
  11.4 h shorter than the given line's best, 1,074 lots more than
  without control. The tightest limit holds the old volume at 697 h
  cycle time but 1,166 h lead time. The set's cycle time comes out
  117.5 +/- 8.9 h longer than the controlled given line's: that line
  waits before release instead.

  Does the set's line keep up? Releases are fixed by the spec (about
  1,716 lots a month, 5,151 in 90 days), so the WIP at the end is
  released minus shipped. The same set over 90 to 360 days (5 seeds,
  `--combo`, 10 min):

  | days | given: shipped | WIP | shipped that quarter | set: shipped | WIP | shipped that quarter |
  | --- | --- | --- | --- | --- | --- | --- |
  | 90 | 3,033 | 2,118 | 3,033 | 3,199 | 1,952 | 3,199 |
  | 180 | 7,488 | 2,812 | 4,456 | 7,853 | 2,447 | 4,654 |
  | 270 | 12,041 | 3,409 | 4,553 | 12,728 | 2,722 | 4,875 |
  | 360 | 16,602 | 3,998 | 4,561 | 17,688 | 2,912 | 4,960 |

  The line as given ships 88.5 % of each quarter's 5,150 releases once
  full: its WIP grows by ~590 lots a quarter without end, and the cycle
  time with it (712 -> 1,180 h). With the set the growth slows (+495,
  +275, +190) and the last quarter ships 96.3 %; it has not levelled off
  within the year. About 4 % more capacity at the next bottleneck, or
  release control, would be needed to hold the WIP.

  `--base TYPE=LEVER+TYPE=LEVER` (Rust `ImproveOptions.base`, py
  `base="..."`) pulls a set first: the line as given is then the spec's
  with it, and every gain, combination, build and tuning is measured on
  it, so the next bottleneck behind a chosen set shows. On the priced
  360-day set (all types and levers on 3 seeds, 41 min with 12 threads)
  no lever stands out: the largest, Implant_90 a tool more, +16.8 +/-
  15.5 h; nearly every interval holds 0. The eight types on top, 10
  seeds, `--greedy 10` (13 min):

  | step | lever | adds h | set saves h | lots |
  | --- | --- | --- | --- | --- |
  | kept | Dielectric_FE_130 a tool more | +16.0 +/- 6.9 | +16.0 | +80.5 |
  | kept | Planar_BE_75 PMs x 0.5 | +11.7 +/- 4.2 | +27.8 | +137.8 |
  | left | Dielectric_FE_130 PMs x 0.5 | -0.4 +/- 6.3 | | |
  | kept | Implant_90 a tool more | +11.0 +/- 7.3 | +38.8 | +186.0 |
  | left | Planar_BE_75 a tool more | -1.9 +/- 3.7 | | |
  | kept | Planar_FE_77 a tool more | +8.7 +/- 2.9 | +47.4 +/- 8.6 | +206.3 +/- 45.9 |
  | left | Planar_FE_77 PMs x 0.5 | -2.7 +/- 5.0 | | |

  Four levers more save 47.4 h (4.8 % of the set's 993.5 h) and ship
  206 lots more (1.2 %): a quarter of the first set's gain for three
  tools and a halving. The shortfall is spread over many groups now;
  release control, not another tool, is the lever left for the WIP.

  But control does not hold it either. `--base` (the priced set)
  `--types` the four `--levers tool,pm --greedy 10 --tune workload`
  (10 seeds, 14 min; the build keeps the same four):

  | line | trial | limit h | shipped | CT h | lead time h |
  | --- | --- | --- | --- | --- | --- |
  | priced set | best | none | 17,677 | 993.5 | 993.5 |
  | priced set | tightest | 154.6 | 17,520 | 851.5 | 1,014.9 |
  | + four levers | best | none | 17,884 | 946.0 | 946.0 |
  | + four levers | tightest | 618.4 | 17,604 | 797.1 | 976.1 |

  On both lines no limit gives the shortest lead time (47.4 +/- 8.6 h
  less with the four levers); the tightest limit takes 142 and 149 h off
  the cycle time but adds 21 and 30 h to the lead time. (The two limits are in
  hours of work per tool at the default bottleneck, the group of the
  highest planned utilization, which the added tools change.) With
  20,600 lots released in the year and 17,884 shipped, ~2,700 lots are
  still in the line or waiting at its end: the release plan stays above
  what the line ships, and a limit only moves the excess in front of
  the line.

  What does the line with both sets keep up with? The spec with every
  product's wafer starts times F, the same 13 levers as `--base`, 5
  seeds, 270 and 360 days (12 runs a factor; ~25 min): last quarter =
  shipped from day 270 to 360 against the 5,150 F released.

  | F | shipped (360 d) | last quarter shipped / released | WIP at 360 d | CT 270 -> 360 d h |
  | --- | --- | --- | --- | --- |
  | 1.00 | 17,882 | 96.4 % | 2,718 | 883.5 -> 939.9 |
  | 0.97 | 17,712 | 98.2 % | 2,270 | 822.4 -> 860.9 |
  | 0.95 | 17,582 | 100.2 % | 1,988 | 784.1 -> 809.3 |
  | 0.92 | 17,233 | 100.5 % | 1,719 | 728.2 -> 741.1 |
  | 0.90 | 16,933 | 99.7 % | 1,607 | 702.7 -> 711.1 |

  From F 0.95 the last quarter ships what it releases (~1,630 lots a
  month): the line keeps up with 95 % of the plan. The mean cycle time
  still creeps up at 0.90 (+8 h), as the first lots, shipped through an
  empty line, weigh less. At 0.95 the line ships 300 lots (1.7 %) less
  than at the full plan, at 809 h cycle and lead time against 940 h
  uncontrolled and 976 h lead at the tightest workload limit; but 5 % of
  the orders are then not released at all: a smaller plan, not a better
  release of the same one.
- `wafertwin keep-up SPEC` (Rust `wafertwin_cli::keep_up`, `KeepUp`,
  `KeptUp`, `RateTrial`; py `_engine.keep_up`) searches that factor: every
  product's wafer starts times F (line, capacity plan and layout as the
  spec and `--base` give them), and F keeps up when the lots shipped from
  `--from-h` (default half the horizon) to the end are at
  least 1 - `--slack` (0.005) of those released then, means over
  `--seeds`. From `--max-factor` (1) down by `--step` (0.05) until one
  keeps up, then bisected to `--tolerance` (0.01); per trial the window's
  released, shipped, WIP growth and the cycle time of its lots, and the
  95 % interval of shipped / released over the seeds (`RateTrial.ci95`).
  With `--max-seeds K` a factor whose interval holds 1 - slack gets
  `--seeds` more, up to K; the last line gives the largest factor that
  clearly keeps up and the smallest that clearly does not
  (`KeptUp::clearly_kept`, `clearly_over`). HVLM 360 days, last quarter
  (`--from-h 6480`), 5 seeds, 2 min a line with 12 threads (its 1.0 and 0.95 windows
  equal the table above to the lot):

  | line | keeps up with | window at it: shipped / released | cycle time of the window's lots h | at 1.0: shipped / released |
  | --- | --- | --- | --- | --- |
  | as given | 0.919 | 99.9 % | 952.7 | 88.6 % |
  | priced 360-day set | 0.950 | 99.7 % | 927.7 | 96.3 % |
  | both sets | 0.956 | 99.9 % | 899.1 | 96.4 % |

  The line as given ships more lots in the year at 0.95 (16,834) than at
  the full plan (16,602): its excess WIP costs throughput. The window
  is short for these factors: over 90 days the ratio varies by about
  +/- 1 % between sets of seeds, so 0.950 and 0.956 are the same here;
  the 540-day check below tells the lines apart.

  `--objective shipped-first` (`Objective::ShippedFirst`, py
  `"shipped_first"`, at least two seeds) looks at both here too: a lever
  that clearly ships more is kept, one that clearly ships fewer left;
  between the two it is kept when its mean loses no lots and it clearly
  saves cycle time. The levers are listed and tried with the clear gains
  in lots first; with `--cost` they are tried by hours saved per cost and
  the lots only decide what stays. HVLM with scrap (360 days at 95 % of the
  plan, `--pm-stagger`, every type Weibull 3, `restoration` 1, scrap p; six
  types, levers tool at cost 10, `pm:0.5`, `setups:0.5`, `repairs:0.5` at 2,
  `cover` and `cover:0.5` at 1, `--budget 14`, 10 seeds), the sets against
  the line as given on 20 seeds no build saw:

  | p | objective | cost | lots shipped | cycle time h |
  | --- | --- | --- | --- | --- |
  | 0.03 | cycle time | 12 | +283 +/- 33 | -59.1 +/- 6.5 |
  | 0.03 | shipped | 11 | +262 +/- 33 | -55.4 +/- 5.7 |
  | 0.03 | shipped first | 6 | +282 +/- 30 | -63.7 +/- 6.4 |
  | 0.1 | cycle time | 11 | +96 +/- 23 | -53.1 +/- 2.3 |
  | 0.1 | shipped | 10 | +33 +/- 24 | -20.7 +/- 2.5 |
  | 0.1 | shipped first | 5 | +51 +/- 23 | -31.0 +/- 2.5 |

  Unlike in the PM searches it is not the best in lots in both cases. At
  0.03 it ships what the cycle-time set does (-2 +/- 26 lots) for half the
  cost; at 0.1 it stops early and ships 45 +/- 21 lots fewer than the
  cycle-time set, set against set. There it left two levers that saved 9 h
  each because their means lost 2 and 8 lots, within intervals of +/- 42
  to 44: with 10 seeds the sign of such a mean is a coin toss, and no
  lever is tried twice. By lots alone, one tool took the budget, as few
  gains in lots are clear. So with scrap, build with `cycle-time` too and
  compare the sets by lots (`load-curve --line`), or give the unclear
  levers more seeds (`--max-seeds`, next). A first version tried the clear
  gains in lots first with costs too: at 0.1 the tool then came first, and
  its set cost 14 for lots no different (17 +/- 25 more). Two cases of one line, with
  scrap rates and costs made up.

  `--max-seeds K` (Rust `ImproveOptions.max_seeds`, py `max_seeds=`; needs
  `--greedy`) gives a step the build cannot decide `--seeds` more seeds at a
  time, up to K, and leaves the lever when it is still unclear. With
  `shipped-first` the build then also tries levers that clearly save hours
  alone while their lots are unclear, even with a mean below 0. Levers that
  are unclear alone get no more seeds and are not tried. `--confirm-seeds`
  start after K; `--refine` needs `--refine-seeds` of at least K. The builds
  above again with `--max-seeds 30` (8 to 14 min each, 18 threads), all sets
  against the line as given on 20 other seeds no build saw:

  | p | objective | 10 seeds: cost | lots | h | 10 to 30 seeds: cost | lots | h |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | 0.03 | cycle time | 12 | +264 +/- 25 | -56.1 | 6 | +272 +/- 27 | -59.8 |
  | 0.03 | shipped | 11 | +240 +/- 27 | -52.2 | 11 | +156 +/- 26 | -34.9 |
  | 0.03 | shipped first | 6 | +272 +/- 27 | -59.8 | 6 | the same set | |
  | 0.1 | cycle time | 11 | +104 +/- 26 | -51.7 | 13 | +107 +/- 31 | -54.4 |
  | 0.1 | shipped | 10 | +40 +/- 26 | -18.2 | 10 | the same set | |
  | 0.1 | shipped first | 5 | +52 +/- 24 | -28.3 | 11 | +104 +/- 26 | -51.7 |

  At 0.1 `shipped-first` now builds the very set `cycle-time` builds on 10
  seeds: the 52 +/- 22 lots it was short are gone. At 0.03 `cycle-time`
  finds the cheap set `shipped-first` had, for half its former cost; its lots
  and hours do not differ clearly. `shipped` gets worse at 0.03, by 84 +/- 31
  lots: on 30 seeds a tool on Planar_FE_77 is just clear (+21 +/- 20 lots)
  and takes the budget; on 10 it was unclear and left, and the tool on
  Planar_FE_79, tried next, added 119. More seeds decide whether a lever
  helps, not whether it is the best use of the budget: the order comes from
  the gains alone, before the levers overlap. `shipped-first` also leans
  towards keeping: a mean loss gets more seeds, a mean gain in lots with
  clear hours is kept at once. Use `--max-seeds` with `shipped-first` and
  `cycle-time`; without it nothing changes.

  `--rerank K` (Rust `ImproveOptions.rerank`, py `rerank=`; needs
  `--greedy`) mends that order: before each lever after the first one kept,
  the K next in line run on top of the set, and the one that adds most there
  (per cost with `--cost`) is tried. What a lever added is its place in the
  line from then on, so one that overlaps with the set falls back and others
  come up. What is kept, and which levers are tried at all (those clear
  alone), stays as before. The builds with `--max-seeds 30` again with
  `--rerank 6`, against the line as given on 20 more unseen seeds:

  | p | objective | order from the gains alone: cost | lots | h | reranked: cost | lots | h |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | 0.03 | shipped | 11 | +187 +/- 27 | -44.2 | 13 | +308 +/- 33 | -68.1 |
  | 0.03 | cycle time, shipped first | 6 | +309 +/- 28 | -63.5 | 6 | the same set | |
  | 0.1 | shipped | 10 | +60 +/- 32 | -22.3 | 10 | the same set | |
  | 0.1 | cycle time | 13 | +122 +/- 29 | -56.5 | 11 | +135 +/- 29 | -53.6 |
  | 0.1 | shipped first | 11 | +135 +/- 29 | -53.6 | 11 | the same set | |

  By lots at 0.03 the tool goes to Planar_FE_79 now, for 120 +/- 27 lots
  more. That only catches up with the set the other two objectives build for
  half the cost (-2 +/- 21 lots). At 0.1 the tool is the only lever
  clear in lots alone, so there is nothing to rank and `shipped` stays 75
  +/- 31 lots behind: with these levers, build with `cycle-time` or
  `shipped-first` on a line with scrap (with `failures:F` and `scrap:F`
  `worth:W` is the one, below). For those the order hardly matters here: one set differs,
  by a PM cut of cost 2 that 30 seeds could not decide this time, its lots
  not clearly (13 +/- 24), its cycle time 2.9 +/- 1.9 h longer. A build
  took 8 to 17 min, up to 36 % more than without.
  The best of K on the build's seeds looks a little better than it is:
  confirm the set (`--confirm-seeds`). Without it nothing changes.

  What to improve as the scrap rate changes: the same line (HVLM, 360 days,
  95 % of the plan, every type Weibull 3, PMs as good as new) with
  `scrap_on_failure` p on every type, 20 seeds, lots shipped more than as
  given. First the whole line, every type changed at once:

  | p | shipped / scrapped as given | all PMs x 0.5 | all repairs x 0.5 | all MTBFs x 2 | p x 0.5 |
  | --- | --- | --- | --- | --- | --- |
  | 0 | 16,868 / 0 | +1,070 +/- 33 | +315 +/- 21 | +435 +/- 25 | |
  | 0.01 | 16,551 / 494 | +934 +/- 34 | +281 +/- 31 | +635 +/- 31 | +166 +/- 31 |
  | 0.03 | 15,957 / 1,522 | +550 +/- 33 | +234 +/- 30 | +989 +/- 33 | +453 +/- 26 |
  | 0.1 | 13,309 / 4,846 | +125 +/- 23 | +85 +/- 22 | +2,831 +/- 30 | +1,945 +/- 48 |

  Tool time loses its worth in lots as scrap rises, since the lots scrapped
  leave room on the tools; fewer failures gain it. The two change places
  between 0.01 and 0.03. They are not equal efforts: with PMs that renew the
  tool, twice the MTBF cuts the failures by 70 %, not by half. Read the
  change down a column rather than the sizes across a row. At 0.1 fewer
  failures make the cycle time longer (-49 +/- 5 h), as more lots stay in
  line: compare by lots.

  Then single types: `improve` with a tool more and PMs, setups, repairs x
  0.5 and `cover:0.5` on every type (3 seeds at each p), and the 44 levers
  that came out on top at some p again on 20 unseen seeds. Lots, and hours
  of cycle time saved:

  | lever | p 0 | p 0.01 | p 0.03 | p 0.1 |
  | --- | --- | --- | --- | --- |
  | Planar_FE_77 tool | +222 +/- 32, 45.8 h | +208 +/- 36, 44.5 h | +158 +/- 35, 44.3 h | +41 +/- 23, 21.1 h |
  | Planar_FE_77 PMs x 0.5 | +218 +/- 30, 39.1 h | +208 +/- 37, 39.4 h | +158 +/- 34, 36.3 h | +35 +/- 24, 15.5 h |
  | Planar_FE_77 cover:0.5 | +206 +/- 27, 34.5 h | +176 +/- 35, 30.9 h | +134 +/- 34, 28.4 h | +14 +/- 21, 10.9 h |
  | Planar_FE_79 PMs x 0.5 | +148 +/- 27, 14.0 h | +107 +/- 29, 13.2 h | +71 +/- 31, 16.8 h | +21 +/- 22, 7.4 h |
  | Planar_FE_79 tool | +136 +/- 27, 18.3 h | +107 +/- 34, 13.9 h | +44 +/- 32, 13.7 h | +16 +/- 22, 9.0 h |
  | Planar_FE_77 repairs x 0.5 | +100 +/- 28, 14.4 h | +94 +/- 25, 10.7 h | +66 +/- 28, 12.4 h | +2 +/- 31, 0.6 h |
  | Implant_128 setups x 0.5 | +40 +/- 23, 12.2 h | +24 +/- 28, 9.5 h | +21 +/- 22, 9.8 h | +13 +/- 21, 8.0 h |
  | clear in lots, of 44 | 18 | 11 | 9 | 2 |

  The order of the types does not turn: the two planar groups lead at every
  p, and no other lever takes their place. What goes is the gain: at 0.1
  only the first two are clear in lots, and with 44 levers about one looks
  clear by chance. So these levers find the bottleneck with scrap as
  without, but from p 0.03 on the larger gain lies in fewer failures or
  less scrap: the next two levers. One line, scrap rates made up.

  `failures:F` (Rust `Lever::Failures`) multiplies a type's failure rate at
  every age by F, 0 for no failures; `scrap:F` (`Lever::Scrap`) multiplies
  its `scrap_on_failure`. Neither is among the default levers. The rate and
  not the MTBF, so that a half never means more than a half: exponential
  failures, and those of a tool that PMs keep young, halve at 0.5 (mini fab
  x 0.52 and 0.50), but a tool that wears out and is only repaired gets old
  enough to fail all the same (Weibull 3: x 0.80; the MTBF grows by
  F^(-1/k)). The line above, every type at once, 20 seeds (h: change in
  cycle time, minus = shorter):

  | p | `failures:0.5`: lots | h | `scrap:0.5`: lots | h | `repairs:0.5`: lots | h |
  | --- | --- | --- | --- | --- | --- | --- |
  | 0.03 | +402 +/- 30 | -16.0 | +453 +/- 26 | +54.8 | +234 +/- 30 | -81.4 |
  | 0.1 | +1,123 +/- 33 | +14.4 | +1,945 +/- 48 | +87.8 | +85 +/- 22 | -42.5 |

  Here half the rate takes only 28 % off the failures. Then greedy builds
  with and without the two (ten types: the two planar groups, two
  implanters, six from a screen of the new levers on 3 seeds; a tool 10,
  everything else 2, budget 14, 10 to 30 seeds, `--rerank 6`), each set
  against the line as given on 20 unseen seeds:

  | p | levers, objective | set | cost | lots | h |
  | --- | --- | --- | --- | --- | --- |
  | 0.03 | without, cycle time | planar FE_77, FE_79 PMs, Implant_128 setups, Implant_132 repairs | 8 | +321 +/- 23 | -82.9 |
  | 0.03 | with, cycle time | the same set | 8 | | |
  | 0.03 | with, shipped | LithoTrack_FE_95 scrap for the repairs | 8 | +335 +/- 27 | -81.7 |
  | 0.1 | without, cycle time | planar PMs, implanters' setups, Implant_128 PMs | 10 | +100 +/- 18 | -43.1 |
  | 0.1 | with, cycle time | the same set | 10 | | |
  | 0.1 | with, shipped | scrap of DE_FE_86, Diffusion_BE_123, _FE_94, _FE_44, LithoTrack_FE_95; failures of DE_FE_86, Diffusion_BE_123 | 14 | +585 +/- 27 | +20.4 |

  At 0.1 the set by lots ships 485 +/- 31 more than the one by cycle time,
  none of its levers on the planar groups: it saves lots, not tool time. At 0.03
  the two are level (+13 +/- 13 lots), the bottleneck still comes first.
  `cycle-time` never takes either lever, because a lot saved is a lot more
  to wait for. So with these levers on a line with scrap build with
  `--objective shipped`, or better `worth:W` below. The costs decide such a comparison and are made up
  here: what halving the scrap of an etcher costs is for the fab to say.

  `shipped-first` does not replace it. Built the same way with the two
  levers, and the three sets compared on 20 further seeds (against the line
  as given):

  | p | objective | cost | lots | h |
  | --- | --- | --- | --- | --- |
  | 0.03 | cycle time, shipped first (the same set) | 8 | +317 +/- 29 | -78.6 |
  | 0.03 | shipped | 8 | +307 +/- 33 | -72.3 |
  | 0.1 | cycle time | 10 | +83 +/- 20 | -48.1 |
  | 0.1 | shipped first | 14 | +158 +/- 24 | -46.4 |
  | 0.1 | shipped | 14 | +590 +/- 19 | +16.8 |

  At 0.1 it ships 432 +/- 29 lots fewer than `shipped` at the same cost.
  With costs it tries the levers by hours saved per cost, and less scrap
  saves none: the budget of 14 goes to the cycle-time set and two failure
  levers (LithoTrack_FE_95, Diffusion_FE_44; +75 +/- 27 lots over that set)
  before any `scrap:F` is tried. At 0.03 `shipped` ships as many lots
  (-10 +/- 23) with a cycle time 6.3 +/- 3.3 h longer. So none of the three
  is best at both; the next objective is made for that.

  `--objective worth:W` (Rust `Objective::Worth(W)`, py
  `objective="worth:W"`; also in `tune-pm` and `tune-joint`) adds the two up:
  lots shipped more plus W lots for every hour of cycle time saved, the
  interval taken from each seed's own sum. The build ranks by it, per cost
  with `--cost`, and keeps what is clearly worth something (`Gain.worth`,
  `GreedyStep.added_worth`). W is for the fab to say: what an hour of mean
  cycle time costs over what a lot earns, both over the simulated time. The
  same builds once more, all sets on 20 further seeds against the line as
  given; the last columns are lots + W x hours:

  | p | objective | cost | lots | h | worth at W 1 | at W 10 |
  | --- | --- | --- | --- | --- | --- | --- |
  | 0.03 | cycle time, shipped first | 8 | +307 +/- 30 | -77.6 | +385 +/- 33 | +1,083 +/- 73 |
  | 0.03 | shipped, `worth:1` (the same set) | 8 | +336 +/- 27 | -76.9 | +413 +/- 31 | +1,106 +/- 75 |
  | 0.1 | cycle time | 10 | +77 +/- 24 | -45.2 | +123 +/- 23 | +529 +/- 29 |
  | 0.1 | shipped first | 14 | +154 +/- 21 | -44.9 | +199 +/- 20 | +603 +/- 28 |
  | 0.1 | shipped | 14 | +593 +/- 29 | +18.5 | +575 +/- 29 | +409 +/- 32 |
  | 0.1 | `worth:1` | 14 | +606 +/- 31 | +0.7 | +605 +/- 31 | +599 +/- 35 |
  | 0.1 | `worth:10` | 14 | +461 +/- 27 | -33.5 | +494 +/- 27 | +796 +/- 38 |

  At 0.1 `worth:1` ships as many lots as `shipped` (+12 +/- 22) with a cycle
  time 17.8 +/- 2.1 h shorter: Planar_FE_77's PMs take the place of
  Diffusion_BE_123's failures. `worth:10` takes both planar PMs, the
  implanters' setups and the three best scrap levers, for 145 +/- 28 lots
  fewer than `worth:1` and 34.2 +/- 2.9 h less; the two are level where an
  hour is worth about 4 lots. At 0.03 the levers that save hours save the
  lots too, and W hardly matters (`--worths`, next). So on a line
  with scrap use `worth:W`; a small W already keeps `shipped` from paying
  for a few lots with many hours. A build took 45 to 61 min at 4 threads, as
  the others. One line, costs and scrap rates made up.

  `--worths W,..` (needs `--greedy`; Rust `ImproveOptions.worths`,
  `Improvement.worths`, py `worths=`) asks for several W at once. It builds
  a set for each W, sharing the simulations, and gives each W the most
  valuable of all the sets built, within the budget. Per W it shows the set,
  its lots, hours and value, on `--confirm-seeds` later seeds too, and
  where the set changes the worth of an hour at which it is level with the
  one before: the fab then only has to say whether an hour is worth more or
  less than that. The level comes with its 95 % interval, the worths at which
  neither set is clearly the better one (`SetGain.level_ci95`; Fieller's, as
  it is the ratio of two means): it has no upper end when the hours do not
  tell the sets apart, starts at 0 when the lots do not, and is shown as not
  settled then (`level_settled`). Same lines, costs and levers as above, W 1, 3, 10 and 30,
  confirmed on 20 later seeds:

  | p | W | cost | lots | CT h | level with the set above at |
  | --- | --- | --- | --- | --- | --- |
  | 0.1 | 1, 3 | 14 | +606 +/- 32 | -0.6 +/- 2.8 | |
  | 0.1 | 10, 30 | 14 | +454 +/- 24 | -33.9 +/- 3.0 | 4.4 lots an hour (3.6 to 5.2) |
  | 0.03 | 1 | 8 | +326 +/- 30 | -75.5 +/- 6.0 | |
  | 0.03 | 3, 10, 30 | 8 | +295 +/- 21 | -78.6 +/- 6.2 | 9.8, not settled (2.9 or more) |

  At 0.1 there are two sets and one question: is an hour worth more than
  about 4 lots? At 0.03 the sets differ in one lever (LithoTrack_FE_95's
  scrap or Implant_132's repairs) and by 3.1 +/- 4.3 h on the later seeds:
  below about 3 lots an hour the first is clearly better, above that nothing
  is said (on the build's seeds 2.2, up to 6.5: there the lots are unclear).
  The build's seeds also chose the sets, so read the later ones. Three of the eight sets came from another W's
  build. The four W took 78 and 56 min at 4 threads, where a build alone
  took 45 to 61.

  `--objective shipped` (Rust `ImproveOptions.objective`, `Objective`;
  py `objective="shipped"`) ranks the gains and builds the set by lots
  shipped more instead of cycle time saved (each greedy step shows both,
  `GreedyStep.added_shipped`); on a line that does not keep up, as HVLM
  over a year, the lots are the capacity a lever adds. `--release-factor
  F` (every command; `Options.release_factor`, py `release_factor=`)
  loads the line as planned F times as much, to make one that keeps up
  overloaded. HVLM 360 days, the ten types found above, all levers, 10
  seeds, the same prices (19 min):

  | step | lever (cost) | adds lots | adds h | set: lots | set: h |
  | --- | --- | --- | --- | --- | --- |
  | kept | Planar_FE_79 PMs x 0.5 (2) | +345.2 +/- 35.2 | +40.4 | +345.2 | +40.4 |
  | kept | Planar_FE_77 PMs x 0.5 (2) | +521.8 +/- 61.1 | +86.0 | +867.0 | +126.4 |
  | left | the planar tools (10), repairs x 0.5 (2) | -4 to +37 | | | |
  | kept | Dielectric_FE_130 PMs x 0.5 (2) | +52.5 +/- 49.2 | +6.0 | +919.5 | +132.4 |
  | kept | Implant_128 setups x 0.5 (2) | +35.2 +/- 34.0 | +12.3 | +954.7 | +144.7 |
  | kept | Planar_BE_75 repairs x 0.5 (2) | +48.1 +/- 33.5 | +7.9 | +1,002.8 +/- 50.3 | +152.6 +/- 12.9 |
  | left | Implant_90, Implant_128, Dielectric_FE_130 tools (10), others | -22 to +23 | | | |

  Five halvings for 10 ship 1,003 lots more; `keep-up --base` with them
  finds 0.956 on the same seeds and window: by cycle time the build
  buys tools that shorten queues; by lots it buys the planar PMs that
  set the line's capacity, and stops there.

  Checked over 540 days on seeds not used before (5-14), window from day
  270 (`--horizon-h 12960 --from-h 6480 --seed 5 --seeds 10`); shipped
  at the full plan, where every line is overloaded, is its capacity,
  paired by seed:

  | line | cost | keeps up with | shipped / released at 1.0 | lots against as given |
  | --- | --- | --- | --- | --- |
  | as given | 0 | 0.894 | 88.2 % | |
  | five halvings (by lots) | 10 | 0.944 | 96.7 % | +1,310 +/- 94 |
  | priced 360-day set | 42 | 0.944 | 96.3 % | +1,258 +/- 66 |
  | both sets | 74 | 0.963 | 97.3 % | +1,410 +/- 51 |

  The five halvings match the priced set (+53 +/- 65 lots) at a quarter
  of its cost; both sets together ship 99 +/- 80 lots more than they do
  (0.6 % of the plan) for 64 more. The 90-day windows were too kind to
  three of the lines (0.919, 0.950 and 0.956 there). With the five
  halvings at 0.956 the WIP goes 2,127, 2,287, 2,331, 2,373, 2,383 at
  days 180 to 540: the last 90 days add 10 +/- 74 lots, but from day 270
  on it ships 99.35 +/- 0.35 % of what is released, so it still grows a
  little.

  Even there the intervals are +/- 0.2 to 0.5 %, as wide as the slack, so
  the factors near the limit are not settled. Clear at 95 % on these 10
  seeds:

  | line | clearly keeps up with | found | clearly does not with |
  | --- | --- | --- | --- |
  | as given | 0.850 | 0.894 | 0.950 |
  | five halvings | 0.925 | 0.944 | 1.000 |
  | priced 360-day set | 0.9375 | 0.944 | 1.000 |
  | both sets | 0.950 | 0.9625 | 0.975 |

  The five halvings again with `--seeds 4 --max-seeds 16`, on two sets of
  seeds:

  | horizon, window | seeds from | clearly keeps up with | found | clearly does not with | min |
  | --- | --- | --- | --- | --- | --- |
  | 540 d, last half | 5 | 0.925 | 0.9375 | 0.950 | 6.4 |
  | 540 d, last half | 100 | 0.900 | 0.919 | 1.000 | 5.5 |
  | 360 d, last half | 5 | 0.9125 | 0.9125 | 0.925 | 2.1 |
  | 360 d, last half | 100 | 0.900 | 0.919 | 0.925 | 3.3 |
  | 360 d, last quarter | 5 | none tried | 0.9125 | 1.000 | 4.0 |

  The factor found moves by 0.02 with the seeds and 0.944 was at the
  high end: about 0.90 to 0.92 is a plan to rely on for this line. The
  last quarter of 360 days settles nothing below the full plan even with
  16 seeds, hence the default of half the horizon; there 360 days agree
  with 540 at about half the time. An interval looked at after every few
  seeds is clear by chance more often than 5 % of the time (0.925 was
  clear on 8 seeds of the first set, not on 16 of the second).
  `--confirm-seeds M` (py `confirm_seeds=`) therefore runs the factor
  found and the one that clearly keeps up once more, on M seeds after the
  search's (`KeptUp.confirmed`, `confirmed_kept`): a fixed number of
  seeds, so chance passes a factor that does not keep up in at most 5 %
  of searches. 360 days, last half, 4 to 16 seeds, 20 to confirm, 2 to 4
  min each:

  | line, seeds from | found | clear in the search | later seeds: shipped / released | confirmed |
  | --- | --- | --- | --- | --- |
  | five halvings, 5 | 0.9125 | 0.9125 | 99.8 +/- 0.3 % | none |
  | five halvings, 100 | 0.919 | 0.900 | 99.5 +/- 0.3, 100.2 +/- 0.3 % | 0.900 |
  | five halvings, 200 | 0.919 | 0.900 | 99.6 +/- 0.4, 100.1 +/- 0.3 % | 0.900 |
  | as given, 5 | 0.894 | 0.894 | 99.9 +/- 0.4 % | 0.894 |

  0.9125, clear on 4 seeds of the search, is not on 20 new ones: 0.90 is
  the plan to rely on. That is hardly more than the line as given, though
  the halvings ship 8 % more at the full plan (9,836 against 9,079 lots
  in the window, first 4 seeds): the line as given falls off sharply above its limit (99.5 %
  at 0.90, 94.7 % at 0.95), the improved one slowly (98.5 % at 0.95). So
  the factor kept up with understates what the levers add; compare lines
  by lots shipped at one plan, and use `keep-up` for the plan to release.
  The capacities compared above
  are paired at the full plan and far from this limit; they stand.

  `wafertwin load-curve SPEC --line NAME=TYPE=LEVER+TYPE=LEVER` (Rust
  `wafertwin_cli::load_curve`, `LoadCurve`; py `_engine.load_curve`,
  `lines={name: levers}`) compares lines at the same release plans: the
  line as given and each `--line` (repeatable) at every `--factors`
  (0.85,0.9,0.95,1) on the wafer starts, on the same `--seeds`, with the
  window of `keep-up`; lots shipped, cycle time and WIP at the end, and
  their differences from the line as given, paired by seed, with the
  window's tool failures and the tool-hours in PMs and under repair;
  `--case NAME=EQUIPMENT.json` repeats every line with other equipment. HVLM 360
  days, last half, 10 fresh seeds (300-309), 7 min:

  | plan | as given: shipped / released | five halvings (10) | priced set (42) | both sets (74) |
  | --- | --- | --- | --- | --- |
  | 0.85 | 100.5 % | 100.4 %, -5 +/- 43 lots | 99.7 %, -66 +/- 44 | 99.8 %, -60 +/- 37 |
  | 0.90 | 99.6 % | 99.9 %, +36 +/- 37 | 99.7 %, +10 +/- 72 | 100.0 %, +37 +/- 51 |
  | 0.95 | 94.9 % | 97.8 %, +284 +/- 70 | 99.2 %, +418 +/- 84 | 99.5 %, +446 +/- 71 |
  | 1.00 | 88.4 % | 95.1 %, +685 +/- 86 | 95.5 %, +734 +/- 75 | 96.6 %, +846 +/- 64 |

  | plan | as given: cycle time h | five halvings saves h | priced set | both sets |
  | --- | --- | --- | --- | --- |
  | 0.85 | 766 | 40 +/- 8 | 76 +/- 9 | 97 +/- 10 |
  | 0.90 | 877 | 63 +/- 14 | 111 +/- 15 | 144 +/- 16 |
  | 0.95 | 1,116 | 153 +/- 13 | 203 +/- 14 | 253 +/- 13 |
  | 1.00 | 1,411 | 242 +/- 17 | 285 +/- 14 | 345 +/- 9 |

  Up to 0.90 every line ships what is released, so the levers buy cycle
  time only (at 0.85 the lines ship fewer lots in the window as they
  carry less WIP into it). Above it they ship more, and what the dearer
  sets add depends on the plan: against the five halvings the priced set
  ships 133 +/- 64 lots more at 0.95 but 49 +/- 84 at 1.00, and is
  50 +/- 15 and 44 +/- 17 h faster. That the two are equal, as measured
  above, holds at the full plan only: weigh sets at the plan the line
  will run.

  Does searching at that plan find a better set? The same ten types,
  prices and seeds with `improve --release-factor 0.95`, by lots (19 min)
  and by cycle time (16 min): both take the PMs of Planar_FE_77 and
  Planar_FE_79 x 0.5 first, as at the full plan. By lots Implant_132 PMs
  x 0.5 follow (cost 6 in all); by cycle time the setups x 0.5 of
  Implant_128, 132 and 91 (10), then a tool for EPI_38 (20) and one for
  Implant_132 (30). `load-curve`, 360 days, last half, 20 fresh seeds
  (400-419), 14 min, against the line as given:

  | set (cost) | lots at 0.95 | hours saved at 0.95 | lots at 1.00 | hours saved at 1.00 |
  | --- | --- | --- | --- | --- |
  | two planar PMs (4) | +310 +/- 39 | 124 +/- 10 | +679 +/- 53 | 221 +/- 8 |
  | 0.95, by lots (6) | +333 +/- 44 | 138 +/- 10 | +694 +/- 54 | 232 +/- 9 |
  | five halvings, found at 1.00 (10) | +330 +/- 41 | 155 +/- 9 | +740 +/- 41 | 252 +/- 10 |
  | 0.95, by cycle time, setups only (10) | +326 +/- 38 | 163 +/- 8 | +701 +/- 55 | 253 +/- 10 |
  | with the EPI_38 tool (20) | +395 +/- 38 | 188 +/- 10 | +752 +/- 46 | 266 +/- 10 |
  | with the Implant_132 tool too (30) | +396 +/- 38 | 193 +/- 9 | +746 +/- 44 | 274 +/- 11 |
  | priced 360-day set (42) | +421 +/- 40 | 202 +/- 9 | +767 +/- 35 | 289 +/- 10 |

  Hardly, for the same money: at 0.95 the set found there is 8 +/- 6 h
  faster than the five halvings and ships as much (-4 +/- 38 lots); at
  1.00 the halvings ship 39 +/- 35 lots more. The two planar PMs (4) are
  most of any set's lots at either plan. What pays next is the EPI_38
  tool: at 0.95 it adds 69 +/- 31 lots and saves 25 +/- 10 h over the
  setups, and the set of 20 ships as much as the priced one within the
  noise (that has +27 +/- 31 lots and is 14 +/- 5 h faster, for 22
  more). The Implant_132 tool adds nothing clear in this half-year window
  (+1 +/- 28 lots, 5 +/- 6 h).

  `--confirm-seeds M` (Rust `ImproveOptions.confirm_seeds`,
  `Improvement.confirmed`: `ConfirmedSet`, `TrimmedSet`; py
  `confirm_seeds=`) checks a greedy set on seeds it was not chosen on: the
  kept levers are stacked again in their order on the M seeds after the
  search's, and a lever is confirmed when what it adds there is clear of 0
  too. When only some are, the set of those alone runs as well, with what
  leaving out the others loses. The set by cycle time at 0.95 again, 10
  seeds to build, 20 to confirm, over the whole year:

  | lever (cost) | build: adds h | later seeds: adds h | later seeds: adds lots |
  | --- | --- | --- | --- |
  | Planar_FE_77 PMs x 0.5 (2) | 39.4 +/- 8.5 | 37.5 +/- 4.4 | +188 +/- 28 |
  | Planar_FE_79 PMs x 0.5 (2) | 37.5 +/- 8.2 | 32.2 +/- 6.2 | +243 +/- 29 |
  | Implant_128 setups x 0.5 (2) | 12.0 +/- 6.6 | 10.9 +/- 4.3 | +34 +/- 22 |
  | Implant_132 setups x 0.5 (2) | 10.3 +/- 4.8 | 7.2 +/- 4.4 | +19 +/- 33 |
  | Implant_91 setups x 0.5 (2) | 8.9 +/- 5.7 | 11.1 +/- 4.0 | +26 +/- 21 |
  | EPI_38 tool (10) | 14.1 +/- 5.3 | 17.9 +/- 4.0 | +77 +/- 27 |
  | Implant_132 tool (10) | 5.9 +/- 4.3 | 6.7 +/- 3.5 | +9 +/- 22 |
  | the set (30) | 128.1 +/- 9.4 | 123.6 +/- 5.2 | +596 +/- 34 |

  All seven hold, the Implant_132 tool too: it saves hours over the year,
  if few for its cost. So do the three levers of the set by lots (the
  last, Implant_132 PMs, with +26 +/- 23 lots). Not confirmed does not
  mean useless: with few seeds the interval is wide, and on the mini fab
  with 3 the lever that adds most is often not confirmed. Use at least as
  many seeds as the build, and read what the trimmed set would lose before
  dropping a lever. `--tune` works on the whole greedy set.

  `--budgets 4,10,20` (Rust `ImproveOptions.budgets`,
  `Improvement.curve`: `BudgetPoint`, `SetGain`; py `budgets=[...]`; needs
  costs) builds a greedy set for each budget too and prints what it gains
  and what it adds to the budget before, on the build's seeds and, with
  `--confirm-seeds`, on later ones. Sets already run are not run again, and
  a budget takes the best set it can pay of all the builds kept (see
  `--price-factors` below). HVLM
  at 0.95 of the plan, as above (one search, 37 min), on the 20 later
  seeds:

  | budget | spent | bought on top | saves h | adds h | per cost | lots | adds lots |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | 2 | 2 | Planar_FE_77 PMs x 0.5 | 37.5 +/- 4.4 | 37.5 +/- 4.4 | 18.8 | +188 | +188 +/- 28 |
  | 4 | 4 | Planar_FE_79 PMs x 0.5 | 69.7 +/- 7.1 | 32.2 +/- 6.2 | 16.1 | +431 | +243 +/- 29 |
  | 6 | 6 | Implant_128 setups x 0.5 | 80.7 +/- 6.0 | 10.9 +/- 4.3 | 5.5 | +465 | +34 +/- 22 |
  | 8 | 8 | Implant_132 setups x 0.5 | 87.9 +/- 6.9 | 7.2 +/- 4.4 | 3.6 | +484 | +19 +/- 33 |
  | 10 | 10 | Implant_91 setups x 0.5 | 99.0 +/- 7.6 | 11.1 +/- 4.0 | 5.6 | +510 | +26 +/- 21 |
  | 20 | 20 | EPI_38 tool | 116.9 +/- 6.3 | 17.9 +/- 4.0 | 1.8 | +587 | +77 +/- 27 |
  | 30 | 30 | Implant_132 tool | 123.6 +/- 5.2 | 6.7 +/- 3.5 | 0.7 | +596 | +9 +/- 22 |
  | 42 | 30 | nothing clear left | 123.6 +/- 5.2 | 0 | | +596 | 0 |

  Two bends: after the planar PMs (4) an hour costs about four times as
  much, after the EPI_38 tool (20) more than twice as much again and no
  lots clear of 0 come with it. The sets are greedy, not the best possible
  for each budget, and the prices are made up: the bends move with them.

  How deep to cut: several factors of one lever (`--levers
  pm:0.75,pm:0.5,pm:0.25`) are depths of the same cut in the greedy build
  (before, they were pulled on top of each other: x 0.5 and x 0.25 gave x
  0.125). A type gets one of them; a deeper one takes the place and the
  cost of the shallower (`GreedyStep.replaces`), is tried by what it gains
  more per cost more (gains alone), and stays when that is clear. One
  that gains no more alone than the depth held is not tried. The same
  line, plan and seeds (10 to build, 20 to confirm), PMs and setups x 0.75
  for 1, x 0.5 for 2, x 0.25 for 4, a tool for 10, the two planar types,
  the implanters and EPI_38 (52 min), on the 20 later seeds:

  | budget | spent | change to the set | saves h | adds h | lots | halvings only, same money |
  | --- | --- | --- | --- | --- | --- | --- |
  | 1 | 1 | Planar_FE_77 PMs x 0.75 | 30.7 +/- 4.0 | 30.7 +/- 4.0 | +173 | - |
  | 2 | 2 | Planar_FE_79 PMs x 0.75 | 56.2 +/- 5.2 | 25.5 +/- 3.9 | +374 | 37.5 h, +188 |
  | 4 | 4 | both x 0.5 | 69.7 +/- 7.1 | 13.5 +/- 4.5 | +431 | the same set |
  | 10 | 10 | the implanters' setups x 0.5 | 99.0 +/- 7.6 | 29.3 | +510 | the same set |
  | 14 | 14 | Implant_132 PMs x 0.25 | 108.2 +/- 8.5 | 9.3 +/- 4.3 | +543 | - |
  | 20 | 18 | EPI_38 and Planar_FE_79 PMs, Implant_128 setups x 0.25, without Implant_132 PMs | 121.8 +/- 6.4 | 13.5 +/- 4.4 | +599 | 116.9 h, +587 (EPI_38 tool) |
  | 30 | 26 | Implant_132 and 91 PMs, Implant_91 setups x 0.25, Planar_FE_79 PMs back to x 0.5 | 134.5 +/- 6.5 | 12.7 +/- 2.9 | +654 | 123.6 h, +596 (two tools, 30) |

  The first quarter off the planar PMs is worth most of the halving: 56
  of its 70 h for half the money. Past x 0.5 they are no lever any more:
  on the line with both halved, halving them again saves 1.3 +/- 5.1 h
  and adds 23 +/- 27 lots (20 seeds). The money goes elsewhere: PMs x 0.25
  on Implant_132, Implant_91 and EPI_38 pay, though the first search had
  halved PMs among its levers and took none of them there. So the set of
  26 needs no tool and saves about 11 h and 58 lots more than the one of
  30 with two (means on the same seeds). EPI_38 is a single tool: its PMs
  x 0.25 add 13.5 +/- 4.5 h and 67 +/- 29 lots for 4, and its second tool
  after them only 3.9 +/- 2.8 h for 10. Of the 13 steps of the build
  without a budget 10 are confirmed; the step of Planar_FE_79 from x 0.75
  to x 0.5 is not (2.2 +/- 5.0 h). The prices are made up, and whether a PM
  can be cut to a quarter is not for the simulator to say.

  `--price-factors 0.5,2` (Rust `ImproveOptions.price_factors`,
  `Improvement.prices`: `PriceCase`, `price_shares`; py
  `price_factors=[...]`; needs budgets) builds the budgets' sets again with
  the costs of one kind of lever (tools, setups, repairs, PMs) times each
  factor, one kind at a time, on the build's seeds, and counts under how
  many of the prices a lever is bought: what hangs on made-up prices. The
  study above with tools, setups and PMs at half and double (7 prices, 10
  seeds, 64 min with the confirming runs), bought under how many of 7, at
  any depth:

  | lever | budget 2 | 4 | 10 | 20 | 30 |
  | --- | --- | --- | --- | --- | --- |
  | Planar_FE_77 PMs | 7 | 7 | 7 | 7 | 7 |
  | Planar_FE_79 PMs | 6 | 7 | 7 | 7 | 7 |
  | Implant_128 setups | 0 | 2 | 7 | 7 | 7 |
  | Implant_132 setups | 0 | 1 | 6 | 7 | 7 |
  | Implant_91 setups | 0 | 0 | 6 | 7 | 7 |
  | EPI_38 PMs / tool | 0 / 0 | 0 / 0 | 0 / 0 | 5 / 0 | 4 / 3 |
  | Implant_132 PMs | 0 | 0 | 2 | 3 | 5 |
  | Implant_91 PMs | 0 | 0 | 0 | 2 | 5 |
  | Implant_128 PMs | 0 | 0 | 0 | 0 | 3 |

  The planar PMs and the implanters' setups are bought at nearly any of
  these prices from a budget of 10 on. EPI_38 gets its PMs cut or a second
  tool, never both: the PMs at 20, at 30 the tool where it is paid for by
  cheaper tools, setups or PMs. No other tool is bought. The implanters'
  PMs come and go with the prices.

  A build alone can end worse for being cheaper: with tools at half price
  the one for 10 buys the Planar_FE_77 tool early and ends at 94.8 h, while
  the set of the given prices, 108.1 h, costs 10 there too. So a budget
  takes the best set it can pay of all that any of the builds, under every
  budget and price, kept on its way (`BudgetPoint.own_build` is false when
  that is not where its own ended); no runs are added. In the study 19 of
  the 49 budgets and prices take another build's set, at the given prices
  one: for 20 the set of 18 above. The more builds, the better the sets, so
  `--price-factors` can better the curve at the given prices too; and the
  best of many is a little lucky, so read `--confirm-seeds`. That set
  keeps its lead there over the one its own build ends at: 121.8 against
  117.9 h and +599 against +569 lots (means on the same 20 seeds), for 2
  less.

  Must the PM time go down, or is it enough to cut PMs up? `split:N:H`
  (Rust `Lever::Split`, not among the default levers) does every PM in N
  parts, each N times as often, for the same PM time per hour or wafer plus
  H hours a part (cooling down, requalifying). A `restoration` is shared
  out over the parts. PMs that renew the tool or are due by drift stay
  whole, and types with process drift are left out: in the simulator any PM
  restarts the drift, so shorter ones would come free. The same line and
  plan, 20 seeds (40 min); planar PMs take 17, 34 and 68 h, the others 13,
  27 and 53:

  | PMs | the two planar types: saves h | lots | all six types: saves h | lots |
  | --- | --- | --- | --- | --- |
  | in 2 parts | 4.1 +/- 4.4 | +15 +/- 21 | 12.9 +/- 4.6 | +11 +/- 29 |
  | in 4 parts | 9.1 +/- 4.2 | +21 +/- 26 | 23.8 +/- 3.9 | +41 +/- 30 |
  | in 4 parts, 1 h more each | -70.0 +/- 5.0 | -460 +/- 26 | -64.8 +/- 4.9 | -459 +/- 32 |
  | x 0.75 | 56.5 +/- 6.2 | +379 +/- 42 | 76.1 +/- 5.6 | +450 +/- 30 |
  | x 0.5 | 72.4 +/- 6.1 | +438 +/- 35 | 102.5 +/- 5.2 | +545 +/- 36 |

  The time has to go down. Splitting saves waiting, not capacity, and the
  planar types are short of capacity: four parts give them a sixth of what
  a quarter off does, and one hour more a part (about 17 % more PM time)
  costs more than the quarter gains. Only on EPI_38, a single tool that
  lots wait for while it is down, are four parts as good as halving the
  PMs, 6.4 +/- 3.4 against 5.5 +/- 3.4 h, and with the hour more still 6.7
  +/- 2.8 h. The other way round, what each planar PM spends on stopping
  and requalifying is worth finding: there fewer, longer PMs would pay.

  Would they? `merge:W:H` (Rust `Lever::Merge`; in a spec
  `EquipmentType.pm_merge`, schema 0.54.0, off without it) does a tool's
  PMs together: when one starts, the other plans that are due join it, and
  so do plans no longer than it within the share W of their interval of
  falling due. The stop takes the longest in full and each other one H
  hours less than alone. A plan done early counts its next interval from
  then. The same line and plan, 20 seeds, differences from PMs apart
  (hours saved, lots more); all types: the 105 with more than one plan:

  | W, H | the two planar types: saves h | lots | all types: saves h | lots |
  | --- | --- | --- | --- | --- |
  | 0, 2 h | 2.5 +/- 2.5 | +22 +/- 22 | 5.2 +/- 2.9 | +34 +/- 22 |
  | 0.25, 0 h | -2.7 +/- 2.6 | -9 +/- 19 | -11.7 +/- 4.6 | -37 +/- 22 |
  | 0.25, 2 h | 1.7 +/- 2.6 | +13 +/- 18 | 0.0 +/- 3.3 | -2 +/- 23 |
  | 0.25, 4 h | 4.5 +/- 3.4 | +39 +/- 16 | | |
  | 0.5, 2 h | -9.3 +/- 4.4 | -45 +/- 26 | | |
  | 0.25, all of it | 36.5 +/- 4.2 | +252 +/- 31 | 75.9 +/- 4.2 | +377 +/- 34 |

  Hardly, for a few hours saved a stop: a weekly PM meets a monthly or
  quarterly one only every few weeks, and doing it early wears its interval
  down, so a wide window eats what it saves. It pays when the long PM
  covers the short one's work ("all of it": H above the short PM's
  length): then the weekly PM next to a longer one is simply left out. So the
  question to ask of a PM plan is what the monthly PM repeats of the weekly
  one, not how to line them up. The workbooks do not say; the import takes
  the plans as separate work.

  Which plan repeats which is said plan by plan: `covers` in a PM plan
  (schema 0.55.0) names the type's plans whose work it includes, and what
  those cover comes with them. A covered plan starts its interval again
  with the PM that covers it, however early that is, and one due at the
  same time is left out; the longer PM's own duration and restoration stand
  for the stop. The capacity plan still counts the PMs as if apart, so the
  tool counts stay. The lever `cover` (Rust `Lever::Cover`) lets every PM of
  a type cover its shorter ones; `split` leaves a plan that covers others
  whole. The same line and plan, 20 seeds, differences from PMs that cover
  nothing (WK, MN, QT: the weekly, monthly and quarterly plan):

  | covers | the two planar types: saves h | lots | all types: saves h | lots |
  | --- | --- | --- | --- | --- |
  | MN: WK | 13.6 +/- 2.8 | +92 +/- 24 | 32.5 +/- 4.9 | +148 +/- 30 |
  | QT: MN | 26.0 +/- 3.9 | +190 +/- 31 | 50.1 +/- 4.6 | +289 +/- 33 |
  | both | 37.9 +/- 5.5 | +285 +/- 41 | 84.6 +/- 5.0 | +449 +/- 29 |

  The quarterly plan is the one to ask about first: it stands in for a
  monthly PM of half its length every time, while a monthly one only pushes
  the weekly ones back by the part of a week since the last. `pm_merge` adds
  nothing to "both": no shorter plan is left to join. The gains hold only if
  the longer PM really does the shorter one's work; the workbooks do not say
  so, and the import sets no `covers`.

  A weekly PM due days before the monthly one that covers it is still done,
  and its work again days later. `grace` in a PM plan (schema 0.56.0; from 0, the default, to
  below 1) is the share of its interval it may run over to wait: when it
  falls due and a covering plan, counted the same way (hours or wafers),
  falls due within that, it is left to it. The limit holds: if the covering
  PM is itself put off for a longer one beyond it, the plan falls due then.
  The lever `cover:G` sets the grace of all covered plans. With both covers
  above, 20 seeds:

  | grace | the two planar types: saves h | lots | all types: saves h | lots | all types, more than without grace: h |
  | --- | --- | --- | --- | --- | --- |
  | 0 | 37.9 +/- 5.5 | +285 +/- 41 | 84.6 +/- 5.0 | +449 +/- 29 | |
  | 0.1 | 37.9 +/- 5.5 | +285 +/- 41 | 88.3 +/- 5.2 | +458 +/- 32 | 3.7 +/- 2.9 |
  | 0.2 | 38.4 +/- 5.0 | +285 +/- 36 | 90.7 +/- 6.2 | +462 +/- 37 | 6.1 +/- 3.4 |
  | 0.3 | 51.5 +/- 6.2 | +363 +/- 38 | 119.5 +/- 5.9 | +603 +/- 28 | 34.9 +/- 5.0 |
  | 0.5 | 57.2 +/- 6.3 | +396 +/- 43 | 152.5 +/- 6.6 | +768 +/- 28 | 67.9 +/- 5.1 |

  It is a threshold, not a slope: a month is 4.3 to 4.4 weeks here, so the
  last weekly PM falls due 0.29 to 0.40 of its interval before the monthly
  one. A grace of 0.3 reaches that on 24 of the 82 types with both plans,
  0.4 on all; 0.1 or 0.2, on none. A monthly interval of exactly four weeks
  would need no grace, but does the monthly PM more often. What running over costs is not in these
  numbers: these PMs prevent nothing in the simulator (they restore the
  tool only where `restoration` or `drift` says so), so they are the most a
  grace can gain.

  What is left when the PMs do prevent failures: every type's failures made
  Weibull with shape k, every PM taking the share r off the tool's age, no
  drift, both covers on all types, 20 seeds. In the first five lines the
  MTBF is scaled (one factor for all) so that the PMs as given leave the
  51,600 failures a year of the workbook; in the others it is not, and the
  PMs prevent more. Against the same covers without grace:

  | k, r | failures a year as given | grace 0.3: saves h | lots | more failures | grace 0.5: saves h | lots | more failures | PM hours saved that go into repairs (0.5) |
  | --- | --- | --- | --- | --- | --- | --- | --- | --- |
  | exponential, 0 | 51,642 | 33.6 +/- 4.0 | +154 | +10 | 67.6 +/- 4.9 | +333 | +20 | 0 % |
  | 2, 0.5 | 51,415 | 33.7 +/- 6.7 | +132 | +883 | 64.0 +/- 7.2 | +305 | +1,911 | 13 % |
  | 2, 1 | 51,398 | 29.4 +/- 5.4 | +137 | +1,341 | 52.9 +/- 5.5 | +279 | +3,217 | 21 % |
  | 3, 1 | 51,135 | 22.9 +/- 6.3 | +134 | +1,554 | 51.0 +/- 6.5 | +261 | +3,811 | 25 % |
  | 5, 1 | 51,540 | 23.8 +/- 4.3 | +119 | +1,583 | 46.3 +/- 3.8 | +258 | +4,068 | 25 % |
  | 3, 1, MTBF as new 168 h | 25,469 | 21.2 +/- 4.1 | +74 | +1,406 | 33.8 +/- 5.1 | +137 | +3,441 | 22 % |
  | 3, 1, MTBF as new 336 h | 6,006 | 13.6 +/- 2.6 | +69 | +403 | 28.7 +/- 4.1 | +112 | +1,028 | 6 % |
  | the same, repairs x 3 | 5,990 | 13.9 +/- 7.0 | +54 | +412 | 27.9 +/- 9.3 | +103 | +1,005 | 18 % |
  | 5, 1, repairs x 3 | 51,386 | -6.2 +/- 18.7 | -8 | +1,447 | 1.5 +/- 20.1 | +78 | +3,754 | 68 % |

  So with strong wear-out 68 to 75 % of the gain is left at the
  workbook's failure rate, and less where the PMs prevent more (the line
  also has less to gain there: 818 h cycle time as given at 336 h, not 985).
  It is gone, within a wide interval, when a repair takes three times as
  long, on a line which that overloads (1,524 h). The reason is the length
  of the stops: a weekly PM takes longer than most repairs here, so at k 3
  each further failure comes with 26 h of PM saved and costs 6 h of repair.
  These lines charge a failure its repair and nothing else. Covering
  without grace saves 75 to 88 h in every line but the last (9.9 +/- 16.6).

  With scrap: `scrap_on_failure` p on every type, the same 20 seeds, lots
  shipped a year (of 19,564 released). Failures are frequent on this line,
  about 2.6 a lot released, so p 0.01 already scraps 2 to 3 % of the lots:

  | k, r | p | shipped / scrapped as given | covers: lots shipped | grace 0.5 on top: lots shipped | lots scrapped | cycle time h |
  | --- | --- | --- | --- | --- | --- | --- |
  | exponential, 0 | 0.01 | 16,527 / 451 | +422 +/- 35 | +277 +/- 25 | +5 +/- 5 | -61.5 +/- 5.0 |
  | exponential, 0 | 0.03 | 16,006 / 1,310 | +327 +/- 37 | +144 +/- 30 | +9 +/- 8 | -45.6 +/- 4.9 |
  | exponential, 0 | 0.1 | 13,945 / 4,075 | +94 +/- 16 | +34 +/- 16 | +12 +/- 18 | -22.8 +/- 2.4 |
  | 3, 1 | 0.01 | 16,540 / 533 | +412 +/- 31 | +163 +/- 33 | +27 +/- 6 | -43.1 +/- 6.8 |
  | 3, 1 | 0.03 | 15,932 / 1,545 | +252 +/- 28 | +13 +/- 24 | +68 +/- 10 | -30.4 +/- 3.4 |
  | 3, 1 | 0.1 | 13,341 / 4,792 | -45 +/- 25 | -169 +/- 23 | +207 +/- 23 | -13.6 +/- 2.4 |

  So with wear-out the grace gains no lots at p 0.03 and loses them at 0.1,
  where covering alone loses some too. Two effects: the later PMs scrap
  more lots, and a line that loses lots has more tool time to spare, so
  PM hours saved are worth less (the exponential lines). The cycle time
  falls in every line all the same, as a lot scrapped is a lot fewer to
  wait for: with scrap, compare lines by lots shipped (`improve`,
  `load-curve`; `--objective shipped-first` for the PM searches), not by
  cycle time alone.

  Tried first and not kept: any plan in the window joins, longer ones too.
  A weekly PM then pulls a monthly one (34 h) or a quarterly one (68 h)
  forward, and the tool spends more time in PMs (one Planar_FE_77 tool by
  its counters, W 0.25, H 2: 6.35 h per 1,000 wafers against 6.07 apart and
  6.03 with the rule kept): the planar types lost 42.2 +/- 5.1 h and 159
  lots at 0.25 and 2 h, all types 78.0 +/- 5.7 h and 289 lots.

  Can a finished set be bettered lever by lever? The greedy build takes
  back nothing but a shallower cut of the same lever. `--refine N` (Rust
  `ImproveOptions.refine`, `Improvement.refined`; needs `--greedy`) makes up
  to N changes to the set. First what saves cost: a lever out, or a
  shallower cut for it, when the set is not clearly worse without, neither
  than before nor than when it last gained, so small losses do not add up.
  When nothing more comes out, a lever is added or traded in, within the
  budget and the count of `--greedy`, if that clearly gains; then round
  again. `--tune` tunes the refined set, `--budgets` may choose it. The same
  line and plan, 10 seeds, the six types and the cuts x 0.75, 0.5, 0.25 for
  1, 2, 4, a tool for 10; hours saved and lots, on 20 later seeds:

  | budget | greedy set: cost | saves h | lots | refined set: cost | saves h | lots | refined less greedy, h |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | 10 | 10 | 99.0 | +510 | 9 | 95.0 | +502 | -3.9 +/- 3.5 |
  | 20 | 20 | 117.9 | +569 | 20 | 125.3 | +617 | +7.4 +/- 5.2 |
  | 30 | 26 | 134.5 | +654 | 26 | the same | | |

  At one budget of three. At 20 the build had spent its last 4 on a deeper
  cut of Implant_128's setups; the refining takes Implant_91's PM cut out
  again and buys EPI_38's for the 4 it frees: +7.4 h and +48 +/- 22 lots.
  That is also 3.5 h more than the set of 18 the pool of builds found above
  (means on the same seeds), for 2 more. At 30 no change passes. At 10 it is
  a poor saver: Planar_FE_79's PMs back to x 0.75 were not clearly worse on
  10 seeds (-5.0 +/- 5.8 h), on 20 later ones they are. "Not clearly worse"
  is no proof of "as good". A refining with its later seeds took
  about half an hour a budget, build included (20 threads).

  `--refine-seeds K` (Rust `ImproveOptions.refine_seeds`,
  `RefineStep.checked`) therefore runs a change that only saves cost on K
  seeds before making it: the build's, then new ones after the
  `--confirm-seeds`, which stay unseen. It is dropped when the set is clearly
  worse on those. Changes that must clearly gain are not checked again. The
  same builds with K 30, on the same 20 later seeds:

  | budget | saver found on 10 seeds | on 30 seeds, h | refined set: cost | refined less greedy, h | lots |
  | --- | --- | --- | --- | --- | --- |
  | 10 | Planar_FE_79's PMs back to x 0.75 | -3.6 +/- 3.5 | 10 | the greedy set | |
  | 20 | Implant_91's PM cut out | -7.1 +/- 2.4 | 20 | +10.4 +/- 3.6 | +47 +/- 23 |
  | 30 | none | | 26 | the greedy set | |

  Both savers were losses, so the set of 10 no longer loses its 3.9 h (the
  30 seeds only just show it). At 20 the refining trades Implant_132's PM cut
  for EPI_38's instead, as good as the +7.4 +/- 5.2 h above or better. On this
  line the check leaves no saver at all: what the greedy build kept, it
  needs. Each check costs K less the build's seeds in runs, the first also
  those of the line as given and of the set. Use it whenever the cheaper set
  is meant to be taken; without it nothing changes.

  The searches (`tune`, `tune-pm`, `tune-joint`, `downtime`, `improve`,
  `fit`) run their simulations on as many threads as the machine has;
  `WAFERTWIN_THREADS=N` (Rust `wafertwin_cli::threads`) caps them. Each
  holds its own line: a 360-day HVLM search ran out of memory on 32
  threads with ~20 GB free and ran on 12.
- `wafertwin tune-joint SPEC` (Rust `wafertwin_cli::tune_joint`, Python
  `_engine.tune_joint`) searches the PMs and the release-control limit in
  turn: a round runs the PM search at the limit found so far (none at
  first), then the limit search with those PMs. Every trial must ship on
  average 1 - `--max-loss` of what the spec's PMs ship without control
  (the baseline), so the loss is not spent twice. The comparison is
  paired: the baseline runs on every seed a trial may get (at least
  `--baseline-seeds`), and on each seed a trial may ship `--max-loss` of
  the baseline's mean fewer lots than the baseline on that seed, on
  average over its seeds. `--rounds` (2), a round
  that changes neither ends it; `--confirm-seeds M` runs the baseline,
  the spec's PMs at the limit found ("limit alone") and the best again on
  M later seeds, with paired differences. `--out` writes the tuned types,
  which any run takes with the run option `--equipment FILE` (py
  `equipment=` JSON text): they replace the spec's types of the same ids
  after the capacity plan, so the tool counts stay.

  ```bash
  wafertwin tune-joint hvlm.json --horizon-h 2160 --types Litho_FE_92,Litho_BE_93 \
      --seeds 3 --max-seeds 15 --confirm-seeds 5 --out tuned.json
  wafertwin run hvlm.json --horizon-h 2160 --equipment tuned.json --bottleneck-h 119.2
  ```

  HVLM, 90 days, the exposure case above, workload control; the limit
  search alone on 3 seeds finds 124.5 h (CT 704.0 h, lead time 795.2 h).
  Confirmed on 5 later seeds (paired, against the baseline):

  | search | PMs, limit | baseline shipped | limit alone | joint best |
  | --- | --- | --- | --- | --- |
  | 3 seeds, target on their mean | 8 changes in 2 rounds, 114.2 h | 2,688 | 2,606 (-3.0 %), CT -97.9 +/- 8.8, lead +22.0 +/- 9.1 h | 2,625 (-2.3 %), CT -103.5 +/- 6.1, lead +12.6 +/- 6.3 h |
  | 3 to 15 seeds, target on the 3-seed mean | 4 changes, 119.2 h | 2,652 | 2,629 (-0.9 %), CT -80.6 +/- 11.0, lead +24.5 +/- 10.5 h | 2,651 (-0.0 %), CT -88.5 +/- 11.9, lead +14.4 +/- 11.9 h |
  | 3 seeds, paired (baseline 15) | 8 changes in 2 rounds, 114.2 h | 2,652 | 2,591 (-2.3 %), CT -93.5 +/- 9.2, lead +25.6 +/- 7.6 h | 2,651 (-0.0 %), CT -100.3 +/- 11.0, lead +16.7 +/- 10.2 h |
  | 3 to 15 seeds, paired | 3 changes, 124.5 h | 2,652 | 2,656 (+0.2 %), CT -70.0 +/- 10.1, lead +19.7 +/- 11.2 h | 2,667 (+0.6 %), CT -71.7 +/- 9.4, lead +17.6 +/- 8.1 h |

  The first two rows (0.20.0) took the target from the baseline's own 3
  seeds (2,630 lots); those seeds ship little, so it was lenient, and the
  adaptive search compared up to 15 seeds of a trial with it. Paired,
  a 3-seed search makes the same choice as before (it compares the same
  three seeds) and its confirmation differs only by the later seeds
  used. The paired adaptive search (1,065 runs) finds 119.2 h short by
  4 lots over 15 seeds (2,654 vs 2,658) and keeps 124.5 h, the limit the
  search with the spec's PMs finds. A larger baseline alone does not
  help: an unpaired 15-seed target with 3-seed trials (seeds 0-2 ship
  29 lots under the 15-seed mean) rejected even the spec's PMs. With the
  limit release control still trades lead time for cycle time and WIP;
  at the same limit the tuned PMs ship 11 lots more within noise.

  The rows above ran with every tool's PMs starting together. With the
  PM phases staggered (`--pm-stagger`), 3 to 15 seeds, paired (baseline
  15 seeds), confirmed on 5 later seeds; `--from-plan` starts each
  round's PM search from fitted plans (as `tune-pm --from-plan`, py
  `tune_joint(from_plan=True)`):

  | search | time | PMs, limit | baseline shipped / CT h | limit alone | joint best |
  | --- | --- | --- | --- | --- | --- |
  | 3 to 15 seeds, paired | 26 min | 3 changes, 130.0 h | 3,017 / 717.5 | 3,027, CT -49.0 +/- 7.0, lead +5.3 +/- 3.1 h | 3,031, CT -51.5 +/- 9.0, lead +3.9 +/- 7.4 h |
  | same, `--from-plan` | 12 min | 6 litho types without PMs, 124.5 h | 3,017 / 717.5 | 3,015, CT -58.0 +/- 8.6, lead +9.6 +/- 6.1 h | 3,020, CT -60.0 +/- 7.2, lead +7.9 +/- 7.3 h |

  Staggered, the limit costs little lead time (+4 to +10 h against +18
  to +26 h with the PMs together) and the cycle time gain is smaller
  (-50 to -60 h against -72 to -100 h): part of what the limit cut was
  the queues the PMs falling due together had built. The PM changes add
  2 h of cycle time at most, within noise; the plan's start halves the
  search time.

  `--worths W,..` (Rust `JointTuning.worths`, `JointTuned.worths`, py
  `worths=`) then looks for the PMs and the limit worth most when an hour of
  mean cycle time is worth W lots, for each W: from the best point tried so
  far a PM search by `worth:W` and a search of the limit in turn (a grid of
  halves and doubles, then between the best and its neighbours down to
  `--tolerance`). The runs already made are not repeated, and each W gets the
  best of all points tried, run on every seed of the baseline. The lots lost
  are priced, so `--max-loss` does not bound these. Levels and intervals as
  in `improve --worths`. The other results are the same with and without it.

  HVLM, 180 days, scrap 0.03, release plan x 0.95, staggered, the PMs of
  Planar_FE_77 and 79 (factors 0.5, 2, 3) and the workload limit; 3 seeds,
  baseline on 10, confirmed on 20 later ones (as given 7,152 lots, CT 763.4
  h); 29 min at 6 threads:

  | W | limit | lots | CT h | lead time h | level with the row above at |
  | --- | --- | --- | --- | --- | --- |
  | search itself, max loss 1 % | 141.8 h | +44 | -39.9 | -18.7 | |
  | 1, 3 | 161.5 h | +109 +/- 21 | -29.0 +/- 4.1 | -28.9 +/- 4.1 | |
  | 10 | 114.2 h | -395 +/- 22 | -103.9 +/- 4.1 | +61.8 +/- 5.2 | 6.7 lots an hour (6.3 to 7.2) |
  | 30 | 80.7 h | -1,818 +/- 25 | -173.1 +/- 3.7 | +367.2 +/- 4.8 | 20.6 (20.0 to 21.1) |

  (The levels are between the rows with a W.) Up to about 6 lots an hour the
  limit hardly binds and the gain is the PMs'; above it a tighter limit buys
  cycle time with lots. That cycle time is release to ship: the lots wait
  before the line instead, and the lead time from the planned release grows
  by days (W 10) or two weeks (W 30, a quarter of the output lost). So give W
  the worth of an hour in the line (WIP, risk to a lot), and for an earlier
  delivery count lead time (`--worths-lead`, below). The PMs come out six times
  rarer on Planar_FE_77 and 36 times, in 180 days hardly any, on 79, the
  same for every W: this line loses little by their failures (the longer
  runs below).

  `--worths-lead` (Rust `JointTuning.worths_lead`, py `worths_lead=True`; in
  `improve` too) takes the hours of `--worths` as lead time, from the planned
  release to the shipment, and `--objective worth-lead:W` (Rust
  `Objective::WorthLead`) judges by them wherever `worth:W` does. The two
  differ only under release control. The same case by lead time (20 min):

  | W | limit | lots | CT h | lead time h |
  | --- | --- | --- | --- | --- |
  | 1, 3, 10, 30 | 176.1 h | +109 +/- 24 | -29.1 +/- 4.6 | -29.1 +/- 4.6 |

  One answer for every W: the limit found does not hold a lot back on
  average (lead time and cycle time are the same), and the gain is the PMs',
  that of W 1 by cycle time (-0.3 +/- 21 lots, 0.1 +/- 3.1 h apart). No
  limit here brings the delivery forward, so there is nothing to trade: by
  lead time W need not be known, and release control is for the WIP alone.

  The rarer PMs hold on longer runs. The PM intervals of Planar_FE_77 / 79
  (7 tools) times each pair, no release control, 20 other seeds, against the
  PMs as given (lots; CT h):

  | intervals | 180 days | 360 days | 540 days |
  | --- | --- | --- | --- |
  | x 3 / x 6 | +135 +/- 34; -29.1 | +271 +/- 38; -64.0 | +449 +/- 43; -101.2 |
  | x 6 / x 18 | +152 +/- 31; -31.5 | +292 +/- 35; -70.2 | +483 +/- 41; -108.0 |
  | x 6 / x 36 | +160 +/- 29; -32.0 | +300 +/- 34; -71.8 | +482 +/- 29; -108.0 |
  | no PM | +157 +/- 33; -31.5 | +316 +/- 28; -73.1 | +496 +/- 28; -113.1 |

  Each half year adds 135 to 190 lots, the last no fewer than the first. The
  search was heading for no PM at all, and x 3 / x 6 already has most of it.
  The reason is the spec's numbers: a PM takes 17 to 68 h, a repair 3.4 h on
  average. On one seed over 180 days the 7 tools fail about 270 times
  instead of 152, and are up 96 % of the time instead of 83 %. So it rests
  on how long a repair takes; on 360 days, 10 seeds, with these two types'
  repairs longer:

  | repair, mean h | x 3 / x 6, lots | no PM, lots |
  | --- | --- | --- |
  | 3.4 (as given, 20 seeds) | +271 +/- 38 | +316 +/- 28 |
  | 10 | +739 +/- 84 | +805 +/- 61 |
  | 20 | +1,182 +/- 178 | +1,462 +/- 139 |
  | 40 | +613 +/- 224 | +737 +/- 226 |
  | 67 | -191 +/- 313 | -378 +/- 289 |

  The PMs pay again only when a repair takes somewhere between 40 and 67 h.
  The failure model here (Weibull 3, PMs as good as new, 3 % scrap) is made
  up, and it knows no failure that damages the tool or drifts the product:
  check those before stretching a real PM.
- `wafertwin break-even SPEC [--types A,B [--together]] [--pm-factor F]
  [--objective ..] [--seeds N]` (Rust `wafertwin_cli::break_even`, Python
  `_engine.break_even`) finds that repair time: how long an equipment
  type's repairs must take on average for its PMs to pay. The line runs on
  the same seeds with the PMs as given and without them (or with their
  intervals times F); the repair time doubles from the given one (or
  halves) until the better line changes, then the search narrows it down
  to 10 % (`--tolerance`). The break-even is that of the means; next to it
  stand the longest repair tried at which fewer PMs are clearly better and
  the shortest at which the PMs clearly are (95 %, paired by seed; the
  search steps on outwards, up to 4 times the break-even, until it has
  both). Set a fab's own repair time against that range. A type whose PMs
  prevent nothing in the model (no wear-out, or nothing restored; no drift
  or monitoring) is named without a run. HVLM as above (Weibull 3, PMs as
  good as new, 95 % of the release plan), Planar_FE_77 / 79 with PMs or
  none, by lots shipped, 10 seeds, repairs 3.4 h as given:

  | types | scrap | days | no PM, lots as given | PMs pay from | clearly not up to | clearly from |
  | --- | --- | --- | --- | --- | --- | --- |
  | both together | 3 % | 360 | +315 +/- 39 | 55 h | 27 h | 64 h |
  | both together | 0 | 180 | +145 +/- 42 | 53 h | 38 h | 108 h |
  | both together | 10 % | 180 | +97 +/- 37 | 58 h | 27 h | 108 h |
  | Planar_FE_77 | 3 % | 180 | +144 +/- 50 | 50 h | 38 h | 108 h |
  | Planar_FE_79 | 3 % | 180 | +62 +/- 51 | 57 h | 27 h | 76 h |

  The first row agrees with the table above (between 40 and 67 h). The
  differences between the rows are far inside their ranges: neither the
  scrap rate nor taking the types apart moves the answer visibly. PMs
  that fall due at once raise it: on a small line with three tools of a
  type (2 h PM every 40 h, a failure every 60 h without) they pay from
  5.9 h of repair when all three stop together, and from 0.8 h with
  `--pm-stagger`, by cycle time: one tool in a PM leaves the lots to the
  others, a failure stops the lot it has.

  `--case NAME=EQUIPMENT.json` (repeatable) makes the same comparison with
  other equipment, at that equipment's own repair times, and says whether the
  answer holds in every case: for what a log leaves open, see
  `--equipment-range` of `wafertwin fit` below.

  Failures that damage the tool (`major_failure`) can turn the answer. The
  same two types over 360 days, 10 seeds, 3 % scrap, lots against the PMs as
  given; the last two rows have about as many major failures without PMs as
  the two above them (41 to 47 a run), but only on tools past 120 h of age:

  | major failures | repair | mean repair without PMs | PMs x 3 / x 6 | no PM |
  | --- | --- | --- | --- | --- |
  | 3 % of failures | 1 week | 8 h | +571 +/- 121 | +588 +/- 162 |
  | 10 % | 1 week | 20 h | +784 +/- 283 | +933 +/- 317 |
  | 10 % | 2 weeks | 37 h | +396 +/- 348 | +423 +/- 486 |
  | 28 % past 120 h | 1 week | 20 h | +241 +/- 368 | +247 +/- 292 |
  | 28 % past 120 h | 2 weeks | 37 h | -861 +/- 715 | -1,080 +/- 615 |

  Damage at random is no more than a longer mean repair, and agrees with the
  break-even above. Damage that comes with wear is what the PMs prevent: the
  gain is gone at a week of repair, and at two weeks the rarer PMs clearly
  lose, at a mean repair well short of the 55 h. So a break-even in mean
  repair hours holds only when long repairs do not come with the tool's age;
  look in the repair log at how long the tool had run before its long ones.
  The numbers are made up here too.

  A log cannot show what happens to tools older than its PMs let them get,
  so a search that stretches or drops PMs relies on a guess there.
  `--max-stretch X` (`tune-pm`, `tune-joint`; Rust `PmTuning.max_stretch`,
  py `max_stretch=`) allows no PM interval by time or wafers longer than X
  times the spec's: longer factors, and 0 (no PMs), are tried at X instead.
  `tune-joint` counts from the spec over all its rounds. What a short
  stretch gives, same line, days and seeds (200-209), lots and cycle time
  against the PMs as given, with the last row of the table above beside it:

  | PM intervals (77 / 79) | no major failures, lots | CT, h | 28 % past 120 h, 2 weeks, lots | major failures more (given: 16.1) |
  | --- | --- | --- | --- | --- |
  | x 1.25 | +194 +/- 44 | -36.2 +/- 11.7 | -370 +/- 464 | +5.4 |
  | x 1.5 | +216 +/- 49 | -42.0 +/- 11.6 | -492 +/- 416 | +8.8 |
  | x 2 | +255 +/- 40 | -59.3 +/- 8.6 | -545 +/- 596 | +12.5 |
  | x 3 / x 6 | +271 +/- 49 | -70.2 +/- 7.9 | -861 +/- 715 | +20.0 |
  | none | +315 +/- 39 | -77.7 +/- 6.2 | -1,080 +/- 615 | +26.2 |

  A quarter longer already gives 62 % of the lots that dropping the PMs
  gives, and on average a third of the loss if the damage is there. It is
  a smaller bet, not a safe one: these tools pass 120 h with the PMs as
  given too, so every stretch adds major failures. After such a step the
  log reaches a little further, and `wafertwin fit` can look at the
  repairs again before the next one.
- The failure model can be read back from events, the simulator's or a
  fab's log: `analytics.fit_failures(events, key_of)` (Rust
  `wafertwin_analytics::fit_failures`) fits, per tool group or whatever
  `key_of` maps the tools to, the Weibull shape and scale and the PM
  restoration by maximum likelihood, with profile-likelihood 95 %
  intervals. A tool's failure clock runs from a repair (age 0), a
  maintenance after a condition alarm (age 0) or a PM (1 - r of the age it
  found) to a failure or the next maintenance; it stands still during
  PMs, back-to-back PMs restore twice. A failure shown at the end of a
  PM (the simulator holds one due during a PM that does not restore) is
  read as due somewhere in it, between the ages at the PM's start and end
  (interval-censored; the scale is then found numerically). `pm_clock="runs"` (Rust
  `fit_failures_with`, `FitOptions.pm_clock = PmClock::Runs`) lets it run
  through PMs, as the simulator's clock does for PMs without restoration.
  `restoration=r` (Rust `FitOptions.restoration`) fixes a known
  restoration instead of fitting it; use it to test for ageing (shape 1).

  ```python
  fits = analytics.fit_failures(events, {p.tool_id: p.tool_group for p in line.placements})
  [(f.key, f.shape, f.shape_ci95, f.restoration, f.restoration_ci95) for f in fits]
  ```

  It gives back what the simulator drew. One type, shape 3, PM every
  48 h, 6 tools, 360 days: restoration 0.5 comes back as 0.47 (0.37 to
  0.62); 24 tools, 6 seeds, mean 0.501 and shape 3.01. On HVLM (90 days,
  litho Weibull 2, all their PMs restoring 0.5, seeds 0-2) the 7 litho
  groups pooled give restoration 0.52 / 0.54 / 0.50 and shape 2.05 /
  2.03 / 1.92; with restoration 1, 1.0 / 0.97 / 1.0 and shape 2.14 / 2.20
  / 1.96 (an estimate at the bound leans a few percent high). Groups with
  few failures give wide intervals: FURNACE on the mini fab (3-24
  failures a year) leaves the restoration anywhere in 0 to 1. Random
  (exponential) failures leave it open too, as they should: a PM changes
  nothing. That is also why their shape interval is too narrow around 1:
  at shape 1 the restoration is not identified, so the profile over it
  fits noise on either side (the likelihood-ratio test is no longer
  chi-square with one degree of freedom). Fix the restoration and the
  interval holds again.

  Read with the clock running, PMs that restore nothing come back as
  such. Shape 3, 8 h PM every 48 h, 6 tools, 360 days: stopped, shape
  3.44 (3.14 to 3.75), scale 81 h for 112, restoration 0.22 (0.13 to
  0.30) that is not there; running, shape 2.98 (2.78 to 3.26), scale 112
  h, restoration 0 (0 to 0.11). Read as failed at the PM's end, 8 h of
  every 32 gave shape 3.78 even with the running clock; read as due in
  the PM, 3.13 (2.79 to 3.61), scale 106 h, and 8 h of every 24 3.00
  (2.77 to 3.27), scale 112 h (stopped: 7.09, 26 h). HVLM's PMs are
  short (litho 6.65 h a week, ~5 %; litho Weibull 2 without restoration,
  seeds 0-2): litho shapes 2.03 / 2.03 / 2.09 stopped, 2.04 / 2.00 / 2.08
  running; the exponential groups' shape interval (30 failures or more,
  3 seeds) holds 1 in

  | clock | restoration | holds 1 | above 1 |
  | --- | --- | --- | --- |
  | stopped | fitted | 204 of 226 (90.3 %) | 15 |
  | stopped | fixed at 0 | 217 (96.0 %) | 5 |
  | running | fitted | 207 (91.6 %) | 10 |
  | running | fixed at 0 (the truth) | 218 (96.5 %) | 3 |

  The misses with a fitted restoration fall on both sides (10 above, 9
  below, running), a too narrow interval rather than a bias. A known
  restoration also gave 40 seeds of 3 exponential tools 0 misses against
  2 fitted (test `a_known_restoration_gives_the_shape_interval_its_coverage`).

  Each fit carries `ageing_p`, the one-sided p-value of wear-out (shape
  above 1) against random failures, from the signed root of the
  likelihood ratio (at shape 1 the restoration drops out, so the null
  needs no restoration). A group ages at the 5 % level when `ageing_p` <
  0.05. On the same runs (running clock):

  | restoration | exponential groups p < 0.05 | p > 0.95 | litho (Weibull 2) p < 0.05 |
  | --- | --- | --- | --- |
  | fitted | 19 of 226 (8.4 %) | 14 | 21 of 21 |
  | fixed at 0 | 12 (5.3 %) | 8 | 21 of 21 |

  Fixed at the truth the test holds its level; litho groups with 21 to
  402 failures all show their ageing (p below 3e-4).

  `plan_pm(fit, mttr_h, pm_h)` turns a fit into a PM interval. It runs
  one tool's failure clock on as the simulator does: PMs every T calendar
  hours, a PM taking its restoration share of the virtual age, a failure
  down `mttr_h` and as good as new after, PMs due meanwhile done once
  right after. The interval of highest availability wins (grid from 0.05
  to 5 scales, then golden section, every interval on the same random
  numbers). Advice: `pm` with `every_h`, `no_gain` (ageing, but no
  interval beats running to failure), `no_ageing` (`ageing_p` >= alpha)
  or `no_fit`. On one test tool (shape 3, mean 100 h, 8 h repairs, 1 h
  renewing PM) it predicts 0.967 / 0.925 with / without PM; the
  simulator gives 0.970 / 0.923.

  HVLM, litho Weibull 2 with weekly, monthly and quarterly PMs restoring
  half (6.65 h the weekly one, repairs 11.8 h): fitted from one 90-day
  run (shape 1.84 to 2.53, restoration 0.47 to 0.73), every litho type
  gets `no_gain`. Simulated over seeds 0-4:

  | PMs | shipped | CT h | litho availability |
  | --- | --- | --- | --- |
  | as given | 2,679.6 | 785.3 | 0.884-0.902 |
  | planned (none) | 2,717.0 | 777.2 | 0.931-0.940 (planned 0.926-0.937) |
  | tune-pm's best (3 seeds, 129 runs) | 2,713.2 | 776.0 | 0.895-0.940 |

  Paired against the given PMs: planned -8.1 +/- 2.4 h, tune-pm -9.3 +/-
  8.4 h. The plan needs one run and a fit; the search needs the
  simulator. A renewing PM would pay: 3 h every 105 h, availability
  0.941 against 0.933 (Litho_FE_92).

  Fitting showed two simulator bugs, fixed: a PM due as another ended
  reset the age to 0 instead of restoring its share again, and a PM
  starting at a repair took its share off the age before the failure and
  let a failure through during it.

  `wafertwin fit EVENTS` does both from an event file, without a spec:
  EVENTS is an `events.parquet`, an `events.jsonl` or a run's output
  folder (a fab's own log in the same form works alike). Per tool group
  (tool id up to its last `-`, or `--key-of MAP.json`) it prints the
  fit, the failures' mean repair hours and the PMs' mean hours
  (`down_times`, a PM from entering state PM to the next state,
  maintenances after condition alarms left out) and the plan made with
  them (`--mttr-h`, `--pm-h` give them for every group; a group without
  PMs gets no plan otherwise); `--pm-clock`, `--restoration`,
  `--plan-restoration`, `--alpha`, `--cycles`, `--seed`, `--no-plan`;
  `--out FIT.json` writes it all (Rust `wafertwin_cli::fit_events`,
  Python `analytics.down_times` next to `fit_failures` and `plan_pm`).
  Keys are fitted and planned in parallel: HVLM 90 days, staggered PMs
  (11.1 M events, 106 groups) 41 -> 12 s, reading 5 s. Against the
  spec it ran from:

  | | groups | shape (mean) | restoration (mean) | p < 0.05 | advice |
  | --- | --- | --- | --- | --- | --- |
  | litho, Weibull 2, r 0.5 | 7 | 2.22 | 0.50 | 7 | no_gain |
  | exponential | 98 | 1.09 | - | 17 | 81 no_ageing, 17 no_gain |

  Repair hours seen over the spec's `mttr_h`: median 1.01 (0.60 to 1.35,
  fewer repairs the wider). With the exponential groups' truth
  (`--pm-clock runs --restoration 0`) 9 of 98 show ageing at 5 %, but
  litho's shape drops to 1.77: one setting does not fit both, as above.

  Each fit also says whether repairs take longer the older the tool failed
  (`FailureFit.repair_age`, `RepairAge`; 8 or more repairs): the mean
  repair hours of the younger and the older half of the failures, by the
  tool's age since it was as good as new (a PM taking the restoration off
  it), and a one-sided p-value from 4,999 random orders of the repair times,
  on the sum of repair hours x rank of the age. Long repairs that come with
  age are damage by wear, which PMs prevent; the PM plans and `break-even`
  take one mean repair time and then undervalue the PMs. HVLM 180 days,
  staggered, seeds 200-207, Planar_FE_77 / 79 (about 46 and 107 failures a
  run) with the major failures of `break-even`'s table above, a week's repair:

  | major failures | younger / older half, h (77; 79) | p < 0.05 |
  | --- | --- | --- |
  | none | 3.3 / 3.5; 3.4 / 3.2 | 0 of 16 |
  | 10 % at random | 18.8 / 23.5; 16.9 / 22.4 | 1 of 16 |
  | 28 % past 120 h | 3.5 / 16.3; 3.4 / 24.3 | 14 of 16 |

  The other 103 groups, whose repairs know no age, come out below 0.05 in
  5.1 % (126 of 2,472), as they should: with many groups some do by chance.
  A p-value that is not small proves nothing with few long repairs, and
  nothing at all about tools older than the oldest failure seen
  (`oldest_h`, here 136 to 206 h): longer PM intervals go past it.

  The same repairs give the simulator's model of them (`FailureFit.repairs`,
  `RepairFit`): lognormal or exponential, of one kind or with a second one
  at least three times as long, chosen by BIC. The second kind are the
  failures that damage the tool: their probability and mean repair with 95 %
  intervals, and the age they start at, where damage at any age is clearly
  less likely (`major`, `MajorFit`). `--spec SPEC --equipment-out EQ.json`
  writes the spec's equipment types failing and repaired as fitted (keys =
  type ids; Python `analytics.apply_fit(equipment, fit)`), for `--equipment`
  of the other commands:

  ```bash
  wafertwin fit log.parquet --key-of types.json --spec fab.json --equipment-out seen.json
  wafertwin break-even fab.json --equipment seen.json --types Planar_FE_77
  ```

  Read back from HVLM logs, seeds 200-207, both planar types (16 fits a
  row), a repair of 2 weeks after a major failure:

  | put in | log | found | probability / repair in their intervals | start age given | 120 h in its interval |
  | --- | --- | --- | --- | --- | --- |
  | none | 180, 360 days | 0, 0 | | | |
  | 10 % at random | 180 days | 15 | 15 / 14 | 0 | |
  | 10 % at random | 360 days | 16 | 14 / 15 | 1 (wrongly) | |
  | 28 % past 120 h | 180 days | 15 | 13 / 12 | 14 | 14 |
  | 28 % past 120 h | 360 days | 16 | 16 / 15 | 16 | 16 |

  In the other 103 groups it found a second kind once in 4,944 fits. The
  start age is the best known (within 10 h over 360 days), the mean repair
  the least: from two to six major failures 180 days gave 58 to 1,111 h
  instead of 336. That decides what the simulator says next. With the types read
  from each 360-day log in place of the true ones, 360 days, seeds 300-309,
  lots of dropping the two types' PMs:

  | put in | true model | from the 8 logs, mean (least to most) | same sign |
  | --- | --- | --- | --- |
  | 10 % at random | +486 +/- 498 | +227 (-224 to +753) | 5 of 8 |
  | 28 % past 120 h | -751 +/- 1,085 | -284 (-1,543 to +254) | 6 of 8 |
  | 28 % past 120 h, 180-day logs | -751 +/- 1,085 | -252 (-2,512 to +547) | 4 of 8 |

  The added major failures come out right (+22 to +31 a run from the 360-day
  logs, +27 true), the lots they cost do not: a handful of long repairs does
  not fix their mean. From half a year two of the eight logs even said
  clearly that dropping the PMs pays. So one log answers whether there is
  damage and from what age, not yet what it costs. Repairs still running at
  the log's end are left out, which misses long ones in a short log.

  So take the decision at both ends of what the log leaves open.
  `--equipment-range` also writes `EQ.low.json` and `EQ.high.json`: major
  failures at the ends of the 95 % interval of their probability times their
  repair hours, the hours they cost per failure (Python `apply_fit(...,
  bound="low")`; the rest stays as fitted). `break-even` and `load-curve`
  take them as cases (`--case NAME=EQ.json`, repeatable; Python `cases=`),
  compare the same lines on each and say whether the answer holds in all of
  them, depends on the case, or is not settled in some:

  ```bash
  wafertwin fit log.parquet --spec fab.json --equipment-out seen.json --equipment-range
  wafertwin break-even fab.json --equipment seen.json --types Planar_FE_77 \
    --case low=seen.low.json --case high=seen.high.json
  ```

  The 24 logs above again, dropping the two types' PMs, 10 seeds each:

  | logs | fitted values alone: clearly right / wrong way / not clear | with both ends: holds / depends / not settled |
  | --- | --- | --- |
  | 10 % at random, 360 days | 2 / 0 / 6 | 0 / 7 / 1 |
  | 28 % past 120 h, 360 days | 1 / 0 / 7 | 0 / 7 / 1 |
  | 28 % past 120 h, 180 days | 2 / 2 / 4 | 0 / 7 / 1 |

  (Right and wrong go by the sign of the true model's mean.) The range takes
  back the two wrong answers, and the five right ones too: no
  single log here carries this decision. More major failures would narrow
  it, slowly. The true model with the interval that n of them per type leave:

  | major failures seen per type | at random: low / high end, lots | past 120 h: low / high end |
  | --- | --- | --- |
  | 30 | +804 +/- 293 / -293 +/- 506 | +82 +/- 711 / -1,708 +/- 945 |
  | 100 | +618 +/- 398 / +5 +/- 550 | -197 +/- 810 / -1,234 +/- 1,080 |
  | 300 | +543 +/- 458 / +404 +/- 507 | -362 +/- 1,032 / -1,085 +/- 1,077 |

  With 100 the means agree in sign; a year of these logs holds 2 to 24. Past
  that the spread between the simulated seeds is what is left, which more
  `--seeds` narrow.

  Where the maintenance crew knows what such a repair takes, give it:
  `--major-mttr-of KEY=H` (repeatable; Rust `FitOptions.major_mttr_h`, Python
  `major_mttr_h={key: hours}`) holds the mean at H hours and reads from the
  log only how often these repairs come and from what age. The probability
  then has an upper bound even when the log holds none of them, and
  `--equipment-range` spans that probability alone. The same 24 logs with
  the true 336 h given, 10 seeds each:

  | logs | fitted values alone: right / wrong way / not clear | both ends: holds / depends / not settled | lots between the ends, before -> now |
  | --- | --- | --- | --- |
  | 10 % at random, 360 days | 3 / 0 / 5 | 0 / 2 / 6 | 1,476 -> 973 |
  | 28 % past 120 h, 360 days | 3 / 0 / 5 | 0 / 0 / 8 | 2,561 -> 1,660 |
  | 28 % past 120 h, 180 days | 1 / 0 / 7 | 0 / 4 / 4 | 2,662 -> 1,761 |

  The range is a third narrower and no fitted model points clearly the wrong
  way any more (two did), but still no single log carries the decision: how
  often such failures come is itself seen too few times (the interval held
  the true probability in 43 of 48 fits). A wrong H goes straight into the
  cost, so give the hours only where they are known.

  More failures come from more logs. `wafertwin fit` takes several, years or
  fabs with the same equipment types, and fits one model per key to the tools
  of all (Rust `FailureLog`, `fit_failures_in`, `fit_logs`; Python
  `fit_failures(events, more_logs=[...])`, also `select_failure_models` and
  `down_times`):

  ```bash
  wafertwin fit 2024.parquet 2025.parquet other-fab.parquet --spec fab.json \
    --major-mttr-of Planar_FE_77=336 --equipment-out seen.json --equipment-range
  ```

  A tool belongs to its log: the same id in two logs is two tools, each new
  at its first event there. A year that carries on where another ended is
  joined to it by `--then` (below). `--key-of` is given once, or once per log when
  the fabs name their tools differently. A Parquet or JSONL file is read event
  by event and only failures, repairs and PMs are kept, so memory no longer
  grows with the log.

  One model for all is wrong where the logs differ, so each key is tested
  (`FailureFit::agreement`): the failures of each log against those the common
  model expects for the ages its tools ran through, and the repair hours of
  the logs against each other. Where a p-value is below `--alpha` the logs are
  listed. With 106 keys about five say so by chance: on pooled HVLM logs of
  one model 6.0 % (failures) and 4.1 % (repairs) did. The first test sees how
  often tools fail, not another shape at the same number of failures.

  The second hardly sees a few long repairs that come for another reason, so
  failures that damage the tool have a test of their own (`majors_p`): the
  likelihood ratio of a probability and start age per log against one of each
  for all, its distribution drawn from the common fit at the ages seen. Logs
  whose tools reach other ages, by other PMs say, do not count as different
  for that (the repair hours then do differ, and their test says so). The
  360-day HVLM logs below in pairs, the two planar types, p below 0.05:

  | pairs of logs | major failures | repair hours |
  | --- | --- | --- |
  | both at random or both by wear | 6 of 112 | 2 of 112 |
  | one of each | 117 of 127 | 31 of 128 |

  With two or four logs of each kind it found every mix (40 of 40). A high
  p-value still does not prove that logs belong together: with a handful of
  major failures only a large difference shows.

  The planar decision again, eight 360-day logs of each kind fitted in twos,
  in fours and all together, 336 h given, 20 seeds each (single logs: 10):

  | logs together | at random: lots between the ends | past 120 h | fitted values alone: right / wrong way / not clear, both kinds |
  | --- | --- | --- | --- |
  | 1 | 973 | 1,660 | 6 / 0 / 10 |
  | 2 | 904 | 1,428 | 5 / 0 / 3 |
  | 4 | 645 | 1,093 | 2 / 0 / 2 |
  | 8 | 494 | 696 | 2 / 0 / 0 |

  With eight logs (207 and 121 major failures) both ends have the sign of the
  true model for the first time, and 80 seeds settle it: dropping the PMs
  ships +722 +/- 130 / +515 +/- 137 / +250 +/- 143 lots (low / fitted / high)
  where damage comes at random, and -301 +/- 220 / -716 +/- 214 /
  -1,155 +/- 227 where it comes with wear. The answer holds in all cases, for
  one pool of each kind. Without the repair hours given, eight logs do not do
  it: the ends still disagree (+658 / -272 and +136 / -937).

  Logs of one fab, year after year, are one log cut in pieces.
  `--then EVENTS` (repeatable; Rust `FailureLog::then`, Python `carry_on=[1]`,
  the numbers of the logs in `more_logs` that carry on the one before) joins
  them again:

  ```bash
  wafertwin fit 2024.parquet --then 2025.parquet other-fab.parquet
  ```

  Its tools keep their age, a repair or a PM under way goes on, and a tool
  that a log does not show had no event in it. One that ends a log broken
  down and is up in the next was repaired at a time not known and starts as
  new. The minutes go on or count from 0 again. A log that overlaps the one
  before, or starts later than a day and three times the longest quiet time in
  the two after its end, is refused. The pieces stay logs of their own in the
  tests above, so a year in which tools failed or were repaired differently
  still shows.

  Joined, the pieces give the fit of the log not cut; as separate logs they do
  not. Ten synthetic tools that fail every five months (Weibull shape 3, no
  PMs), five logs of a year, 300 runs:

  | five years fitted | shape (median, true 3) | 95 % interval holds it | scale / true |
  | --- | --- | --- | --- |
  | as one log, or joined | 3.02 | 288 of 300 | 1.00 |
  | as separate logs | 2.09 | 2 of 300 | 0.89 |

  Joined, the test of the failures between the years flags 15 of 300 (5 %).
  Tools that fail often lose little age at a cut, but long repairs: the 16
  HVLM year logs above, their five planar types (a failure every 106 h) cut into
  months. The shape stays 3.01 in all three fits:

  | | repairs seen | major failures' probability, at random (true 10 %) | past 120 h (true 28 %) |
  | --- | --- | --- | --- |
  | the year, or its months joined | 10,314 | 10.2 % | 28.4 % |
  | months as separate logs | 8,930 | 7.0 % | 16.7 % |

  A repair of two weeks often runs over the end of a month, and the longest
  are the major ones.

  A failure as a tool's first event in a log is left out of the fit since
  then, as its age is not known. It counted as a failure at age 0, which
  drove the shape to its lower bound 0.05: this struck logs that list only
  failures and repairs and begin while the tools run (simulated ones begin
  with every tool's state).

  A fab's first log begins with tools in use, too, and a tool taken as new
  there fails too young. Give the ages where they are known, hours run since
  the last repair where the log begins (`--start-ages AGES.json`, tool id ->
  hours, once or per log; Rust `FailureLog::aged`, Python `start_ages=`).
  `--in-use` (`FailureLog::in_use`, `in_use=True`) says that the other tools'
  ages are not known: what a tool did is then left out up to its first repair,
  or its first PM where the restoration is given as 1, and
  `failures_left_out` counts the failures lost with it. A year of tools
  after three years of use, no PMs, Weibull shape 3, 300 runs:

  | tools, hours between failures | taken as | shape (median) | 95 % interval holds 3 | its width | failures fitted |
  | --- | --- | --- | --- | --- | --- |
  | 10, 3,600 h | new | 2.04 | 100 | 1.32 | 24 |
  | | ages given | 3.10 | 284 | 1.94 | 24 |
  | | in use | 3.18 | 272 | 2.56 | 14 |
  | 40, 3,600 h | new | 1.96 | 0 | 0.63 | 96 |
  | | ages given | 3.01 | 286 | 0.94 | 96 |
  | | in use | 3.06 | 285 | 1.21 | 56 |
  | 10, 500 h | new | 2.80 | 225 | 0.67 | 167 |
  | | ages given | 3.03 | 285 | 0.72 | 167 |
  | | in use | 3.03 | 286 | 0.73 | 157 |

  More tools do not mend it: the interval closes around the wrong shape. The
  price of not knowing the ages is about one failure a tool, which matters
  where a log holds two or three of each; with 14 failures left the interval
  is a little too narrow as well (272 of 300). At shape 1 age does not matter,
  and all three hold it.

  Without either option the tools count as new, and `wafertwin fit` warns when
  they do not look it. Per key it compares the likelihood of one common age at
  the start with that of age 0 (`FailureFit::start_p`, with 8 failures or
  more), and combines the keys by Fisher's method (`Fitted::start_p`, Rust and
  Python `combined_start_p`), as it is the log that begins with tools in use.
  A year's log of one key, 400 runs, `start_p` below 0.05:

  | tools, hours between failures | shape | new tools | after 3 years of use |
  | --- | --- | --- | --- |
  | 10, 3,600 h | 1 | 5 % | 6 % |
  | 10, 3,600 h | 2 | 7 % | 70 % |
  | 10, 3,600 h | 3 | 6 % | 94 % |
  | 40, 3,600 h | 3 | 6 % | 100 % |
  | 10, 500 h | 3 | 6 % | 98 % |
  | 10, 1,500 h, PM each 700 h takes half the age | 3 | 4 % | 63 % |
  | 10, 1,500 h | 0.7 | 6 % | 34 % |

  At shape 1 there is nothing to see and nothing to mend. On 16 HVLM logs, 30
  equipment types each, the keys together warned of none from the first day on
  and of all 16 second halves that open with the state of each tool. The harm
  is small there, as tools fail every 106 h: median shape 2.94 against 3.02
  with `--in-use` (true 3), so a warning says that tools were in use, not how
  much it matters. Logs without an opening state start each tool at its first
  failure or PM and lose nothing.

  A tool also counts as running, and as not failing, until the log ends. One
  that was taken out earlier makes the group look better than it is, and one
  that came later should not count before. `--service SERVICE.json` (`FailureLog::serving`,
  `service=`; `{"ETCH-03": {"from_h": 2000, "to_h": 9000}}`, hours of the
  log, either end may be left out, one file or one per log) gives those times:
  a tool brought in starts as new unless `--start-ages` gives its age. Three
  years of 10 tools, three of them taken out at a random time, 300 runs, median
  fit:

  | hours between failures, shape | | shape | scale / true | 95 % interval holds the shape |
  | --- | --- | --- | --- | --- |
  | 3,600 h, 3 | to the log's end | 1.54 | 1.21 | 0 |
  | | `--service` | 3.07 | 1.00 | 276 |
  | 3,600 h, 1 | to the log's end | 0.89 | 1.13 | 241 |
  | | `--service` | 1.02 | 1.00 | 287 |
  | 500 h, 3 | to the log's end | 1.13 | 1.13 | 0 |
  | | `--service` | 3.02 | 1.00 | 291 |

  Three tools forgotten hide the ageing altogether, so `wafertwin fit` names
  the tools that fell silent (`Fitted::silent`, Rust and Python
  `silent_tools`): up, without an end given, and without any event for a day or
  more, for at least twice their own longest gap, and for longer than chance
  leaves among that many tools (`--alpha`). It is only a notice: whether a
  tool was taken out or stood idle the log cannot say, and the fit stays as it
  is until the times are given. With an event every 12 h it named 2,652 of the
  2,700 tools taken out above and none of the others. No tool was named
  in whole simulated logs (mini fab, 60 days, 10 seeds; a generated fab of 251
  tools, 30 days, 4 seeds), nor in 16 HVLM logs of a year that hold only
  failures, repairs and PMs (23,088 tools). With 1 tool in 20 taken out of those
  at half-time it named 795 of the 1,115 that were up then: a tool with
  few events is missed.

  To give the times, start from `--service-draft DRAFT.json` (`service_draft`,
  `SilentTool::to_h`; Python `{s.tool: (None, s.to_h) for s in silent}`): it
  writes the silent tools as taken out at their last event, with the times
  already given. Delete the tools that only stood idle and give the file back
  to `--service`. The fit that writes the draft does not use it, several logs get a file
  each, and a file that is there is never written over. The last event is late
  enough an end. Same three years, 300 runs, three of 10 tools out, the draft
  given back as it is for those it names:

  | hours between failures, shape | events | named, of 900 | shape: to the log's end | true end | draft | 95 % interval holds the shape: true end | draft |
  | --- | --- | --- | --- | --- | --- | --- | --- |
  | 3,600 h, 3 | each 12 h | 899 | 1.54 | 3.08 | 3.07 | 276 | 276 |
  | 500 h, 3 | each 12 h | 892 | 1.14 | 3.02 | 3.02 | 283 | 283 |
  | 500 h, 3 | failures and repairs only | 895 | 1.13 | 3.01 | 3.01 | 294 | 294 |
  | 500 h, 1 | failures and repairs only | 880 | 0.83 | 1.00 | 1.00 | 278 | 277 |
  | 100 h, 1 | failures and repairs only | 852 | 0.83 | 1.00 | 1.00 | 289 | 289 |

  The scale comes out at most 0.8 % shorter than with the true end. Tools the
  notice misses stay in the fit to the log's end: here they were given their
  true end.

  Tools of one type that do not fail alike hide the ageing as well: the short
  lives are those of the bad tools, the long ones those of the good, which looks
  like failures at random. `FailureFit::tool_spread` gives each tool a failure
  rate of its own around the common one (gamma distributed) and holds the
  p-value of "all alike", how far the rates spread, and the shape of a single
  tool. Apart from that, `wafertwin fit` names the tools that fail more often
  than the others of their key (`Fitted::often`, Rust and Python
  `frequent_failers`: the binomial chance of so many of the key's failures,
  corrected for the number of tools in the whole fab). A year's log, 300 runs,
  median shapes; "holds" counts the 95 % intervals with the true shape in them:

  | tools, hours between failures, shape | that differ | p < 0.05 | shape (holds) | of a single tool (holds) | bad tools named | runs with another named |
  | --- | --- | --- | --- | --- | --- | --- |
  | 10, 900 h, 1 | none | 8 | 1.00 (287) | 1.01 (285) | | 13 |
  | 10, 900 h, 3 | none | 10 | 3.02 (283) | 3.04 (284) | | 20 |
  | 40, 900 h, 3 | none | 10 | 3.02 (286) | 3.03 (288) | | 18 |
  | 10, 3,600 h, 3 | none | 7 | 3.10 (281) | 3.26 (279) | | 19 |
  | 10, 900 h, 1 | one, hazard x 4 | 296 | 0.87 (133) | 1.00 (286) | 300 of 300 | 0 |
  | 10, 900 h, 3 | one, x 4 | 184 | 2.78 (250) | 2.97 (288) | 278 of 300 | 6 |
  | 10, 900 h, 3 | one, x 30 | 300 | 2.01 (0) | 2.91 (283) | 300 of 300 | 1 |
  | 10, 900 h, 3 | two, x 30 | 300 | 1.68 (0) | 2.96 (287) | 600 of 600 | 0 |
  | 40, 900 h, 3 | two, x 10 | 300 | 2.67 (45) | 2.93 (278) | 600 of 600 | 6 |
  | 10, 3,600 h, 3 | one, x 30 | 253 | 2.03 (81) | 2.68 (284) | 300 of 300 | 2 |
  | 10, 900 h, 3 | all, by +/- 50 % | 211 | 2.65 (187) | 2.98 (292) | | |

  At shape 3 a hazard x 30 is a life of a third. On 16 HVLM logs of a year,
  whose tools of a type are alike, none of 16,624 tools was named and 29 of 1,616
  keys had p < 0.05 (1.8 %: the test is on the careful side). A bad tool also
  bends what the PMs seem to restore, so the restoration is fitted again along
  with the spread (`ToolSpread::restoration`), unless it is known. The same
  tools with a PM each 700 h that takes half the age, 300 runs:

  | tools, shape | that differ | restoration: fit, single tool | shape (holds) | of a single tool (holds) | with the fit's restoration |
  | --- | --- | --- | --- | --- | --- |
  | 10, 3 | none | 0.50, 0.49 | 3.04 (279) | 3.06 (279) | 3.06 (276) |
  | 10, 3 | one, hazard x 4 | 0.54, 0.50 | 2.78 (270) | 2.97 (291) | 2.97 (290) |
  | 10, 3 | one, x 30 | 0.74, 0.49 | 1.92 (0) | 2.86 (282) | 2.67 (232) |
  | 40, 3 | two, x 10 | 0.56, 0.49 | 2.63 (87) | 2.89 (278) | 2.90 (282) |
  | 10, 1 | one, x 4 | 0, 0.79 | 0.86 (140) | 0.99 (278) | 0.99 (287) |

  At shape 1 a restoration changes nothing, so any value fits there. The fit
  itself and the PM plan stay those of all tools together, unless `--set-apart`
  (`FitOptions::set_apart`, `FitRun::set_apart`, `set_apart=0.05`) gives each named
  tool a key of its own (`ETCH/ETCH-03`), and fits and plans the others without it,
  until no more are named. One tool says little about what a PM restores, so that
  is taken from the others, whose PM it is. PMs planned from a year's log (shape 3,
  900 h between failures, repair 24 h, PM 2 h that takes half the age, done each
  700 h so far), and how long the tools are then really down, 200 runs, gain
  paired:

  | tools | bad ones | down, one plan | `--set-apart` | gain | best possible | bad tools: one plan, `--set-apart` |
  | --- | --- | --- | --- | --- | --- | --- |
  | 10 | none | 1.602 % | 1.603 % | -0.001 +/- 0.001 | 1.563 % | |
  | 10 | one, hazard x 4 | 1.73 % | 1.72 % | 0.01 +/- 0.03 | 1.65 % | 2.8, 2.6 % |
  | 10 | one, x 30 | 2.12 % | 1.92 % | 0.20 +/- 0.02 | 1.88 % | 6.8, 4.9 % |
  | 10 | two, x 30 | 2.60 % | 2.25 % | 0.35 +/- 0.03 | 2.20 % | 6.7, 4.9 % |
  | 40 | two, x 30 | 1.83 % | 1.73 % | 0.10 +/- 0.00 | 1.72 % | 6.7, 4.8 % |

  The gain is all on the bad tools, whose best PM comes three times as often (68
  against 200 h). The others' plan hardly moves: a shape too low and a
  restoration too high cancel out in it. With a restoration of its own the bad
  tool got no PM in 37 of 209 cases, now in 3. A plan mends nothing, though: a
  tool with a third of the life wants its cause found. `--equipment-out` writes
  the others' model for the type and, from one log, a model of its own for each
  tool set apart (`tools`, above); Python `analytics.apply_fit(eq, fit, apart=..)`.
  `--with-plans` (Rust `planned_equipment`) puts the planned PM intervals into
  both, or takes out the PMs by time where none pays, and the file then goes
  into the line with `--equipment`:

  ```bash
  wafertwin fit log.parquet --spec fab.json --set-apart --equipment-out seen.json --with-plans
  wafertwin improve fab.json --equipment seen.json --levers alike --pm-stagger
  ```

  What the plans are worth in the line: a generated fab (158 tools, 12 layers;
  shape 3, 900 h between failures, repair 24 h, PM 2 h every 700 h that takes
  half the age), one tool in six groups of five with a third of the life. PMs
  planned from a year's log, then run for 360 days in the true line; hours of
  cycle time against the PMs as given (86.4 h), means over 6 logs with 8 seeds
  each:

  | PMs | one plan per type | `--set-apart` | difference |
  | --- | --- | --- | --- |
  | staggered (`--pm-stagger`) | -3.35 +/- 0.42 | -3.74 +/- 0.46 | -0.39 +/- 0.17 |
  | all groups' PMs at once as given, each group's at its own times as planned | +1.96 | +1.10 | -0.86 |

  Mending the six tools (`alike`) is worth 1.1 h. The plans cut the
  hours down (repairs and PMs) by a quarter either way. The second row is no
  fair comparison, though: with one interval for all groups, as given, the whole line stops
  at the same hour, no work piles up anywhere, and the PMs cost little; an interval of its
  own for each group ends that. The same PMs in all groups, without `--pm-stagger` (8 seeds):

  | every | all groups at once | each group at its own time | difference |
  | --- | --- | --- | --- |
  | 175 h | 82.8 h | 90.3 h | +7.5 +/- 0.2 |
  | 350 h | 84.3 | 88.5 | +4.2 +/- 0.3 |
  | 700 h | 86.5 | 88.9 | +2.4 +/- 0.4 |
  | 1,400 h | 88.2 | 89.5 | +1.3 +/- 0.7 |

  So either stagger the PMs within each group, or stop the whole line at once; the
  worst is a group at a time. `--plan-group`, below, plans for the first and the last.

  `Scenario.pm_window_h` (schema 0.60.0; CLI `--pm-window H`, py `pm_window_h=`) stops
  the line for PMs every H hours, whatever the groups' intervals: a PM by hours or wafers starts
  at the stop nearest to when it falls due (by the wafers of the last H hours), as soon as
  its tool has finished its job. The mean interval stays the plan's, unless it is shorter than H:
  then the PM comes once a stop. `grace` has no effect then; PMs on drift still come when due. With
  `--pm-stagger` a share of each group's tools stops each time. Two lines, hours of
  cycle time and the difference from no stops, paired (the fab above with the plans made for
  a tool and for the group, each group at its own times, 360 days, 6 logs x 8 seeds; HVLM with PMs as given,
  180 days, 95 % of the release plan, 5 seeds):

  | stops | fab, for a tool | fab, for the group | HVLM | HVLM, `--pm-stagger` |
  | --- | --- | --- | --- | --- |
  | none | 88.5 | 87.9 | 1,181 | 924 |
  | 24 h | -1.2 +/- 0.2 | -0.3 +/- 0.2 | -10 +/- 13 | -5 +/- 9 |
  | 84 h | -3.7 +/- 0.2 | -1.2 +/- 0.3 | -70 +/- 18 | -7 +/- 26 |
  | 168 h | -4.8 +/- 0.3 | -1.9 +/- 0.4 | -149 +/- 23 | -20 +/- 27 |
  | staggered instead | -5.5 | -5.8 | -257 | |

  (For the group, staggered has the plans made for that, with three times the PM hours.)
  A week's stop wins back most of what the PMs of the plans for a tool cost by coming at odd times, and over half in HVLM, where
  the PMs take 7 to 68 h: the groups with the long ones hold up the others. Staggering is better
  on both lines; weekly stops on top of it gain 61 +/- 31 lots there, no clear hours. Stops further apart look better
  still in HVLM (336 h: 932 h, 672 h: 821 h; staggered 830 and 788 h), but there the
  weekly PMs come less often, a quarter to over a third fewer PM hours, which in this
  spec cost nothing: SMT2020's PMs prevent no failures.

  Only the short PMs at the stops, the long ones staggered, was tried and not built: it
  is worse than staggering all. HVLM, 180 days, 95 % of the plan, 5 seeds paired, every PM
  interval turned into hours and rounded to weeks, so that all rows do the same PMs (within
  1 %, but for the last one):

  | PMs at weekly stops | share of the PM hours | cycle time, h | against all staggered | lots |
  | --- | --- | --- | --- | --- |
  | none | 0 | 868 | | 4,505 |
  | up to 7 h | 11 % | 894 | +25.6 +/- 4.0 | -4 +/- 22 |
  | up to 9 h | 37 % | 900 | +32.0 +/- 4.5 | +4 +/- 43 |
  | up to 14 h | 57 % | 924 | +55.3 +/- 9.3 | -3 +/- 22 |
  | up to 20 h | 73 % | 926 | +57.9 +/- 8.1 | -14 +/- 22 |
  | all (up to 68 h) | 100 % | 1,072 | +204 +/- 15 | -946 +/- 75 |

  The long PMs cost most at the stops, but the short ones have no place there either:
  a group that does them one tool after another hardly stops at all.

  `plan_pm` looks at one tool's availability. `--plan-group seen|together|staggered`
  plans for the work of all tools of a key instead: the interval with the shortest
  mean wait. Tools down at the same time cost more than one after another, and one
  repair of 24 h more than twelve PMs of 2 h. The log gives what it takes (`down_times`): the
  tools, the share of their time at work (`load`), the hours of a job (`job_h`) and how
  unevenly the jobs come (`variation`: variance over mean of their number in 8 h; 1 at
  random). The tools' failures, repairs (as varied as fitted, major ones
  included) and PMs run side by side, and the mean work waiting follows
  `dw/dt = work - tools up + v / w`, with `v` half the variance of the work coming in an hour:
  a queue's mean where the tools up keep up, a growing pile where they do not. That is added to the
  wait on tools never down. The printed plan shows the wait with and without the PM.
  `seen` takes the PMs as together where the log does (the warning below). A
  tool set apart is still planned alone. Python: `analytics.plan_pm(.., group=PmGroup(..))`.

  One group alone in the simulator (shape 3, 100 h between failures, repair 8 h with CV
  0.5, renewing PM of 2 h, jobs of 0.5 h released at random; 10 seeds); mean wait in hours,
  the estimate in brackets:

  | tools, load | PMs | none | planned for a tool (59 h) | planned for the group | best of 6 intervals tried |
  | --- | --- | --- | --- | --- | --- |
  | 1, 0.50 | | 1.09 (1.19) | 0.58 | 33 h: 0.51 (0.57) | 30 h: 0.50 |
  | 1, 0.75 | | 2.66 (2.70) | 1.55 | 37 h: 1.44 (1.48) | 40 h: 1.42 |
  | 2, 0.75 | spread | 1.22 (1.29) | 0.67 | 39 h: 0.61 (0.66) | 40 h: 0.61 |
  | 2, 0.75 | together | 1.22 (1.29) | 0.76 | 46 h: 0.74 (0.79) | 40 h: 0.74 |
  | 5, 0.50 | spread | 0.08 (0.06) | 0.04 | 56 h: 0.04 (0.04) | 30 h: 0.03 |
  | 5, 0.50 | together | 0.08 (0.06) | 0.10 | none: 0.08 (0.06) | 80 h: 0.10 |
  | 5, 0.75 | spread | 0.39 (0.39) | 0.19 | 46 h: 0.19 (0.20) | 40 h: 0.18 |
  | 5, 0.75 | together | 0.39 (0.39) | 0.33 | 65 h: 0.34 (0.35) | 55 h: 0.34 |

  In the line of the table above, one plan per type, 6 logs with 8 seeds each, cycle time
  against the PMs as given, all at each group's own times where together:

  | PMs | as given | planned for a tool | planned for the group | difference |
  | --- | --- | --- | --- | --- |
  | `--pm-stagger` | 86.4 h | -3.35 +/- 0.42 | -4.28 +/- 0.24 | -0.93 +/- 0.39 |
  | a group at a time | 88.9 h | -0.34 +/- 0.31 | -1.04 +/- 0.30 | -0.69 +/- 0.53 |

  Staggered, the group's plans have half as many PM hours again or more, as the others take
  over the work; a group at a time, less than half of them. HVLM's litho (PMs of 6.65 h against repairs
  of 11.8 h, half restored): the same answer, no PM pays, and the same cycle time within noise. What the
  estimate leaves out: each group is planned by itself, its jobs keep coming while it is
  down (not so when the whole line stops), and where batches form or setups change the wait is longer
  than shown. `tune-pm --from-plan --plan-group` (and `tune-joint`) start from these plans,
  together unless `--pm-stagger`.

  `run` and `fit` warn when that happens (Rust `pm_overlaps`, `Summary::pm_overlaps`,
  `Fitted::pm_overlaps`; Python `analytics.pm_overlaps`), naming the groups that lose
  the most tool time together first, and `fit --with-plans` reminds of `--pm-stagger`:

  ```text
  warning: 58 groups do their PMs on many tools at once, which can cost more than one tool after another; --pm-stagger spreads them:
              Planar_FE_77 up to 2 of 2 tools in a PM at once; during one, 63 % of the others are in one too (11 % by chance)
          Dielectric_FE_30 up to 2 of 2 tools in a PM at once; during one, 72 % of the others are in one too (9 % by chance)
  ```

  Per group: while a tool is in a PM, the share of its fellows in one too,
  against the share expected by chance. A group is named when that is a quarter or more, at
  least twice the chance, and as large in fewer than 1 % of 999 draws that shift each
  tool's PMs by a random time. Tools with one PM each at random times: 6 of 400
  groups named. Groups named in the lines above, and in HVLM (90 days, 95 % of the
  plan), two seeds and one:

  | line | together | staggered |
  | --- | --- | --- |
  | generated, PMs as given | 30, 30 | 0, 0 |
  | generated, PMs planned | 28, 26 | 0, 0 |
  | HVLM | 58 | 0 |

  The warning says that PMs come together, not that it costs anything: the
  generated fab's 2 h every 700 h cost about the same either way (86.4 and 86.7 h of
  cycle time), the planned ones 87.5 against 82.8 h, HVLM's 761 against 682 h.

  The searches and comparisons (`tune`, `tune-pm`, `tune-joint`, `improve`,
  `downtime`, `break-even`, `keep-up`, `load-curve`) warn the same way before they
  start, on stderr, from one run of the line given, with the levers of `--base` pulled
  (Rust `line_pm_overlaps`, Python `_engine.line_pm_overlaps`): what they find there may
  not hold once the PMs are spread. `load-curve` also runs each `--line` and `--case`
  once and names the groups it changes whose PMs come together in only one of the two
  lines compared (Rust `curve_pm_overlaps`; in Python ask `line_pm_overlaps` with the
  line's levers as `base`). The levers a search tries are not looked at. HVLM, 90 days, 95 % of the plan, `improve --greedy 4` on six types (a tool
  more; setups, repairs, PMs x 0.5), 6 seeds; hours of cycle time saved by a lever
  alone, and its rank among the 20:

  | lever | PMs together | staggered |
  | --- | --- | --- |
  | Planar_BE_75, PMs x 0.5 | +6.6 +/- 5.2 (1st) | -0.6 +/- 4.3 (18th) |
  | Planar_FE_77, a tool more | +4.1 +/- 4.1 (5th) | +7.4 +/- 2.4 (1st) |
  | Implant_128, setups x 0.5 | +4.3 +/- 5.6 (4th) | +6.0 +/- 2.6 (2nd) |

  The greedy build kept the first alone with the PMs together, and staggered
  the other two and Implant_128's PMs x 0.5. Both sets on 12 later seeds:

  | set | PMs together: h saved | lots | staggered: h saved | lots |
  | --- | --- | --- | --- | --- |
  | found together (1 lever) | +4.0 +/- 1.9 | +14 +/- 13 | +1.9 +/- 1.6 | +3 +/- 8 |
  | found staggered (3 levers) | +8.3 +/- 3.9 | +16 +/- 20 | +17.2 +/- 3.6 | +51 +/- 11 |

  Spreading the PMs alone saves 72 h there (762 to 690 h), more than either set.

  `--select` (Rust `select_failure_models`, Python
  `analytics.select_failure_models`) chooses per group by AIC among four
  readings of its PMs: the clock stopping or running through them, each
  with a fitted restoration or with 0. They are likelihoods of the same
  observations: surviving a PM costs nothing with the clock stopped, and
  a failure due during a PM (shown at its end, `failures_in_pm`) cannot
  happen with it stopped, so such a group gets no stopped reading. On
  HVLM litho no failure falls in a PM (they restore, so the clock
  stops); the exponential groups' non-restoring PMs hold 5-8 % of their
  failures. Without that rule the stopped clock won everywhere, by the
  PM hours it does not pay for. HVLM 90 days, staggered, seeds 0-2:

  | | groups | chosen | p < 0.05 | shape interval holds the truth | shape (mean) |
  | --- | --- | --- | --- | --- | --- |
  | exponential, as default | 294 | (stops, fitted) | 39 (13.3 %) | 257 (87.4 %) | 1.06 |
  | exponential, `--select` | 294 | runs 0: 258, runs fitted: 13, stops 0: 18, stops fitted: 5 | 27 (9.2 %) | 267 (90.8 %) | 1.03 |
  | litho, as default | 21 | (stops, fitted) | 21 | 19 | 2.18 |
  | litho, `--select` | 21 | stops fitted: 15, stops 0: 6 | 20 | 17 | 2.13 |

  The choice brings the exponential groups nearer their level; on small
  litho groups the one parameter less sometimes wins over a restoration
  of 0.5 (mean 0.38 counting those). It stays an option; the plans are
  the same advice either way here (litho `no_gain`).

  `--criterion bic` (with `--select`; Rust `select_failure_models_with`,
  `Criterion`, `ModelChoice.bic`; py `criterion="bic"`) chooses by BIC =
  parameters x ln(failures) - 2 log-likelihood instead, the failures
  being the sample size of censored data (Volinsky and Raftery 2000): a
  fitted restoration costs more than in AIC from 8 failures on. Same runs:

  | | exponential: runs 0 / runs fitted / stops 0 / stops fitted | p < 0.05 | interval holds 1 | litho: stops fitted / stops 0 | litho r (mean) |
  | --- | --- | --- | --- | --- | --- |
  | AIC | 258 / 13 / 18 / 5 | 27 | 267 | 15 / 6 | 0.38 |
  | BIC | 269 / 2 / 18 / 5 | 23 | 272 | 13 / 8 | 0.33 |

  BIC changes 4-5 of 105 groups a seed: it drops most fitted
  restorations of the exponential groups, which restore nothing, and so
  brings them nearer their level, but drops litho's true restoration of
  0.5 on two groups more. Neither fits both kinds; AIC stays the default.

  When the PMs' restoration is known per key (from the maintenance
  procedure, or a type's history), `--restoration-of KEY=R` (repeatable;
  Rust `FitOptions.restorations`, `SelectOptions.restorations`; py
  `restorations={key: r}` on `fit_failures` and `select_failure_models`)
  fixes it for that key, over `--restoration`; with `--select` such a key
  compares only the two clocks at it (two parameters each). A key
  without tools in the events is an error. Same runs, every group given
  its spec's restoration (litho 0.5, the others 0):

  | | exponential: runs 0 / stops 0 | p < 0.05 | interval holds 1 | litho: interval holds 2 | litho shape (mean) |
  | --- | --- | --- | --- | --- | --- |
  | AIC | (above) | 27 | 267 | 17 | 2.13 |
  | BIC | (above) | 23 | 272 | 17 | 2.09 |
  | known, AIC or BIC | 271 / 23 | 21 | 279 | 19 | 2.17 |

  Known restorations fit both kinds: the exponential groups' shape
  interval holds 1 on 279 of 294 (95 %), and litho's holds its true
  shape 2 on 19 of 21; both criteria then choose the same clocks.

  The plans use a key's known restoration (before the fit's, else 1);
  `--plan-restoration R` plans a PM restoring R for every key and
  `--plan-restoration-of KEY=R` (repeatable; Rust
  `FitRun.plan_restorations`) for one, over it: a PM procedure that is
  to restore more or less than the one seen. HVLM seed 0, the seven
  Weibull litho groups (shape ~2, repair 10.8 h), seen r 0.5 vs a PM
  restoring fully, by PM length (`--pm-h`):

  | PM h | r 0.5: advice | availability gain | r 1: advice | availability gain | every h (mean) |
  | --- | --- | --- | --- | --- | --- |
  | 9.0 (seen) | 7 no_gain | 0 | 7 no_gain | 0 | |
  | 4 | 7 no_gain | 0 | 6 pm, 1 no_gain | +0.14 % | 156.6 |
  | 2 | 7 no_gain | 0 | 7 pm | +1.76 % | 92.9 |
  | 1 | 7 pm (every 42.1 h) | +1.05 % | 7 pm | +3.02 % | 63.9 |

  A litho PM as long as a repair never pays at shape 2; a full one pays
  below about 4 h, a half one only at 1 h.

  ```json
  {"id": "rf_reflected", "aging_per_day": 0.2,
   "fault": {"per_week": 0.5, "duration_h": 3, "kind": "offset", "offset": 25}}
  ```
- `minutes_to_failure` is the label for remaining-useful-life and
  anomaly-detection models. Built-in sensor templates: furnace, litho, etch,
  implant, wet, cvd, cmp, metrology, generic. Their numbers are illustrative;
  replace them with values from your tool design.

### Recipes and tool settings

The same equipment type reads differently depending on what it runs and on
the individual tool:

```json
"recipes": [{"id": "ETCH-POLY", "equipment_type": "ETCH", "phases": [
  {"name": "stabilize", "duration": 1, "setpoints": {"chamber_pressure": 30, "rf_forward": 0}},
  {"name": "main_etch", "duration": 6, "setpoints": {"chamber_pressure": 30, "rf_forward": 1500}},
  {"name": "over_etch", "duration": 2, "setpoints": {"chamber_pressure": 45, "rf_forward": 900},
   "tolerance": {"chamber_pressure": 2}}]}],
"tool_settings": [{"tool_id": "ETCH-03", "from_h": 96, "gains": {"rf_forward": 1.02},
                   "note": "RF generator replaced"}]
```

- A step names its recipe (`"recipe_id"`); phase lengths are relative and
  scaled to the step's process time. Downtime pauses the recipe.
- A recipe with `"time_min"` (per job) and/or `"wafer_time_min"` (per wafer
  of the job, all lots of a batch) sets the simulated process time of the
  steps naming it; the step's `process_time_min` stays the planning time
  (capacity, due dates), so keep it at the recipe's time for a full batch.
  The spec check (`wafertwin run`, `capacity.recipe_time_issues`) reports a
  step more than 10 % off its recipe's time for a full batch of a product's
  lots.
- While a recipe sets a sensor, alarm limits follow the setpoint (the phase's
  `tolerance`, or the sensor's limits shifted with it).
- Each tool gets its own gain and offset per sensor (`tool_gain_std`,
  `tool_offset_std`; see `sensor_catalog.json`), and `tool_settings` add a
  per-tool history of calibrations and setpoint changes.
- `time_constant_min` gives a first-order response at phase changes; alarms
  wait three time constants after a change.
- `sensors_trace.csv` (6 h at 6 s) shows the phases; `sensors.csv` (whole
  run at 5 min) the long-term trends. Both carry `recipe_id`, `phase` and the
  nominal `target`, so residuals (value - target) are one subtraction.

## Modules

| Python / crate | Module | What it does now | Next |
| --- | --- | --- | --- |
| `core` / `wafertwin-core` | M0 | Pydantic schema, `fab://` ids, plugin registry, event bus, JSONL log | NATS adapter |
| `ingest` / `wafertwin-ingest` | M1 | `fabspec-json` reader, SMT2020 workbooks (`smt2020-xlsx`), SMAT2022 floors and OHT networks (`smat2022`), floor-plan images (`floorplan`), DXF (`cad`), IFC (`ifc`), scanned line drawings with OCR tags (`scan`) | drawings with hatching and symbols, requirement documents |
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

Every swappable part is a plugin found through Python entry points:

```toml
[project.entry-points."wafertwin.layout_solvers"]
my-solver = "my_package.solver:MySolver"
```

Groups: `wafertwin.ingest`, `wafertwin.layout_solvers`, `wafertwin.dispatchers`,
`wafertwin.maintenance_policies`, `wafertwin.viewers`, `wafertwin.live_sources`. The protocols are in
`wafertwin.core.plugins`; the Rust crates have the same plugin points as traits
(`wafertwin_core::plugins`). Besides the built-in dispatchers (`fifo`, `lifo`,
`spt`, `edd`, `cr`, `ls`, `lsm`, `cqt`, `winq`, run in Rust), the simulator runs
dispatchers registered from Python: it calls their `pick(queue, now)` once
per decision with the queue's `QueueEntry` objects (lot id, arrival,
release, due date, step and remaining process time, priority, setup
minutes and state, queue-time deadline, and with `needs_next_work = True` the work
waiting at the next step's group). `entry[0]`, `entry[1]` still give
`(lot_id, arrival_t)`. An exception stops the run as `RuntimeError` with it
as the cause.

```python
class LeastSlack:
    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].due_t - now - queue[i].remaining_process_min)


registry.register("dispatchers", "least-slack", LeastSlack)
```

The call costs about 1 us a decision: a Python FIFO takes the large
synthetic fab's 30 days (208 k decisions) in 0.47 s against 0.28 s for the
built-in one. Full example: `examples/minifab/dispatcher.py`. Maintenance
policies registered from Python run the same way: `on_alarm(alarm)` gets a
dict (`tool_id`, `tool_group`, `state`, `queue_lots`, `now`, `tools`,
`tools_up`, `pm_in_min`, `lead_h`, `alarm_age_min`) for each condition
alarm and answers `"ignore"`, `"after_job"`, `"now"`, `"with_pm"` or
`("defer", minutes)` (built-ins `predictive`, `predictive-now`,
`predictive-pm`, `predictive-defer`):

```python
class IdleOnly:
    def on_alarm(self, alarm):
        return "now" if alarm["state"] == "IDLE" else "ignore"


registry.register("maintenance_policies", "idle-only", IdleOnly)
scenario = Scenario(id="s", maintenance_policy="idle-only")
```

A tool group
picks its rule with `dispatch_rule`; due
dates for `edd` and `cr` are release + `due_flow_factor` (per product, default
3) x the route's raw process time.

`kpis.json` then reports how well due dates were met, in a `delivery`
section: lots on time and late, the on-time share, mean tardiness and the
largest lateness. Lots still in the fab but past their due date count as
late. With more than one product, `delivery.products` gives each product's
cycle time and on-time share, for example to compare hot and regular lots.
`wafertwin run` always writes it. In Python, pass the due allowances:

```python
kpis = analytics.compute(events, due_allowance_min=sim.due_allowances(fab.products, fab.routes))
```

## Repository layout

```text
crates/     the Rust engine: one crate per module, the `wafertwin` CLI, the PyO3 bindings
python/     the Python API, namespace package `wafertwin.*` (built with crates/wafertwin-py by maturin)
tests/      Python tests against the engine and the frozen fixtures
apps/       viewer (static web app), api (planned)
spec/       generated JSON Schemas, the cross-language contract
examples/   runnable end-to-end examples on synthetic data
docs/       mkdocs site and architecture decision records (docs/adr)
```

## Data policy

Never commit customer, fab or production data, including "anonymised" data.
Examples use synthetic fabs only. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache-2.0. Third-party datasets (for example SMT2020) and 3D assets keep their
own terms and are not redistributed here.
