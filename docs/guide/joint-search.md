# Searching PMs and the release limit together

`wafertwin tune-joint`.

## In short

**Use it when:** You want to change both the PMs and the release limit.

```bash
wafertwin tune-joint SPEC --pm-stagger --seeds 3 --max-seeds 15 --confirm-seeds 5 --out tuned.json
```

- With the PMs staggered the limit gives 50 to 60 h less cycle time for 4 to 10 h of lead time on HVLM.
- Nearly all of that is the limit's: the PM changes add 2 h at most.
- By lead time no limit helped there: release control is for the WIP.

## The search

`wafertwin tune-joint SPEC` (Rust `wafertwin_cli::tune_joint`, Python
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

HVLM, 90 days, the exposure case of the [PM search](pm-search.md), workload control; the limit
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

## What an hour is worth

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
same for every W: this line loses little by their failures (the [longer
runs](break-even.md)).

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
