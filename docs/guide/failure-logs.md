# Several logs, tools in use, tools unlike

Joining logs, ages at their start, tools taken out and tools that fail more often.

## In short

**Use it when:** There are several logs, or the tools were in use before the log began.

```bash
wafertwin fit 2024.parquet --then 2025.parquet --in-use
```

- Years of one fab are one log: join them with `--then`. Apart, a shape of 3 came out as 2.09.
- Tools in use count as new unless you say otherwise; `fit` warns when they do not look new.
- Tools taken out of service and tools that fail far more often hide the wear of the others. `fit` names both; give `--service` and use `--set-apart`.

## Several logs

More failures come from more logs. `wafertwin fit` takes several, years or
fabs with the same equipment types, and fits one model per key to the tools
of all (Rust `FailureLog`, `fit_failures_in`, `fit_logs`; Python
`fit_failures(events, more_logs=[...])`, also `select_failure_models` and
`down_times`):

```bash
wafertwin fit 2024.parquet 2025.parquet other-fab.parquet --spec fab.json \
  --major-mttr-of Planar_FE_77=336 --equipment-out seen.json --equipment-range
```

A tool belongs to its log: the same id in two logs is two tools, each new
at its first event there. A year that carries on where another ended is
joined to it by `--then` (below). `--key-of` is given once, or once per log when
the fabs name their tools differently. A Parquet or JSONL file is read event
by event and only failures, repairs and PMs are kept, so memory no longer
grows with the log.

One model for all is wrong where the logs differ, so each key is tested
(`FailureFit::agreement`): the failures of each log against those the common
model expects for the ages its tools ran through, and the repair hours of
the logs against each other. Where a p-value is below `--alpha` the logs are
listed. With 106 keys about five say so by chance: on pooled HVLM logs of
one model 6.0 % (failures) and 4.1 % (repairs) did. The first test sees how
often tools fail, not another shape at the same number of failures.

The second hardly sees a few long repairs that come for another reason, so
failures that damage the tool have a test of their own (`majors_p`): the
likelihood ratio of a probability and start age per log against one of each
for all, its distribution drawn from the common fit at the ages seen. Logs
whose tools reach other ages, by other PMs say, do not count as different
for that (the repair hours then do differ, and their test says so). The
360-day HVLM logs below in pairs, the two planar types, p below 0.05:

| pairs of logs | major failures | repair hours |
| --- | --- | --- |
| both at random or both by wear | 6 of 112 | 2 of 112 |
| one of each | 117 of 127 | 31 of 128 |

With two or four logs of each kind it found every mix (40 of 40). A high
p-value still does not prove that logs belong together: with a handful of
major failures only a large difference shows.

The planar decision again, eight 360-day logs of each kind fitted in twos,
in fours and all together, 336 h given, 20 seeds each (single logs: 10):

| logs together | at random: lots between the ends | past 120 h | fitted values alone: right / wrong way / not clear, both kinds |
| --- | --- | --- | --- |
| 1 | 973 | 1,660 | 6 / 0 / 10 |
| 2 | 904 | 1,428 | 5 / 0 / 3 |
| 4 | 645 | 1,093 | 2 / 0 / 2 |
| 8 | 494 | 696 | 2 / 0 / 0 |

With eight logs (207 and 121 major failures) both ends have the sign of the
true model for the first time, and 80 seeds settle it: dropping the PMs
ships +722 +/- 130 / +515 +/- 137 / +250 +/- 143 lots (low / fitted / high)
where damage comes at random, and -301 +/- 220 / -716 +/- 214 /
-1,155 +/- 227 where it comes with wear. The answer holds in all cases, for
one pool of each kind. Without the repair hours given, eight logs do not do
it: the ends still disagree (+658 / -272 and +136 / -937).

## Logs that carry on

Logs of one fab, year after year, are one log cut in pieces.
`--then EVENTS` (repeatable; Rust `FailureLog::then`, Python `carry_on=[1]`,
the numbers of the logs in `more_logs` that carry on the one before) joins
them again:

```bash
wafertwin fit 2024.parquet --then 2025.parquet other-fab.parquet
```

Its tools keep their age, a repair or a PM under way goes on, and a tool
that a log does not show had no event in it. One that ends a log broken
down and is up in the next was repaired at a time not known and starts as
new. The minutes go on or count from 0 again. A log that overlaps the one
before, or starts later than a day and three times the longest quiet time in
the two after its end, is refused. The pieces stay logs of their own in the
tests above, so a year in which tools failed or were repaired differently
still shows.

Joined, the pieces give the fit of the log not cut; as separate logs they do
not. Ten synthetic tools that fail every five months (Weibull shape 3, no
PMs), five logs of a year, 300 runs:

| five years fitted | shape (median, true 3) | 95 % interval holds it | scale / true |
| --- | --- | --- | --- |
| as one log, or joined | 3.02 | 288 of 300 | 1.00 |
| as separate logs | 2.09 | 2 of 300 | 0.89 |

Joined, the test of the failures between the years flags 15 of 300 (5 %).
Tools that fail often lose little age at a cut, but long repairs: the 16
HVLM year logs above, their five planar types (a failure every 106 h) cut into
months. The shape stays 3.01 in all three fits:

| | repairs seen | major failures' probability, at random (true 10 %) | past 120 h (true 28 %) |
| --- | --- | --- | --- |
| the year, or its months joined | 10,314 | 10.2 % | 28.4 % |
| months as separate logs | 8,930 | 7.0 % | 16.7 % |

A repair of two weeks often runs over the end of a month, and the longest
are the major ones.

A failure as a tool's first event in a log is left out of the fit since
then, as its age is not known. It counted as a failure at age 0, which
drove the shape to its lower bound 0.05: this struck logs that list only
failures and repairs and begin while the tools run (simulated ones begin
with every tool's state).

## Tools in use when the log begins

A fab's first log begins with tools in use, too, and a tool taken as new
there fails too young. Give the ages where they are known, hours run since
the last repair where the log begins (`--start-ages AGES.json`, tool id ->
hours, once or per log; Rust `FailureLog::aged`, Python `start_ages=`).
`--in-use` (`FailureLog::in_use`, `in_use=True`) says that the other tools'
ages are not known: what a tool did is then left out up to its first repair,
or its first PM where the restoration is given as 1, and
`failures_left_out` counts the failures lost with it. A year of tools
after three years of use, no PMs, Weibull shape 3, 300 runs:

| tools, hours between failures | taken as | shape (median) | 95 % interval holds 3 | its width | failures fitted |
| --- | --- | --- | --- | --- | --- |
| 10, 3,600 h | new | 2.04 | 100 | 1.32 | 24 |
| | ages given | 3.10 | 284 | 1.94 | 24 |
| | in use | 3.18 | 272 | 2.56 | 14 |
| 40, 3,600 h | new | 1.96 | 0 | 0.63 | 96 |
| | ages given | 3.01 | 286 | 0.94 | 96 |
| | in use | 3.06 | 285 | 1.21 | 56 |
| 10, 500 h | new | 2.80 | 225 | 0.67 | 167 |
| | ages given | 3.03 | 285 | 0.72 | 167 |
| | in use | 3.03 | 286 | 0.73 | 157 |

More tools do not mend it: the interval closes around the wrong shape. The
price of not knowing the ages is about one failure a tool, which matters
where a log holds two or three of each; with 14 failures left the interval
is a little too narrow as well (272 of 300). At shape 1 age does not matter,
and all three hold it.

Without either option the tools count as new, and `wafertwin fit` warns when
they do not look it. Per key it compares the likelihood of one common age at
the start with that of age 0 (`FailureFit::start_p`, with 8 failures or
more), and combines the keys by Fisher's method (`Fitted::start_p`, Rust and
Python `combined_start_p`), as it is the log that begins with tools in use.
A year's log of one key, 400 runs, `start_p` below 0.05:

| tools, hours between failures | shape | new tools | after 3 years of use |
| --- | --- | --- | --- |
| 10, 3,600 h | 1 | 5 % | 6 % |
| 10, 3,600 h | 2 | 7 % | 70 % |
| 10, 3,600 h | 3 | 6 % | 94 % |
| 40, 3,600 h | 3 | 6 % | 100 % |
| 10, 500 h | 3 | 6 % | 98 % |
| 10, 1,500 h, PM each 700 h takes half the age | 3 | 4 % | 63 % |
| 10, 1,500 h | 0.7 | 6 % | 34 % |

At shape 1 there is nothing to see and nothing to mend. On 16 HVLM logs, 30
equipment types each, the keys together warned of none from the first day on
and of all 16 second halves that open with the state of each tool. The harm
is small there, as tools fail every 106 h: median shape 2.94 against 3.02
with `--in-use` (true 3), so a warning says that tools were in use, not how
much it matters. Logs without an opening state start each tool at its first
failure or PM and lose nothing.

## Tools taken out of service

A tool also counts as running, and as not failing, until the log ends. One
that was taken out earlier makes the group look better than it is, and one
that came later should not count before. `--service SERVICE.json` (`FailureLog::serving`,
`service=`; `{"ETCH-03": {"from_h": 2000, "to_h": 9000}}`, hours of the
log, either end may be left out, one file or one per log) gives those times:
a tool brought in starts as new unless `--start-ages` gives its age. Three
years of 10 tools, three of them taken out at a random time, 300 runs, median
fit:

| hours between failures, shape | | shape | scale / true | 95 % interval holds the shape |
| --- | --- | --- | --- | --- |
| 3,600 h, 3 | to the log's end | 1.54 | 1.21 | 0 |
| | `--service` | 3.07 | 1.00 | 276 |
| 3,600 h, 1 | to the log's end | 0.89 | 1.13 | 241 |
| | `--service` | 1.02 | 1.00 | 287 |
| 500 h, 3 | to the log's end | 1.13 | 1.13 | 0 |
| | `--service` | 3.02 | 1.00 | 291 |

Three tools forgotten hide the ageing altogether, so `wafertwin fit` names
the tools that fell silent (`Fitted::silent`, Rust and Python
`silent_tools`): up, without an end given, and without any event for a day or
more, for at least twice their own longest gap, and for longer than chance
leaves among that many tools (`--alpha`). It is only a notice: whether a
tool was taken out or stood idle the log cannot say, and the fit stays as it
is until the times are given. With an event every 12 h it named 2,652 of the
2,700 tools taken out above and none of the others. No tool was named
in whole simulated logs (mini fab, 60 days, 10 seeds; a generated fab of 251
tools, 30 days, 4 seeds), nor in 16 HVLM logs of a year that hold only
failures, repairs and PMs (23,088 tools). With 1 tool in 20 taken out of those
at half-time it named 795 of the 1,115 that were up then: a tool with
few events is missed.

To give the times, start from `--service-draft DRAFT.json` (`service_draft`,
`SilentTool::to_h`; Python `{s.tool: (None, s.to_h) for s in silent}`): it
writes the silent tools as taken out at their last event, with the times
already given. Delete the tools that only stood idle and give the file back
to `--service`. The fit that writes the draft does not use it, several logs get a file
each, and a file that is there is never written over. The last event is late
enough an end. Same three years, 300 runs, three of 10 tools out, the draft
given back as it is for those it names:

| hours between failures, shape | events | named, of 900 | shape: to the log's end | true end | draft | 95 % interval holds the shape: true end | draft |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 3,600 h, 3 | each 12 h | 899 | 1.54 | 3.08 | 3.07 | 276 | 276 |
| 500 h, 3 | each 12 h | 892 | 1.14 | 3.02 | 3.02 | 283 | 283 |
| 500 h, 3 | failures and repairs only | 895 | 1.13 | 3.01 | 3.01 | 294 | 294 |
| 500 h, 1 | failures and repairs only | 880 | 0.83 | 1.00 | 1.00 | 278 | 277 |
| 100 h, 1 | failures and repairs only | 852 | 0.83 | 1.00 | 1.00 | 289 | 289 |

The scale comes out at most 0.8 % shorter than with the true end. Tools the
notice misses stay in the fit to the log's end: here they were given their
true end.

## Tools that do not fail alike

Tools of one type that do not fail alike hide the ageing as well: the short
lives are those of the bad tools, the long ones those of the good, which looks
like failures at random. `FailureFit::tool_spread` gives each tool a failure
rate of its own around the common one (gamma distributed) and holds the
p-value of "all alike", how far the rates spread, and the shape of a single
tool. Apart from that, `wafertwin fit` names the tools that fail more often
than the others of their key (`Fitted::often`, Rust and Python
`frequent_failers`: the binomial chance of so many of the key's failures,
corrected for the number of tools in the whole fab). A year's log, 300 runs,
median shapes; "holds" counts the 95 % intervals with the true shape in them:

| tools, hours between failures, shape | that differ | p < 0.05 | shape (holds) | of a single tool (holds) | bad tools named | runs with another named |
| --- | --- | --- | --- | --- | --- | --- |
| 10, 900 h, 1 | none | 8 | 1.00 (287) | 1.01 (285) | | 13 |
| 10, 900 h, 3 | none | 10 | 3.02 (283) | 3.04 (284) | | 20 |
| 40, 900 h, 3 | none | 10 | 3.02 (286) | 3.03 (288) | | 18 |
| 10, 3,600 h, 3 | none | 7 | 3.10 (281) | 3.26 (279) | | 19 |
| 10, 900 h, 1 | one, hazard x 4 | 296 | 0.87 (133) | 1.00 (286) | 300 of 300 | 0 |
| 10, 900 h, 3 | one, x 4 | 184 | 2.78 (250) | 2.97 (288) | 278 of 300 | 6 |
| 10, 900 h, 3 | one, x 30 | 300 | 2.01 (0) | 2.91 (283) | 300 of 300 | 1 |
| 10, 900 h, 3 | two, x 30 | 300 | 1.68 (0) | 2.96 (287) | 600 of 600 | 0 |
| 40, 900 h, 3 | two, x 10 | 300 | 2.67 (45) | 2.93 (278) | 600 of 600 | 6 |
| 10, 3,600 h, 3 | one, x 30 | 253 | 2.03 (81) | 2.68 (284) | 300 of 300 | 2 |
| 10, 900 h, 3 | all, by +/- 50 % | 211 | 2.65 (187) | 2.98 (292) | | |

At shape 3 a hazard x 30 is a life of a third. On 16 HVLM logs of a year,
whose tools of a type are alike, none of 16,624 tools was named and 29 of 1,616
keys had p < 0.05 (1.8 %: the test is on the careful side). A bad tool also
bends what the PMs seem to restore, so the restoration is fitted again along
with the spread (`ToolSpread::restoration`), unless it is known. The same
tools with a PM each 700 h that takes half the age, 300 runs:

| tools, shape | that differ | restoration: fit, single tool | shape (holds) | of a single tool (holds) | with the fit's restoration |
| --- | --- | --- | --- | --- | --- |
| 10, 3 | none | 0.50, 0.49 | 3.04 (279) | 3.06 (279) | 3.06 (276) |
| 10, 3 | one, hazard x 4 | 0.54, 0.50 | 2.78 (270) | 2.97 (291) | 2.97 (290) |
| 10, 3 | one, x 30 | 0.74, 0.49 | 1.92 (0) | 2.86 (282) | 2.67 (232) |
| 40, 3 | two, x 10 | 0.56, 0.49 | 2.63 (87) | 2.89 (278) | 2.90 (282) |
| 10, 1 | one, x 4 | 0, 0.79 | 0.86 (140) | 0.99 (278) | 0.99 (287) |

At shape 1 a restoration changes nothing, so any value fits there. The fit
itself and the PM plan stay those of all tools together, unless `--set-apart`
(`FitOptions::set_apart`, `FitRun::set_apart`, `set_apart=0.05`) gives each named
tool a key of its own (`ETCH/ETCH-03`), and fits and plans the others without it,
until no more are named. One tool says little about what a PM restores, so that
is taken from the others, whose PM it is. PMs planned from a year's log (shape 3,
900 h between failures, repair 24 h, PM 2 h that takes half the age, done each
700 h so far), and how long the tools are then really down, 200 runs, gain
paired:

| tools | bad ones | down, one plan | `--set-apart` | gain | best possible | bad tools: one plan, `--set-apart` |
| --- | --- | --- | --- | --- | --- | --- |
| 10 | none | 1.602 % | 1.603 % | -0.001 +/- 0.001 | 1.563 % | |
| 10 | one, hazard x 4 | 1.73 % | 1.72 % | 0.01 +/- 0.03 | 1.65 % | 2.8, 2.6 % |
| 10 | one, x 30 | 2.12 % | 1.92 % | 0.20 +/- 0.02 | 1.88 % | 6.8, 4.9 % |
| 10 | two, x 30 | 2.60 % | 2.25 % | 0.35 +/- 0.03 | 2.20 % | 6.7, 4.9 % |
| 40 | two, x 30 | 1.83 % | 1.73 % | 0.10 +/- 0.00 | 1.72 % | 6.7, 4.8 % |

The gain is all on the bad tools, whose best PM comes three times as often (68
against 200 h). The others' plan hardly moves: a shape too low and a
restoration too high cancel out in it. With a restoration of its own the bad
tool got no PM in 37 of 209 cases, now in 3. A plan mends nothing, though: a
tool with a third of the life wants its cause found. `--equipment-out` writes
the others' model for the type and, from one log, a model of its own for each
tool set apart ([`tools`](equipment.md#tools-unlike-their-type)); Python `analytics.apply_fit(eq, fit, apart=..)`.
`--with-plans` (Rust `planned_equipment`) puts the planned PM intervals into
both, or takes out the PMs by time where none pays, and the file then goes
into the line with `--equipment`:

```bash
wafertwin fit log.parquet --spec fab.json --set-apart --equipment-out seen.json --with-plans
wafertwin improve fab.json --equipment seen.json --levers alike --pm-stagger
```
