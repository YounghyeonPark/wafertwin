# Failure models from a log

`wafertwin fit`: failures, repairs and PM intervals from events.

## In short

**Use it when:** You have an event log and want its failure model, or PM intervals from it.

```bash
wafertwin fit events.parquet --select
```

- Say what you know: a known restoration (`--restoration-of`) or repair time (`--major-mttr-of`) makes the fit much surer.
- `ageing_p` says whether a group wears out at all. Without wear no PM interval helps.
- Long, rare repairs are the weak point: take the decision at both ends of `--equipment-range`.

## The fit

The failure model can be read back from events, the simulator's or a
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

## A PM interval from the fit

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

## From an event file: `wafertwin fit`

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

## Repairs and the age of the tool

Each fit also says whether repairs take longer the older the tool failed
(`FailureFit.repair_age`, `RepairAge`; 8 or more repairs): the mean
repair hours of the younger and the older half of the failures, by the
tool's age since it was as good as new (a PM taking the restoration off
it), and a one-sided p-value from 4,999 random orders of the repair times,
on the sum of repair hours x rank of the age. Long repairs that come with
age are damage by wear, which PMs prevent; the PM plans and `break-even`
take one mean repair time and then undervalue the PMs. HVLM 180 days,
staggered, seeds 200-207, Planar_FE_77 / 79 (about 46 and 107 failures a
run) with the major failures of [`break-even`'s table](break-even.md#failures-that-damage-the-tool), a week's repair:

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

## The repair model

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

## Known repair hours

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

## Choosing among readings of the PMs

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

## Known restorations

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
