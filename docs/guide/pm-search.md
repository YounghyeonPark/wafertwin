# Searching PM intervals

`wafertwin tune-pm`, and the same search on setup campaigns.

## In short

**Use it when:** You ask how often PMs should come, and the failure model says what they prevent.

```bash
wafertwin tune-pm SPEC --pm-stagger --seeds 3 --max-seeds 15 --confirm-seeds 5 --out tuned.json
```

- The best of many noisy runs flatters itself: about half of one search's gain was selection. Always confirm on other seeds.
- `--from-plan` starts from a fitted plan and makes the large moves in few runs.
- PMs that restore nothing in the model are dropped. That is the model, not advice.
- Where failures scrap lots, judge by lots and hours with `--objective shipped-first`.

## The search: `wafertwin tune-pm`

`wafertwin tune-pm SPEC` (Rust `wafertwin_cli::tune_pm`, Python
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

## More seeds where it is close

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

## By lots instead of hours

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

## Tried, not kept: stopping early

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

## Starting from fitted plans

`--from-plan` (py `from_plan=True`, `PmTuning.from_plan`) starts the
search from PM plans: it runs the PMs as given once, fits failures per
type at the restoration of the type's most frequent time-based plan
and plans its interval ([`plan_pm`](failure-fit.md#a-pm-interval-from-the-fit)). The plan's interval over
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
spec gives them (see [`--pm-stagger`](downtime.md)). With the PM phases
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

## Setup campaigns

`wafertwin tune-pm SPEC --campaigns` (Rust `PmTuning.knob =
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
