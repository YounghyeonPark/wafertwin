# PM plans in the line

What fitted plans are worth in the line, and PMs that come together.

## In short

**Use it when:** You have fitted PM plans and put them into the line.

```bash
wafertwin fit log.parquet --spec SPEC --equipment-out seen.json --with-plans --plan-group staggered
wafertwin run SPEC --equipment seen.json --pm-stagger
```

- Stagger the PMs within each group. If you cannot, stop the whole line at once (`--pm-window`); the worst is a group at a time.
- Plans made for the whole group fit that better than plans for one tool.
- The warning that PMs come together says just that, not that it costs anything: compare a run with `--pm-stagger`.

## Plans in a generated fab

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

## Stops of the whole line: `--pm-window`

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

## Plans for a whole group: `--plan-group`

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

## The warning that PMs come together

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
