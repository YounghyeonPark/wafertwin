# Batching, dispatching and setups

How lots are chosen at the tools, and how due dates are met.

## In short

**Use it when:** You choose the rule at the tools, or batches wait too long.

```bash
wafertwin run SPEC --batch-policy look_ahead --dispatch fifo
```

- On a large re-entrant line no rule beats FIFO, which ships the most lots with the shortest cycle time (154.7 h).
- Where setups are long, use `ls` (least setup).
- `look_ahead` batching takes the mini fab from 13.37 to 12.83 h and does little on large fabs, whose batches fill anyway.
- To cut the cycle time, control the releases first ([Release control](release-control.md)).

## Sampling

A step with `sampling_probability` p < 1 runs for that share of lots
(metrology sampling); the others skip it. Capacity planning and due dates
use the expected time.

## Priorities and super hot lots

Lots of a product with a higher `priority` go first: a tool group's
dispatch rule chooses only among the waiting lots of the highest priority.
`super_hot` lots go before all others, never wait for a fuller batch, and
while one is on its way, its next tool group keeps a free tool for it.
With every priority at 0 (the default) nothing changes.

## Batching

A batch tool waits for a full batch for at most `max_batch_wait_min`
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

## Dispatching on the next queue

The `winq` dispatcher (work in next queue) picks the lot whose next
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

## Setups

A step may need a `setup` state (a reticle, an implant species). A tool in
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

## Due dates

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
