# Budgets, PM levers and refining

Checking, pricing and refining the sets that `wafertwin improve` builds.

## In short

**Use it when:** You have a set from `improve` and want to check, price or better it.

```bash
wafertwin improve SPEC --pm-stagger --greedy 10 --cost tool=10 --cost setups=2 --cost repairs=2 --cost pm=2 --budgets 4,10,20 --confirm-seeds 20
```

- The first money does most: PMs a quarter shorter on two planar types give 56 of the 70 h of halving them.
- Cutting PMs into parts or lining them up gains little. A long PM that covers the short ones' work gains much, if it really does.
- A change that is not clearly worse is not proven as good: check it with `--refine-seeds`.

## Searching at the plan the line runs

HVLM keeps up with [about 95 % of its plan](release-plans.md) once it is improved. Does
searching at that plan find a better set? The same ten types,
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

## Checking a set on other seeds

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

## Several budgets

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

## How deep to cut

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

## Do the prices matter?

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

## Splitting PMs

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

## Merging PMs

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

## PMs that cover others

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

## Refining a set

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
