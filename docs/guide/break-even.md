# When PMs pay

`wafertwin break-even`, repair times and failures that damage the tool.

## In short

**Use it when:** You think of stretching or dropping a PM.

```bash
wafertwin break-even SPEC --types A,B --together --pm-stagger --seeds 10
```

- It gives the repair time from which the PMs pay: about 55 h for HVLM's planar tools, whose repairs take 3.4 h.
- That holds only if long repairs do not come with the tool's age. If they do, dropping the PMs can cost more than it gains.
- Look in the repair log at how long the tool had run before its long repairs, and bound the stretch with `--max-stretch`.

## Rarer PMs on longer runs

The rarer PMs hold on longer runs. The PM intervals of Planar_FE_77 / 79
(7 tools) times each pair, no release control, 20 other seeds, against the
PMs as given (lots; CT h):

| intervals | 180 days | 360 days | 540 days |
| --- | --- | --- | --- |
| x 3 / x 6 | +135 +/- 34; -29.1 | +271 +/- 38; -64.0 | +449 +/- 43; -101.2 |
| x 6 / x 18 | +152 +/- 31; -31.5 | +292 +/- 35; -70.2 | +483 +/- 41; -108.0 |
| x 6 / x 36 | +160 +/- 29; -32.0 | +300 +/- 34; -71.8 | +482 +/- 29; -108.0 |
| no PM | +157 +/- 33; -31.5 | +316 +/- 28; -73.1 | +496 +/- 28; -113.1 |

Each half year adds 135 to 190 lots, the last no fewer than the first. The
search was heading for no PM at all, and x 3 / x 6 already has most of it.
The reason is the spec's numbers: a PM takes 17 to 68 h, a repair 3.4 h on
average. On one seed over 180 days the 7 tools fail about 270 times
instead of 152, and are up 96 % of the time instead of 83 %. So it rests
on how long a repair takes; on 360 days, 10 seeds, with these two types'
repairs longer:

| repair, mean h | x 3 / x 6, lots | no PM, lots |
| --- | --- | --- |
| 3.4 (as given, 20 seeds) | +271 +/- 38 | +316 +/- 28 |
| 10 | +739 +/- 84 | +805 +/- 61 |
| 20 | +1,182 +/- 178 | +1,462 +/- 139 |
| 40 | +613 +/- 224 | +737 +/- 226 |
| 67 | -191 +/- 313 | -378 +/- 289 |

The PMs pay again only when a repair takes somewhere between 40 and 67 h.
The failure model here (Weibull 3, PMs as good as new, 3 % scrap) is made
up, and it knows no failure that damages the tool or drifts the product:
check those before stretching a real PM.

## The search: `wafertwin break-even`

`wafertwin break-even SPEC [--types A,B [--together]] [--pm-factor F]
[--objective ..] [--seeds N]` (Rust `wafertwin_cli::break_even`, Python
`_engine.break_even`) finds that repair time: how long an equipment
type's repairs must take on average for its PMs to pay. The line runs on
the same seeds with the PMs as given and without them (or with their
intervals times F); the repair time doubles from the given one (or
halves) until the better line changes, then the search narrows it down
to 10 % (`--tolerance`). The break-even is that of the means; next to it
stand the longest repair tried at which fewer PMs are clearly better and
the shortest at which the PMs clearly are (95 %, paired by seed; the
search steps on outwards, up to 4 times the break-even, until it has
both). Set a fab's own repair time against that range. A type whose PMs
prevent nothing in the model (no wear-out, or nothing restored; no drift
or monitoring) is named without a run. HVLM as above (Weibull 3, PMs as
good as new, 95 % of the release plan), Planar_FE_77 / 79 with PMs or
none, by lots shipped, 10 seeds, repairs 3.4 h as given:

| types | scrap | days | no PM, lots as given | PMs pay from | clearly not up to | clearly from |
| --- | --- | --- | --- | --- | --- | --- |
| both together | 3 % | 360 | +315 +/- 39 | 55 h | 27 h | 64 h |
| both together | 0 | 180 | +145 +/- 42 | 53 h | 38 h | 108 h |
| both together | 10 % | 180 | +97 +/- 37 | 58 h | 27 h | 108 h |
| Planar_FE_77 | 3 % | 180 | +144 +/- 50 | 50 h | 38 h | 108 h |
| Planar_FE_79 | 3 % | 180 | +62 +/- 51 | 57 h | 27 h | 76 h |

The first row agrees with the table above (between 40 and 67 h). The
differences between the rows are far inside their ranges: neither the
scrap rate nor taking the types apart moves the answer visibly. PMs
that fall due at once raise it: on a small line with three tools of a
type (2 h PM every 40 h, a failure every 60 h without) they pay from
5.9 h of repair when all three stop together, and from 0.8 h with
`--pm-stagger`, by cycle time: one tool in a PM leaves the lots to the
others, a failure stops the lot it has.

## Other equipment models: `--case`

`--case NAME=EQUIPMENT.json` (repeatable) makes the same comparison with
other equipment, at that equipment's own repair times, and says whether the
answer holds in every case: for what a log leaves open, see
`--equipment-range` of [`wafertwin fit`](failure-fit.md#the-repair-model).

## Failures that damage the tool

Failures that damage the tool (`major_failure`) can turn the answer. The
same two types over 360 days, 10 seeds, 3 % scrap, lots against the PMs as
given; the last two rows have about as many major failures without PMs as
the two above them (41 to 47 a run), but only on tools past 120 h of age:

| major failures | repair | mean repair without PMs | PMs x 3 / x 6 | no PM |
| --- | --- | --- | --- | --- |
| 3 % of failures | 1 week | 8 h | +571 +/- 121 | +588 +/- 162 |
| 10 % | 1 week | 20 h | +784 +/- 283 | +933 +/- 317 |
| 10 % | 2 weeks | 37 h | +396 +/- 348 | +423 +/- 486 |
| 28 % past 120 h | 1 week | 20 h | +241 +/- 368 | +247 +/- 292 |
| 28 % past 120 h | 2 weeks | 37 h | -861 +/- 715 | -1,080 +/- 615 |

Damage at random is no more than a longer mean repair, and agrees with the
break-even above. Damage that comes with wear is what the PMs prevent: the
gain is gone at a week of repair, and at two weeks the rarer PMs clearly
lose, at a mean repair well short of the 55 h. So a break-even in mean
repair hours holds only when long repairs do not come with the tool's age;
look in the repair log at how long the tool had run before its long ones.
The numbers are made up here too.

A log cannot show what happens to tools older than its PMs let them get,
so a search that stretches or drops PMs relies on a guess there.
`--max-stretch X` (`tune-pm`, `tune-joint`; Rust `PmTuning.max_stretch`,
py `max_stretch=`) allows no PM interval by time or wafers longer than X
times the spec's: longer factors, and 0 (no PMs), are tried at X instead.
`tune-joint` counts from the spec over all its rounds. What a short
stretch gives, same line, days and seeds (200-209), lots and cycle time
against the PMs as given, with the last row of the table above beside it:

| PM intervals (77 / 79) | no major failures, lots | CT, h | 28 % past 120 h, 2 weeks, lots | major failures more (given: 16.1) |
| --- | --- | --- | --- | --- |
| x 1.25 | +194 +/- 44 | -36.2 +/- 11.7 | -370 +/- 464 | +5.4 |
| x 1.5 | +216 +/- 49 | -42.0 +/- 11.6 | -492 +/- 416 | +8.8 |
| x 2 | +255 +/- 40 | -59.3 +/- 8.6 | -545 +/- 596 | +12.5 |
| x 3 / x 6 | +271 +/- 49 | -70.2 +/- 7.9 | -861 +/- 715 | +20.0 |
| none | +315 +/- 39 | -77.7 +/- 6.2 | -1,080 +/- 615 | +26.2 |

A quarter longer already gives 62 % of the lots that dropping the PMs
gives, and on average a third of the loss if the damage is there. It is
a smaller bet, not a safe one: these tools pass 120 h with the PMs as
given too, so every stretch adds major failures. After such a step the
log reaches a little further, and `wafertwin fit` can look at the
repairs again before the next one.
