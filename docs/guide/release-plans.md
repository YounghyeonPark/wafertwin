# What release plan a line keeps up with

`wafertwin keep-up` and `wafertwin load-curve`.

## In short

**Use it when:** You set the release plan, or compare lines at it.

```bash
wafertwin keep-up SPEC --horizon-h 8640 --pm-stagger --seeds 4 --max-seeds 16 --confirm-seeds 20
wafertwin load-curve SPEC --horizon-h 8640 --pm-stagger --seeds 10 --line NAME=TYPE=LEVER
```

- HVLM keeps up with about 0.90 of its plan.
- `keep-up` gives the plan to release. To compare lines use `load-curve`: an improved line may keep up with hardly more, yet ship 8 % more at the full plan.
- Use half of a long horizon as the window: 90 days tell nothing within +/- 1 %.

## The plan scaled by hand

What does HVLM keep up with after the two 360-day sets of levers that
[`improve`](improve.md#over-a-year) built, the priced one and the one built on top of it? The spec with every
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

## The plan a line keeps up with: `wafertwin keep-up`

`wafertwin keep-up SPEC` (Rust `wafertwin_cli::keep_up`, `KeepUp`,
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

## Over 540 days

The five halvings that `improve` [built by lots](improve-objectives.md#by-lots-shipped)
and the two sets, checked over 540 days on seeds not used before (5-14), window from day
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

## Lines at the same plan: `wafertwin load-curve`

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
