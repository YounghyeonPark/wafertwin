# Release control

Holding lots back in front of the line, and searching for the limit (`wafertwin tune`).

## In short

**Use it when:** The WIP is too high, or the line gets more orders than it ships.

```bash
wafertwin tune SPEC --horizon-h 8640 --pm-stagger --seeds 5
```

- On an overloaded line a limit cuts the cycle time by 10 to 40 % for 1 to 2 % of the output.
- It mostly moves the wait from the fab to the order book: the lead time from the planned release hardly changes.
- On HVLM over a year, PMs staggered, a limit of 192 h pays on every count: 2 % more lots, and a shorter lead time too (1,152 against 1,187 h).
- Too tight a limit costs output, so search for it.

## CONWIP and workload limits

Release control (`Scenario.release_control`) holds planned releases back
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
AMHS) release more than they ship (see [Large runs](large-runs.md)). Over 360 days, each cell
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

## Searching for the limit: `wafertwin tune`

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
