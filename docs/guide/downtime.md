# What downtime costs

`wafertwin downtime`: the price of PMs, failures and setups, and PMs that fall due together.

## In short

**Use it when:** You ask which kind of downtime to attack first.

```bash
wafertwin downtime SPEC --pm-stagger --seeds 10
```

- Spread the PMs first: on HVLM that alone ships 13 % more and saves 69 h.
- After that the PMs still cost 103 h, failures 55 h and setups 34 h.
- With the PMs falling due together the prices mislead: failures seem to cost nothing.

## PMs and failures: `wafertwin downtime`

`wafertwin downtime SPEC [--types A,B] [--causes pm,failures,setups] [--seeds N]`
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

## PMs that fall due together: `--pm-stagger`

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
h. The PM numbers of the [PM searches](pm-search.md) were measured with the PMs
together, as the spec gives them.

## Setups

Setups, staggered, same 10 seeds: all +34.0 +/- 3.8 h and 124 +/- 26
lots, the single types summing to 29.9 h. Three groups carry it, the
implanters with 72 min changes in campaigns of 7 runs: Implant_132
+10.4 +/- 3.3 h, Implant_91 +8.5 +/- 2.6, Implant_128 +8.3 +/- 2.3;
the other six (LithoTrack, DE_BE) are within +/- 1.2 h. Next to PMs
(+103 h) and failures (+55 h) setups are the third cause, and a
narrow one: three groups of 24 tools.
