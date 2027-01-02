# By cycle time, lots or worth

The objectives of `wafertwin improve`, unclear steps and scrap.

## In short

**Use it when:** Cycle time and output pull apart: failures scrap lots, or the line is overloaded.

```bash
wafertwin improve SPEC --pm-stagger --greedy 5 --objective worth:1 --seeds 10
```

- By cycle time a build also buys tools that shorten queues; by lots it buys what sets the line's capacity.
- With scrap do not judge by cycle time alone: a lot scrapped is a lot fewer to wait for.
- There use `worth:W`, W lots for an hour: at 10 % scrap `worth:1` shipped as many lots as `shipped` with 17.8 h less cycle time.
- If nobody can name W, `--worths` gives the value at which the answer changes.

## Lots first, then hours

`--objective shipped-first` (`Objective::ShippedFirst`, py
`"shipped_first"`, at least two seeds) looks at both here too: a lever
that clearly ships more is kept, one that clearly ships fewer left;
between the two it is kept when its mean loses no lots and it clearly
saves cycle time. The levers are listed and tried with the clear gains
in lots first; with `--cost` they are tried by hours saved per cost and
the lots only decide what stays. HVLM with scrap (360 days at 95 % of the
plan, `--pm-stagger`, every type Weibull 3, `restoration` 1, scrap p; six
types, levers tool at cost 10, `pm:0.5`, `setups:0.5`, `repairs:0.5` at 2,
`cover` and `cover:0.5` at 1, `--budget 14`, 10 seeds), the sets against
the line as given on 20 seeds no build saw:

| p | objective | cost | lots shipped | cycle time h |
| --- | --- | --- | --- | --- |
| 0.03 | cycle time | 12 | +283 +/- 33 | -59.1 +/- 6.5 |
| 0.03 | shipped | 11 | +262 +/- 33 | -55.4 +/- 5.7 |
| 0.03 | shipped first | 6 | +282 +/- 30 | -63.7 +/- 6.4 |
| 0.1 | cycle time | 11 | +96 +/- 23 | -53.1 +/- 2.3 |
| 0.1 | shipped | 10 | +33 +/- 24 | -20.7 +/- 2.5 |
| 0.1 | shipped first | 5 | +51 +/- 23 | -31.0 +/- 2.5 |

Unlike in the PM searches it is not the best in lots in both cases. At
0.03 it ships what the cycle-time set does (-2 +/- 26 lots) for half the
cost; at 0.1 it stops early and ships 45 +/- 21 lots fewer than the
cycle-time set, set against set. There it left two levers that saved 9 h
each because their means lost 2 and 8 lots, within intervals of +/- 42
to 44: with 10 seeds the sign of such a mean is a coin toss, and no
lever is tried twice. By lots alone, one tool took the budget, as few
gains in lots are clear. So with scrap, build with `cycle-time` too and
compare the sets by lots (`load-curve --line`), or give the unclear
levers more seeds (`--max-seeds`, next). A first version tried the clear
gains in lots first with costs too: at 0.1 the tool then came first, and
its set cost 14 for lots no different (17 +/- 25 more). Two cases of one line, with
scrap rates and costs made up.

## More seeds for an unclear step

`--max-seeds K` (Rust `ImproveOptions.max_seeds`, py `max_seeds=`; needs
`--greedy`) gives a step the build cannot decide `--seeds` more seeds at a
time, up to K, and leaves the lever when it is still unclear. With
`shipped-first` the build then also tries levers that clearly save hours
alone while their lots are unclear, even with a mean below 0. Levers that
are unclear alone get no more seeds and are not tried. `--confirm-seeds`
start after K; `--refine` needs `--refine-seeds` of at least K. The builds
above again with `--max-seeds 30` (8 to 14 min each, 18 threads), all sets
against the line as given on 20 other seeds no build saw:

| p | objective | 10 seeds: cost | lots | h | 10 to 30 seeds: cost | lots | h |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0.03 | cycle time | 12 | +264 +/- 25 | -56.1 | 6 | +272 +/- 27 | -59.8 |
| 0.03 | shipped | 11 | +240 +/- 27 | -52.2 | 11 | +156 +/- 26 | -34.9 |
| 0.03 | shipped first | 6 | +272 +/- 27 | -59.8 | 6 | the same set | |
| 0.1 | cycle time | 11 | +104 +/- 26 | -51.7 | 13 | +107 +/- 31 | -54.4 |
| 0.1 | shipped | 10 | +40 +/- 26 | -18.2 | 10 | the same set | |
| 0.1 | shipped first | 5 | +52 +/- 24 | -28.3 | 11 | +104 +/- 26 | -51.7 |

At 0.1 `shipped-first` now builds the very set `cycle-time` builds on 10
seeds: the 52 +/- 22 lots it was short are gone. At 0.03 `cycle-time`
finds the cheap set `shipped-first` had, for half its former cost; its lots
and hours do not differ clearly. `shipped` gets worse at 0.03, by 84 +/- 31
lots: on 30 seeds a tool on Planar_FE_77 is just clear (+21 +/- 20 lots)
and takes the budget; on 10 it was unclear and left, and the tool on
Planar_FE_79, tried next, added 119. More seeds decide whether a lever
helps, not whether it is the best use of the budget: the order comes from
the gains alone, before the levers overlap. `shipped-first` also leans
towards keeping: a mean loss gets more seeds, a mean gain in lots with
clear hours is kept at once. Use `--max-seeds` with `shipped-first` and
`cycle-time`; without it nothing changes.

## Ranking again on the set

`--rerank K` (Rust `ImproveOptions.rerank`, py `rerank=`; needs
`--greedy`) mends that order: before each lever after the first one kept,
the K next in line run on top of the set, and the one that adds most there
(per cost with `--cost`) is tried. What a lever added is its place in the
line from then on, so one that overlaps with the set falls back and others
come up. What is kept, and which levers are tried at all (those clear
alone), stays as before. The builds with `--max-seeds 30` again with
`--rerank 6`, against the line as given on 20 more unseen seeds:

| p | objective | order from the gains alone: cost | lots | h | reranked: cost | lots | h |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0.03 | shipped | 11 | +187 +/- 27 | -44.2 | 13 | +308 +/- 33 | -68.1 |
| 0.03 | cycle time, shipped first | 6 | +309 +/- 28 | -63.5 | 6 | the same set | |
| 0.1 | shipped | 10 | +60 +/- 32 | -22.3 | 10 | the same set | |
| 0.1 | cycle time | 13 | +122 +/- 29 | -56.5 | 11 | +135 +/- 29 | -53.6 |
| 0.1 | shipped first | 11 | +135 +/- 29 | -53.6 | 11 | the same set | |

By lots at 0.03 the tool goes to Planar_FE_79 now, for 120 +/- 27 lots
more. That only catches up with the set the other two objectives build for
half the cost (-2 +/- 21 lots). At 0.1 the tool is the only lever
clear in lots alone, so there is nothing to rank and `shipped` stays 75
+/- 31 lots behind: with these levers, build with `cycle-time` or
`shipped-first` on a line with scrap (with `failures:F` and `scrap:F`
`worth:W` is the one, below). For those the order hardly matters here: one set differs,
by a PM cut of cost 2 that 30 seeds could not decide this time, its lots
not clearly (13 +/- 24), its cycle time 2.9 +/- 1.9 h longer. A build
took 8 to 17 min, up to 36 % more than without.
The best of K on the build's seeds looks a little better than it is:
confirm the set (`--confirm-seeds`). Without it nothing changes.

## As scrap rises

What to improve as the scrap rate changes: the same line (HVLM, 360 days,
95 % of the plan, every type Weibull 3, PMs as good as new) with
`scrap_on_failure` p on every type, 20 seeds, lots shipped more than as
given. First the whole line, every type changed at once:

| p | shipped / scrapped as given | all PMs x 0.5 | all repairs x 0.5 | all MTBFs x 2 | p x 0.5 |
| --- | --- | --- | --- | --- | --- |
| 0 | 16,868 / 0 | +1,070 +/- 33 | +315 +/- 21 | +435 +/- 25 | |
| 0.01 | 16,551 / 494 | +934 +/- 34 | +281 +/- 31 | +635 +/- 31 | +166 +/- 31 |
| 0.03 | 15,957 / 1,522 | +550 +/- 33 | +234 +/- 30 | +989 +/- 33 | +453 +/- 26 |
| 0.1 | 13,309 / 4,846 | +125 +/- 23 | +85 +/- 22 | +2,831 +/- 30 | +1,945 +/- 48 |

Tool time loses its worth in lots as scrap rises, since the lots scrapped
leave room on the tools; fewer failures gain it. The two change places
between 0.01 and 0.03. They are not equal efforts: with PMs that renew the
tool, twice the MTBF cuts the failures by 70 %, not by half. Read the
change down a column rather than the sizes across a row. At 0.1 fewer
failures make the cycle time longer (-49 +/- 5 h), as more lots stay in
line: compare by lots.

Then single types: `improve` with a tool more and PMs, setups, repairs x
0.5 and `cover:0.5` on every type (3 seeds at each p), and the 44 levers
that came out on top at some p again on 20 unseen seeds. Lots, and hours
of cycle time saved:

| lever | p 0 | p 0.01 | p 0.03 | p 0.1 |
| --- | --- | --- | --- | --- |
| Planar_FE_77 tool | +222 +/- 32, 45.8 h | +208 +/- 36, 44.5 h | +158 +/- 35, 44.3 h | +41 +/- 23, 21.1 h |
| Planar_FE_77 PMs x 0.5 | +218 +/- 30, 39.1 h | +208 +/- 37, 39.4 h | +158 +/- 34, 36.3 h | +35 +/- 24, 15.5 h |
| Planar_FE_77 cover:0.5 | +206 +/- 27, 34.5 h | +176 +/- 35, 30.9 h | +134 +/- 34, 28.4 h | +14 +/- 21, 10.9 h |
| Planar_FE_79 PMs x 0.5 | +148 +/- 27, 14.0 h | +107 +/- 29, 13.2 h | +71 +/- 31, 16.8 h | +21 +/- 22, 7.4 h |
| Planar_FE_79 tool | +136 +/- 27, 18.3 h | +107 +/- 34, 13.9 h | +44 +/- 32, 13.7 h | +16 +/- 22, 9.0 h |
| Planar_FE_77 repairs x 0.5 | +100 +/- 28, 14.4 h | +94 +/- 25, 10.7 h | +66 +/- 28, 12.4 h | +2 +/- 31, 0.6 h |
| Implant_128 setups x 0.5 | +40 +/- 23, 12.2 h | +24 +/- 28, 9.5 h | +21 +/- 22, 9.8 h | +13 +/- 21, 8.0 h |
| clear in lots, of 44 | 18 | 11 | 9 | 2 |

The order of the types does not turn: the two planar groups lead at every
p, and no other lever takes their place. What goes is the gain: at 0.1
only the first two are clear in lots, and with 44 levers about one looks
clear by chance. So these levers find the bottleneck with scrap as
without, but from p 0.03 on the larger gain lies in fewer failures or
less scrap: the next two levers. One line, scrap rates made up.

## Fewer failures, less scrap

`failures:F` (Rust `Lever::Failures`) multiplies a type's failure rate at
every age by F, 0 for no failures; `scrap:F` (`Lever::Scrap`) multiplies
its `scrap_on_failure`. Neither is among the default levers. The rate and
not the MTBF, so that a half never means more than a half: exponential
failures, and those of a tool that PMs keep young, halve at 0.5 (mini fab
x 0.52 and 0.50), but a tool that wears out and is only repaired gets old
enough to fail all the same (Weibull 3: x 0.80; the MTBF grows by
F^(-1/k)). The line above, every type at once, 20 seeds (h: change in
cycle time, minus = shorter):

| p | `failures:0.5`: lots | h | `scrap:0.5`: lots | h | `repairs:0.5`: lots | h |
| --- | --- | --- | --- | --- | --- | --- |
| 0.03 | +402 +/- 30 | -16.0 | +453 +/- 26 | +54.8 | +234 +/- 30 | -81.4 |
| 0.1 | +1,123 +/- 33 | +14.4 | +1,945 +/- 48 | +87.8 | +85 +/- 22 | -42.5 |

Here half the rate takes only 28 % off the failures. Then greedy builds
with and without the two (ten types: the two planar groups, two
implanters, six from a screen of the new levers on 3 seeds; a tool 10,
everything else 2, budget 14, 10 to 30 seeds, `--rerank 6`), each set
against the line as given on 20 unseen seeds:

| p | levers, objective | set | cost | lots | h |
| --- | --- | --- | --- | --- | --- |
| 0.03 | without, cycle time | planar FE_77, FE_79 PMs, Implant_128 setups, Implant_132 repairs | 8 | +321 +/- 23 | -82.9 |
| 0.03 | with, cycle time | the same set | 8 | | |
| 0.03 | with, shipped | LithoTrack_FE_95 scrap for the repairs | 8 | +335 +/- 27 | -81.7 |
| 0.1 | without, cycle time | planar PMs, implanters' setups, Implant_128 PMs | 10 | +100 +/- 18 | -43.1 |
| 0.1 | with, cycle time | the same set | 10 | | |
| 0.1 | with, shipped | scrap of DE_FE_86, Diffusion_BE_123, _FE_94, _FE_44, LithoTrack_FE_95; failures of DE_FE_86, Diffusion_BE_123 | 14 | +585 +/- 27 | +20.4 |

At 0.1 the set by lots ships 485 +/- 31 more than the one by cycle time,
none of its levers on the planar groups: it saves lots, not tool time. At 0.03
the two are level (+13 +/- 13 lots), the bottleneck still comes first.
`cycle-time` never takes either lever, because a lot saved is a lot more
to wait for. So with these levers on a line with scrap build with
`--objective shipped`, or better `worth:W` below. The costs decide such a comparison and are made up
here: what halving the scrap of an etcher costs is for the fab to say.

`shipped-first` does not replace it. Built the same way with the two
levers, and the three sets compared on 20 further seeds (against the line
as given):

| p | objective | cost | lots | h |
| --- | --- | --- | --- | --- |
| 0.03 | cycle time, shipped first (the same set) | 8 | +317 +/- 29 | -78.6 |
| 0.03 | shipped | 8 | +307 +/- 33 | -72.3 |
| 0.1 | cycle time | 10 | +83 +/- 20 | -48.1 |
| 0.1 | shipped first | 14 | +158 +/- 24 | -46.4 |
| 0.1 | shipped | 14 | +590 +/- 19 | +16.8 |

At 0.1 it ships 432 +/- 29 lots fewer than `shipped` at the same cost.
With costs it tries the levers by hours saved per cost, and less scrap
saves none: the budget of 14 goes to the cycle-time set and two failure
levers (LithoTrack_FE_95, Diffusion_FE_44; +75 +/- 27 lots over that set)
before any `scrap:F` is tried. At 0.03 `shipped` ships as many lots
(-10 +/- 23) with a cycle time 6.3 +/- 3.3 h longer. So none of the three
is best at both; the next objective is made for that.

## What an hour is worth: `worth:W`

`--objective worth:W` (Rust `Objective::Worth(W)`, py
`objective="worth:W"`; also in `tune-pm` and `tune-joint`) adds the two up:
lots shipped more plus W lots for every hour of cycle time saved, the
interval taken from each seed's own sum. The build ranks by it, per cost
with `--cost`, and keeps what is clearly worth something (`Gain.worth`,
`GreedyStep.added_worth`). W is for the fab to say: what an hour of mean
cycle time costs over what a lot earns, both over the simulated time. The
same builds once more, all sets on 20 further seeds against the line as
given; the last columns are lots + W x hours:

| p | objective | cost | lots | h | worth at W 1 | at W 10 |
| --- | --- | --- | --- | --- | --- | --- |
| 0.03 | cycle time, shipped first | 8 | +307 +/- 30 | -77.6 | +385 +/- 33 | +1,083 +/- 73 |
| 0.03 | shipped, `worth:1` (the same set) | 8 | +336 +/- 27 | -76.9 | +413 +/- 31 | +1,106 +/- 75 |
| 0.1 | cycle time | 10 | +77 +/- 24 | -45.2 | +123 +/- 23 | +529 +/- 29 |
| 0.1 | shipped first | 14 | +154 +/- 21 | -44.9 | +199 +/- 20 | +603 +/- 28 |
| 0.1 | shipped | 14 | +593 +/- 29 | +18.5 | +575 +/- 29 | +409 +/- 32 |
| 0.1 | `worth:1` | 14 | +606 +/- 31 | +0.7 | +605 +/- 31 | +599 +/- 35 |
| 0.1 | `worth:10` | 14 | +461 +/- 27 | -33.5 | +494 +/- 27 | +796 +/- 38 |

At 0.1 `worth:1` ships as many lots as `shipped` (+12 +/- 22) with a cycle
time 17.8 +/- 2.1 h shorter: Planar_FE_77's PMs take the place of
Diffusion_BE_123's failures. `worth:10` takes both planar PMs, the
implanters' setups and the three best scrap levers, for 145 +/- 28 lots
fewer than `worth:1` and 34.2 +/- 2.9 h less; the two are level where an
hour is worth about 4 lots. At 0.03 the levers that save hours save the
lots too, and W hardly matters (`--worths`, next). So on a line
with scrap use `worth:W`; a small W already keeps `shipped` from paying
for a few lots with many hours. A build took 45 to 61 min at 4 threads, as
the others. One line, costs and scrap rates made up.

`--worths W,..` (needs `--greedy`; Rust `ImproveOptions.worths`,
`Improvement.worths`, py `worths=`) asks for several W at once. It builds
a set for each W, sharing the simulations, and gives each W the most
valuable of all the sets built, within the budget. Per W it shows the set,
its lots, hours and value, on `--confirm-seeds` later seeds too, and
where the set changes the worth of an hour at which it is level with the
one before: the fab then only has to say whether an hour is worth more or
less than that. The level comes with its 95 % interval, the worths at which
neither set is clearly the better one (`SetGain.level_ci95`; Fieller's, as
it is the ratio of two means): it has no upper end when the hours do not
tell the sets apart, starts at 0 when the lots do not, and is shown as not
settled then (`level_settled`). Same lines, costs and levers as above, W 1, 3, 10 and 30,
confirmed on 20 later seeds:

| p | W | cost | lots | CT h | level with the set above at |
| --- | --- | --- | --- | --- | --- |
| 0.1 | 1, 3 | 14 | +606 +/- 32 | -0.6 +/- 2.8 | |
| 0.1 | 10, 30 | 14 | +454 +/- 24 | -33.9 +/- 3.0 | 4.4 lots an hour (3.6 to 5.2) |
| 0.03 | 1 | 8 | +326 +/- 30 | -75.5 +/- 6.0 | |
| 0.03 | 3, 10, 30 | 8 | +295 +/- 21 | -78.6 +/- 6.2 | 9.8, not settled (2.9 or more) |

At 0.1 there are two sets and one question: is an hour worth more than
about 4 lots? At 0.03 the sets differ in one lever (LithoTrack_FE_95's
scrap or Implant_132's repairs) and by 3.1 +/- 4.3 h on the later seeds:
below about 3 lots an hour the first is clearly better, above that nothing
is said (on the build's seeds 2.2, up to 6.5: there the lots are unclear).
The build's seeds also chose the sets, so read the later ones. Three of the eight sets came from another W's
build. The four W took 78 and 56 min at 4 threads, where a build alone
took 45 to 61.

## By lots shipped

`--objective shipped` (Rust `ImproveOptions.objective`, `Objective`;
py `objective="shipped"`) ranks the gains and builds the set by lots
shipped more instead of cycle time saved (each greedy step shows both,
`GreedyStep.added_shipped`); on a line that does not keep up, as HVLM
over a year, the lots are the capacity a lever adds. `--release-factor
F` (every command; `Options.release_factor`, py `release_factor=`)
loads the line as planned F times as much, to make one that keeps up
overloaded. HVLM 360 days, the ten types [found by cycle time](improve.md#over-a-year), all levers, 10
seeds, the same prices (19 min):

| step | lever (cost) | adds lots | adds h | set: lots | set: h |
| --- | --- | --- | --- | --- | --- |
| kept | Planar_FE_79 PMs x 0.5 (2) | +345.2 +/- 35.2 | +40.4 | +345.2 | +40.4 |
| kept | Planar_FE_77 PMs x 0.5 (2) | +521.8 +/- 61.1 | +86.0 | +867.0 | +126.4 |
| left | the planar tools (10), repairs x 0.5 (2) | -4 to +37 | | | |
| kept | Dielectric_FE_130 PMs x 0.5 (2) | +52.5 +/- 49.2 | +6.0 | +919.5 | +132.4 |
| kept | Implant_128 setups x 0.5 (2) | +35.2 +/- 34.0 | +12.3 | +954.7 | +144.7 |
| kept | Planar_BE_75 repairs x 0.5 (2) | +48.1 +/- 33.5 | +7.9 | +1,002.8 +/- 50.3 | +152.6 +/- 12.9 |
| left | Implant_90, Implant_128, Dielectric_FE_130 tools (10), others | -22 to +23 | | | |

Five halvings for 10 ship 1,003 lots more; `keep-up --base` with them
finds 0.956 on the same seeds and window: by cycle time the build
buys tools that shorten queues; by lots it buys the planar PMs that
set the line's capacity, and stops there.
