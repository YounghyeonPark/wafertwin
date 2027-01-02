# What to improve

`wafertwin improve`: levers alone, in combination, and built into a set.

## In short

**Use it when:** You have money for a few changes and ask which.

```bash
wafertwin improve SPEC --pm-stagger --seeds 10 --greedy 5 --confirm-seeds 20
```

- Few changes count: on HVLM a tool more gains clearly in 4 of 106 types.
- Gains on different groups add up, on one group they overlap.
- Halving PM or setup times often does what a tool does, and is the better buy at the (made-up) prices here.
- Search over the horizon you plan for: the best set of a year is not that of 90 days.

## Levers alone: `wafertwin improve`

`wafertwin improve SPEC [--types A,B] [--levers tool,setups:F,repairs:F,failures:F,scrap:F,pm:F,split:N:H,merge:W:H,cover:G,alike] [--combo T=L+T=L]... [--greedy N [--rerank K] [--cost [T=]L=C]... [--budget B] [--budgets B,..] [--worths W,..] [--refine N [--refine-seeds K]] [--tune workload|conwip] [--confirm-seeds M]] [--seeds N [--max-seeds K]]`
(Rust `wafertwin_cli::improve_line`, Python `_engine.improve`) weighs
improvements as `downtime` prices causes: one tool more in each group
of a type (`tool`: it stands where the group's last tool does, so the
layout and the rails stay, and draws its own random numbers) or the
type's setup times times F (`setups:F`, without `:F` 0.5: matrix and
steps; states still change, campaigns stay), its mean repair time
(`repairs:F`, the spread scales with it) or its PM durations and their
offsets (`pm:F`; F above 0 for both; default: all four at 0.5), its
failures (`failures:F`) or the lots they scrap (`scrap:F`), each
type in turn on the
same seeds; per lever and type the cycle time saved and the lots added,
paired, most cycle time first. With `--pm-stagger` a group's PMs
spread over one tool more. HVLM 90 days, staggered, 10 seeds (as given
3,030 / 715.5 h), the implanters:

| type | tools | a tool more: CT saved h | setups x 0.5 | setups x 0 |
| --- | --- | --- | --- | --- |
| Implant_132 | 8 | +4.8 +/- 2.6 | +6.3 +/- 3.3 | +11.9 +/- 3.4 |
| Implant_91 | 6 | +4.7 +/- 2.4 | +4.6 +/- 2.2 | +8.8 +/- 3.2 |
| Implant_128 | 10 | +3.7 +/- 2.2 | +5.4 +/- 3.5 | +7.5 +/- 2.0 |

Halving the setups gains about what a ninth, seventh or eleventh tool
does (on Implant_132 and _128 more), removing them twice that; lots
added +9 to +29, intervals +/- 12 to 23. Setups x 0 differs from
`downtime --causes setups` (+10.4 / 8.5 / 8.3 h) because the campaigns
stay. A tool more on every type (106 cases, 8 min): only four gain
clearly, Planar_FE_77 (2 tools, the costliest PMs when spread) +10.5
+/- 3.3 h and the three implanters; the other 102 lie within their
intervals of 0 (-1.9 to +2.2 h). In this line a tool helps only
where a group of few tools loses much of its time; elsewhere capacity
is no lever, as release control and the PM spread showed. Under FIFO
on the mini fab with LITHO setups a furnace more costs 5.5 +/- 5.4 h:
it feeds the setup-bound LITHO in another order.

Shorter PMs and repairs, same 10 seeds:

| type | a tool more | PMs x 0.5 | repairs x 0.5 | setups x 0.5 |
| --- | --- | --- | --- | --- |
| Planar_FE_77 | +10.5 +/- 3.3 | +9.0 +/- 4.1 | +2.8 +/- 2.1 | - |
| Implant_132 | +4.8 +/- 2.6 | +2.6 +/- 3.8 | +1.0 +/- 2.6 | +6.3 +/- 3.3 |
| Implant_91 | +4.7 +/- 2.4 | +2.2 +/- 3.3 | +0.3 +/- 3.3 | +4.6 +/- 2.2 |
| Implant_128 | +3.7 +/- 2.2 | +3.2 +/- 3.0 | +1.2 +/- 3.2 | +5.4 +/- 3.5 |

On Planar_FE_77 halving its PMs gains about what a third tool does; on
the implanters the setups are the lever, PMs and repairs come after.
Over all 105 types with PMs or failures (210 cases, 17 min): PMs x 0.5
gains clearly on three (Planar_FE_77, Implant_128 +3.2 +/- 3.0,
WE_FE_83 +2.4 +/- 2.0), the single types summing to 46.7 h (all PMs
cost 103.2 h); repairs x 0.5 only on Planar_FE_77, summing to 15.0 h
(all failures 55.0 h). The other rows lie within their intervals of
0: one lever on one type moves this line little, except on the few
groups named here.

## Combinations

`--combo TYPE=LEVER+TYPE=LEVER` (repeatable; Rust
`ImproveOptions.combos`, `parse_combo`, `Combo`; py `combos=[...]`)
pulls its levers together and runs each part alone too (without
`--types`/`--levers` only the parts): the combination's gain, the sum
of its parts' and, per seed, together minus parts (above 0 the levers
help each other, below 0 they overlap). Same 10 seeds:

| together | CT saved h | lots | parts alone | together minus parts |
| --- | --- | --- | --- | --- |
| Planar_FE_77 PMs x 0.5 + three implanters' setups x 0.5 | +26.9 +/- 2.1 | +80.6 +/- 18.8 | +25.2 | +1.7 +/- 9.6 |
| a tool more on Planar_FE_77 and the three implanters | +22.4 +/- 4.8 | +72.9 +/- 19.9 | +23.6 | -1.2 +/- 6.4 |
| three implanters' setups x 0.5 | +15.6 +/- 2.7 | +49.7 +/- 10.8 | +16.2 | -0.6 +/- 5.8 |
| Planar_FE_77 a tool more + PMs x 0.5 | +10.3 +/- 4.3 | +33.4 +/- 16.3 | +19.4 | -9.2 +/- 4.5 |
| Implant_132 a tool more + setups x 0.5 | +9.5 +/- 3.8 | +29.2 +/- 23.5 | +11.1 | -1.7 +/- 3.4 |

Levers on different groups add up; on one group they overlap: with a
third tool Planar_FE_77 no longer waits, and halving its PMs adds
nothing (10.3 h, the tool alone 10.5). Without new tools, halving
Planar_FE_77's PMs and the implanters' setups saves 26.9 h (3.8 %) and
ships 81 lots more (2.7 %); together the interval is narrower than any
part's, as the noise of separate runs does not add.

## A greedy set

`--greedy N` (Rust `ImproveOptions.greedy`, `GreedyStep`,
`Improvement::greedy_set`; py `greedy=N`) builds a set of at most N
levers from those clear alone (95 % interval above 0), most gain first:
each is pulled on top of the set so far and runs on the same seeds
(the set's runs are not run again); it stays only when what it adds is
clear of 0. Same 10 seeds, all 106 types and the four levers (325
cases, then 11 steps; 17 min on 32 threads):

| step | lever | adds h | set saves h | lots |
| --- | --- | --- | --- | --- |
| kept | Planar_FE_77 a tool more | +10.5 +/- 3.3 | +10.5 | +17.8 |
| left | Planar_FE_77 PMs x 0.5 | -0.2 +/- 3.3 | | |
| kept | Implant_132 setups x 0.5 | +7.2 +/- 2.9 | +17.6 | +50.7 |
| kept | Implant_128 setups x 0.5 | +7.7 +/- 2.3 | +25.4 | +58.2 |
| left | Implant_132 a tool more | +2.0 +/- 2.3 | | |
| left | Implant_91 a tool more | +1.3 +/- 1.7 | | |
| kept | Implant_91 setups x 0.5 | +3.0 +/- 2.9 | +28.4 | +80.4 |
| kept | Implant_128 a tool more | +3.8 +/- 2.5 | +32.2 +/- 4.2 | +91.0 +/- 18.0 |
| left | Implant_128 PMs x 0.5, Planar_FE_77 repairs x 0.5, WE_FE_83 PMs x 0.5 | -0.5 to +0.5 | | |

Five levers save 32.2 h (4.5 %) and ship 91 lots more (3.0 %), two of
them tools. The order matters: the tool on Planar_FE_77 came first, so
halving its PMs (+9.0 alone, +26.9 with the implanters' setups in the
combination above) adds nothing. A lever left out by a narrow margin
(Implant_132 a tool more) may still pay; the build keeps only what the
seeds show clearly.

## Costs and budget

`--cost [TYPE=]LEVER=C` (repeatable; LEVER as `tool`, `setups`, ... or
with its factor; the most specific key wins; Rust
`ImproveOptions.costs`, py `costs={...}`) orders the build by cycle
time saved per cost (cost 0 first) and needs a cost for every lever
tried; `--budget B` (`budget`) skips a lever that would spend more than
B on the set, cheaper ones are still tried; `GreedyStep.cost`,
`Improvement::greedy_cost`. The costs below are made up (a tool 10, any
lever halving a time 2), on the five types with clear gains (18 cases):

| step | lever | cost | adds h | set saves h | lots |
| --- | --- | --- | --- | --- | --- |
| kept | Planar_FE_77 PMs x 0.5 | 2 | +9.0 +/- 4.1 | +9.0 | +15.3 |
| kept | Implant_132 setups x 0.5 | 2 | +4.9 +/- 3.2 | +13.9 | +39.4 |
| kept | Implant_128 setups x 0.5 | 2 | +6.8 +/- 2.8 | +20.6 | +60.7 |
| kept | Implant_91 setups x 0.5 | 2 | +6.3 +/- 3.1 | +26.9 | +80.6 |
| kept | Implant_128 PMs x 0.5 | 2 | +2.9 +/- 2.2 | +29.9 +/- 3.9 | +83.4 +/- 25.7 |
| left | Planar_FE_77 repairs, WE_FE_83 PMs x 0.5 | 2 each | -0.9, +0.5 | | |
| left | a tool more on the four types | 10 each | -0.4 to +3.1 | | |

For 10 the set saves 29.9 h; the unpriced build's set (two tools,
three setups: 26 at these prices) saved 32.2 h. After the cheap levers
no tool adds clearly, so budgets of 10 and 20 give the same set.

## Release control tuned on the set

`--tune workload|conwip` (with `--max-loss`, `--tolerance`; Rust
`ImproveOptions.tune`, `TunedSet`, py `tune=`, `max_loss=`,
`tolerance=`) then searches the release limit as `wafertwin tune` does,
on the same seeds, on the line as given and with the set; the set's
limit must ship on each seed what the line as given ships without
control, less the loss (paired), so the extra capacity may go to a
tighter limit. The set above, workload control, 1 % loss (3 min):

| line | trial | limit h | shipped | CT h | lead time h |
| --- | --- | --- | --- | --- | --- |
| as given | best | 192.0 | 3,023 | 709.5 | 715.2 |
| as given | tightest | 130.0 | 3,004 | 662.8 | 722.9 |
| with the set | best | none | 3,113 | 685.7 | 685.7 |
| with the set | tightest | 109.3 | 3,012 | 616.3 | 713.2 |

Lead time saved 29.6 +/- 3.6 h (paired, best vs best). The capacity
the set frees buys a tighter limit (109 h) and 93 h less cycle time at
the old volume, but the lots then wait before release: lead time is
shortest without control, shipping 90 lots more. Release control moves
the waiting out of the line; it does not shorten it.

## Over a year

Over 360 days (10 seeds, 3 min; `--horizon-h 8640 --combo ...`) the
line as given ships 16,603 lots at 1,179.4 h, its WIP growing; both
sets save more there, and their parts add up:

| lever or set | CT saved h | lots |
| --- | --- | --- |
| Planar_FE_77 a tool more | +61.1 +/- 6.8 | +338.8 +/- 30.1 |
| Planar_FE_77 PMs x 0.5 | +57.3 +/- 9.1 | +339.4 +/- 37.8 |
| Implant_91 setups x 0.5 | +9.1 +/- 3.5 | +15.9 +/- 27.2 |
| Implant_132 setups x 0.5 | +9.0 +/- 3.9 | +15.2 +/- 26.6 |
| Implant_128 a tool more | +5.9 +/- 4.4 | +35.8 +/- 22.9 |
| Implant_128 setups x 0.5 | +5.3 +/- 4.2 | +33.9 +/- 29.1 |
| Implant_128 PMs x 0.5 | +4.7 +/- 5.3 | +9.5 +/- 25.8 |
| unpriced set (two tools, three setups) | +92.6 +/- 9.3 | +421.6 +/- 35.9 |
| priced set (five halvings, 10) | +88.9 +/- 9.7 | +394.3 +/- 32.8 |

The sets save 7.9 and 7.5 % of the cycle time (4.5 and 4.2 % over 90
days) and ship 2.5 and 2.4 % more; together minus parts +2.1 +/- 9.2
and +3.4 +/- 13.0 h. Planar_FE_77 carries most of it: the planar
group's backlog grows with the horizon (planar groups ~95 % of
available time), so a tool or halved PMs there pay about six times
their 90-day gain, the implanters' setups only two to three times. Its
PM halving now matches the tool. The 90-day build chose levers that
still hold over a year, and the cheap set stays within 4 h of the
unpriced one.

But they are not the year's best. Searched again over 360 days (all
types and levers on 3 seeds, 325 cases, 27 min; then the six types with
clear gains, `--greedy 10` on 10 seeds, 15 min each), a second planar
group shows: Planar_FE_79 (5 tools) a tool more +38.8 +/- 6.0 h or PMs x
0.5 +40.4 +/- 5.7 h, ~350 lots, invisible over 90 days. Behind
Planar_FE_77 it is the next bottleneck: on top of that group's tool its
PM halving adds +66.9 +/- 8.9 h, more than alone.

| step | unpriced: lever | adds h | priced: lever (cost) | adds h |
| --- | --- | --- | --- | --- |
| 1 | Planar_FE_77 a tool more | +61.1 | Planar_FE_77 PMs x 0.5 (2) | +57.3 |
| 2 | Planar_FE_79 PMs x 0.5 | +66.9 | Planar_FE_79 PMs x 0.5 (2) | +69.1 |
| 3 | Planar_FE_79 a tool more | +9.1 | Implant_91 setups x 0.5 (2) | +7.5 |
| 4 | Implant_132 setups x 0.5 | +9.0 | Implant_132 setups x 0.5 (2) | +10.4 |
| 5 | Implant_91 a tool more | +9.9 | Planar_FE_79 a tool more (10) | +7.2 |
| 6 | Implant_132 a tool more | +6.6 | Implant_128 setups x 0.5 (2) | +9.0 |
| 7 | Implant_128 a tool more | +7.4 | Implant_91 PMs x 0.5 (2) | +7.3 |
| 8 | Implant_128 setups x 0.5 | +11.6 | EPI_38 a tool more (10) | +10.6 |
| 9 | | | Implant_128 a tool more (10) | +7.5 |
| set | five tools, three halvings (56) | +181.7 +/- 15.8 h, +1,053 lots | three tools, six halvings (42) | +185.9 +/- 14.1 h, +1,074 lots |

Both sets save about twice the 90-day sets' 89-93 h over the same year
(15.4 and 15.8 % of the cycle time, +6.3 and +6.5 % shipped); the two
planar PM halvings alone, for 4, save 126.4 +/- 14.3 h. Repairs x 0.5
add nothing once the planar groups' PMs are halved. The line as given
does not keep up over a year (its WIP grows), so gains measured on it
grow with the horizon: search on the horizon that is to be planned for.

The priced 360-day set with `--tune workload` (1 % loss, 24 min with
the build):

| line | trial | limit h | shipped | CT h | lead time h |
| --- | --- | --- | --- | --- | --- |
| as given | none | | 16,603 | 1,179.4 | 1,179.4 |
| as given | best | 192.0 | 16,934 | 876.0 | 1,148.0 |
| as given | tightest | 148.1 | 16,456 | 773.3 | 1,214.5 |
| with the set | best | none | 17,677 | 993.5 | 993.5 |
| with the set | tightest | 119.2 | 16,500 | 696.8 | 1,166.0 |

Over a year the line as given gains from control (192 h ships 331
lots more and cuts the lead time by 31 h: its WIP no longer swamps
the bottleneck), as `wafertwin tune` found before; over 90 days it did
not. With the set the best is again no control: lead time 154.5 +/-
11.4 h shorter than the given line's best, 1,074 lots more than
without control. The tightest limit holds the old volume at 697 h
cycle time but 1,166 h lead time. The set's cycle time comes out
117.5 +/- 8.9 h longer than the controlled given line's: that line
waits before release instead.

Does the set's line keep up? Releases are fixed by the spec (about
1,716 lots a month, 5,151 in 90 days), so the WIP at the end is
released minus shipped. The same set over 90 to 360 days (5 seeds,
`--combo`, 10 min):

| days | given: shipped | WIP | shipped that quarter | set: shipped | WIP | shipped that quarter |
| --- | --- | --- | --- | --- | --- | --- |
| 90 | 3,033 | 2,118 | 3,033 | 3,199 | 1,952 | 3,199 |
| 180 | 7,488 | 2,812 | 4,456 | 7,853 | 2,447 | 4,654 |
| 270 | 12,041 | 3,409 | 4,553 | 12,728 | 2,722 | 4,875 |
| 360 | 16,602 | 3,998 | 4,561 | 17,688 | 2,912 | 4,960 |

The line as given ships 88.5 % of each quarter's 5,150 releases once
full: its WIP grows by ~590 lots a quarter without end, and the cycle
time with it (712 -> 1,180 h). With the set the growth slows (+495,
+275, +190) and the last quarter ships 96.3 %; it has not levelled off
within the year. About 4 % more capacity at the next bottleneck, or
release control, would be needed to hold the WIP.

## On top of a set: `--base`

`--base TYPE=LEVER+TYPE=LEVER` (Rust `ImproveOptions.base`, py
`base="..."`) pulls a set first: the line as given is then the spec's
with it, and every gain, combination, build and tuning is measured on
it, so the next bottleneck behind a chosen set shows. On the priced
360-day set (all types and levers on 3 seeds, 41 min with 12 threads)
no lever stands out: the largest, Implant_90 a tool more, +16.8 +/-
15.5 h; nearly every interval holds 0. The eight types on top, 10
seeds, `--greedy 10` (13 min):

| step | lever | adds h | set saves h | lots |
| --- | --- | --- | --- | --- |
| kept | Dielectric_FE_130 a tool more | +16.0 +/- 6.9 | +16.0 | +80.5 |
| kept | Planar_BE_75 PMs x 0.5 | +11.7 +/- 4.2 | +27.8 | +137.8 |
| left | Dielectric_FE_130 PMs x 0.5 | -0.4 +/- 6.3 | | |
| kept | Implant_90 a tool more | +11.0 +/- 7.3 | +38.8 | +186.0 |
| left | Planar_BE_75 a tool more | -1.9 +/- 3.7 | | |
| kept | Planar_FE_77 a tool more | +8.7 +/- 2.9 | +47.4 +/- 8.6 | +206.3 +/- 45.9 |
| left | Planar_FE_77 PMs x 0.5 | -2.7 +/- 5.0 | | |

Four levers more save 47.4 h (4.8 % of the set's 993.5 h) and ship
206 lots more (1.2 %): a quarter of the first set's gain for three
tools and a halving. The shortfall is spread over many groups now;
release control, not another tool, is the lever left for the WIP.

But control does not hold it either. `--base` (the priced set)
`--types` the four `--levers tool,pm --greedy 10 --tune workload`
(10 seeds, 14 min; the build keeps the same four):

| line | trial | limit h | shipped | CT h | lead time h |
| --- | --- | --- | --- | --- | --- |
| priced set | best | none | 17,677 | 993.5 | 993.5 |
| priced set | tightest | 154.6 | 17,520 | 851.5 | 1,014.9 |
| + four levers | best | none | 17,884 | 946.0 | 946.0 |
| + four levers | tightest | 618.4 | 17,604 | 797.1 | 976.1 |

On both lines no limit gives the shortest lead time (47.4 +/- 8.6 h
less with the four levers); the tightest limit takes 142 and 149 h off
the cycle time but adds 21 and 30 h to the lead time. (The two limits are in
hours of work per tool at the default bottleneck, the group of the
highest planned utilization, which the added tools change.) With
20,600 lots released in the year and 17,884 shipped, ~2,700 lots are
still in the line or waiting at its end: the release plan stays above
what the line ships, and a limit only moves the excess in front of
the line.
