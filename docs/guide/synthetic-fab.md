# A large synthetic fab

Generating a fab of any size, and what its layout, rails, vehicles and buffers do.

## In short

**Use it when:** You need a fab of a given size without anybody's data, or want to size its AMHS and layout.

```bash
wafertwin generate --out large.json
wafertwin run large.json --horizon-h 720 --format parquet --scene-hours 24 --vehicles 60 --stocker --intrabay
```

- Too few vehicles stop the line: 30 saturate it, 40 suffice.
- Ordering the bays by lot flow halves the transport distance and saves about 3 h of cycle time; the `bay-spine` layout is the shortest.
- Buffers want room per tool, not per bay: a fixed room smaller than a batch starves the batch tools.

## Generate and run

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
