# Failures, maintenance and drift

What an equipment type's failure, PM and process-drift models do in the simulator.

## In short

**Use it when:** You describe how tools fail, are maintained and drift.

```bash
wafertwin run SPEC --pm-stagger
```

- A PM prevents failures only if it says so: with `restoration`, `as_good_as_new` or a drift it resets. Without, it is downtime alone.
- Maintenance on condition alarms cuts the example's failures from 68 to 17 and its cycle time from 13.4 to 12.5 h.
- PMs that restore half the tool's age or less never paid on the mini fab.
- Drift makes rework, and run-to-run control (APC) takes most of it back.

## Failures

Reliability and sensors are part of each equipment type in the fab spec:

```json
{
  "id": "ETCH", "name": "Plasma etcher", "footprint_m": [2.5, 3.5],
  "mtbf_h": 150, "mttr_h": 4, "failure_dist": "weibull", "weibull_shape": 1.8,
  "degradation_window_h": 12,
  "sensor_template": "etch",
  "sensors": [{"id": "endpoint_oes", "name": "Endpoint OES intensity", "unit": "a.u.",
               "level": {"PROD": 850, "IDLE": 0}, "noise_std": 12,
               "drift_to_failure": -180, "low_limit": 720, "drift_states": ["PROD"]}]
}
```

The simulator breaks tools down at random (calendar-time MTBF, sampled per
tool from a reproducible seed); a batch in process resumes after repair.
With an equipment type's `scrap_on_failure` (schema 0.57.0; 0 to 1,
default 0) a failure during processing scraps the job with that
probability: each of its lots leaves the line with a `lot_scrap` event
(`value` = its wafers) and the tool is empty after the repair. A failure
in a setup, a PM or an idle tool scraps nothing, no lot is released in
its place, and the capacity plan does not allow for the loss. KPI
`lots_scrapped`, in all and per group; `wip_end` leaves scrapped lots
out, and `keep-up` and `load-curve` compare the lots shipped with those
released and not scrapped.

## Failures that damage the tool

Failures that damage the tool: with an equipment type's `major_failure`
(schema 0.58.0) a failure is a major one with `probability`, and its
repair then takes that `mttr_h` on average instead of the type's. With
`from_age_h` only failures of a tool that has run so long since a repair
or a PM that restores it can be: PMs in time then prevent the major ones.

```json
"major_failure": {"probability": 0.1, "mttr_h": 168, "from_age_h": 120}
```

The `failure` event of a major one has the repair's hours as its `value`;
KPI `major_failures` per group, `load-curve` counts them too. The
capacity plan and `plan_pm` take the mean repair over both kinds (with
`from_age_h` the share of major ones of a tool renewed by repairs alone).
The lever `repairs:F` and `break-even` scale both kinds.

## Tools unlike their type

Tools unlike their type: an equipment type's `tools` (schema 0.59.0) gives
single tools, by id, their own `mtbf_h`, `failure_dist`, `weibull_shape`,
`mttr_h`, `repair_dist`, `repair_cv`, `major_failure` or `pm` plans; what is
left out is as the type has it (a tool with its own `mttr_h` has major
failures only if they are given with it).

```json
"tools": {"ETCH-02": {"mtbf_h": 50, "pm": [{"name": "clean", "every_h": 60, "duration_h": 1}]}}
```

An id that is not one of the type's tools in the line stops the run. The
capacity plan takes all tools as like the type. Levers, `tune-pm` and
`break-even` change these tools with the others, and the lever `alike` makes
them like the others: what it is worth to find and mend the cause. HVLM,
one tool failing 8 times as often (every 21 h) in each of 12 types at once,
mended one type at a time (180 days, 95 % of the release plan, PMs
staggered, 10 seeds):

| type | tools | cycle time saved, h | lots |
| --- | --- | --- | --- |
| Planar_FE_77 | 2 | 33.5 +/- 7.7 | +192 +/- 47 |
| Dielectric_FE_130 | 4 | 6.8 +/- 4.3 | -2 +/- 23 |
| Implant_128 | 10 | 4.7 +/- 3.8 | +20 +/- 25 |
| Planar_FE_79 | 5 | 3.8 +/- 3.4 | +46 +/- 25 |

The other eight (5 with 20 tools or more) are not clear. One bad tool
counts where the group is the bottleneck and small.

## Preventive maintenance

Preventive maintenance: an equipment type's `pm` plans stop each tool for
`duration_h`, every `every_h` calendar hours (first after `first_h`) or
every `every_wafers` wafers. A PM that falls due during processing or a
breakdown starts when the tool would turn idle, and a failure that falls
during a PM waits for its end. The tool state is `PM`, and KPI
availability counts it as down time.

```json
"pm": [{"name": "weekly", "every_h": 168, "duration_h": 4, "first_h": 24},
       {"name": "chamber clean", "every_wafers": 2000, "duration_h": 1}]
```

## Condition-based maintenance

Condition-based maintenance (ADR 0007): an equipment type's `monitoring`
raises a `condition_alarm` `lead_h` before a share `recall` of its
failures. The scenario's `maintenance_policy` answers it: `predictive`
maintains the tool once its current job ends, `predictive-now` at once
(the job resumes afterwards). A maintenance takes `maintenance_h` in state
`PM` and averts the failure (a `predictive_maintenance` event); without a
policy alarms are only recorded. `kpis.json` counts `condition_alarms` and
`predictive_maintenances` per group, so policies can be compared on
failures, availability and cycle time. `predictive-pm` maintains in the
tool's next time-based PM when that comes within the lead time (one stop,
as long as the longer of the two), `predictive-defer` waits up to half
the lead while the group's queue holds more lots than tools up.

```json
"monitoring": {"lead_h": 4, "recall": 0.8, "maintenance_h": 1.5}
```
On the example (60 days, every type monitored as above) `predictive` cuts
failures from 68 to 17 and mean cycle time from 13.4 h to 12.5 h.
`false_alarms_per_week` adds alarms without a failure coming (no
`value`); a policy acts on them too, so they cost maintenance time.
`sensors.alarm_stats(events, alarms, tools)` measures recall, median lead
and false alarms per week of the synthetic sensor alarms per equipment
type, the numbers to set `monitoring` from. Mini fab, 60 days,
monitoring set from them, a 1 h PM every 12 h on every type: no policy
CT 14.95 h / availability 90.2 %, `predictive` 13.63 h / 90.9 %,
`predictive-pm` 13.46 h / 91.2 %; `predictive-defer` changes nothing
here (the queues seldom exceed the tools up).

## Process drift

Process drift and APC in the simulator (ADR 0009): an equipment type's
`drift` (`rework_per_day`, `max_rework` default 0.5, `apc` 0..1) adds
`rework_per_day` x days since the tool's last renewal (end of a repair,
PM or predictive maintenance) x (1 - `apc`) to the rework probability of
every rework loop it runs in (a step with `rework_to`; the largest drift
among the loop's tools counts, capped at `max_rework`). A loop with
`rework_to` but no `rework_probability` reworks through drift alone; the
`rework` event's value is the probability drawn with. The simulator
still knows no sensors: `apc` is the share of the drift the run-to-run
controller cancels, not a sensor's `apc`. Mini fab, 60 days, seeds 0-2,
METRO reworking 2 % back to the second LITHO step, drift 1 % a day on
LITHO, ETCH, CVD and CMP:

| case | reworks | CT h |
| --- | --- | --- |
| no drift | 35 | 13.58 |
| drift, no APC | 281 | 14.46 |
| APC 0.5 | 147 | 13.95 |
| APC 0.9 | 58 | 13.65 |
| PM 2 h every 168 h | 92 | 13.91 (no drift 13.70) |
| PM every 72 h | 58 | 13.96 (13.90) |
| PM every 24 h | 42 | 14.52 (14.49) |

Output is the same in all (1,586 lots; the line has room for the extra
passes). Without APC a weekly PM is the best of these intervals: a
daily one renews the process but costs more tool time than the reworks
it saves. APC 0.9 leaves 0.07 h of the drift's 0.88 h.

```json
{"id": "ETCH", "drift": {"rework_per_day": 0.01, "apc": 0.5}}
```

A PM plan can fall due on drift: `{"name": "clean", "at_drift": 0.05,
"duration_h": 2}` starts a PM when the tool's drift adds 5 % (with APC,
later), counted from its last repair, PM or predictive maintenance, so
a repair postpones it. Same study, 5 seeds, 2 h PMs:

| case | reworks | PMs | CT h |
| --- | --- | --- | --- |
| no PM | 298 | 0 | 14.78 |
| every 120 / 168 / 240 h | 75 / 95 / 121 | 103 / 72 / 49 | 14.13 / 14.15 / 14.17 |
| at drift 0.03 / 0.05 / 0.07 / 0.10 | 74 / 104 / 127 / 156 | 136 / 71 / 41 / 19 | 14.13 / 14.11 / 14.17 / 14.25 |
| APC 0.5, no PM | 151 | 0 | 14.20 |
| APC 0.5, every 168 h | 61 | 72 | 14.02 |
| APC 0.5, at drift 0.03 / 0.05 | 71 / 93 | 51 / 19 | 13.98 / 14.04 |

Without APC the drift trigger is as good as the best interval, no
better: the cycle time is flat between 3 and 7 % of drift (or 5 and 10
days). With APC 0.5, at 0.03 beats the weekly PM on every seed (by
0.01-0.06 h) with 51 PMs instead of 72, because it follows the slower
drift and skips PMs a repair made needless.

On SMT2020 HVLM (90 days, seeds 0-2) the 14 rework loops are all
lithography (exposure, metrology, registration; 0.5-1.8 % each, back two
steps). Drift of 1 % a day on the exposure tools (`Litho_FE_*`,
`Litho_BE_*`, which already fail about weekly and have a weekly 6.65 h
PM):

| case | reworks | litho PMs | shipped | CT h |
| --- | --- | --- | --- | --- |
| no drift | 207 | 1,451 | 2,658 | 786.7 |
| drift | 667 | 1,452 | 2,671 | 784.6 |
| APC 0.5 / 0.9 | 446 / 258 | 1,452 | 2,664 / 2,663 | 788.1 / 786.9 |
| + 1 h calibration at drift 0.01 / 0.02 | 313 / 393 | 7,536 / 4,118 | 2,690 / 2,679 | 789.5 / 785.0 |
| weekly PM at drift 0.05 / 0.07 instead | 640 / 785 | 1,235 / 833 | 2,682 / 2,710 | 783.3 / 778.9 |
| APC 0.5, weekly PM at drift 0.035 | 497 | 832 | 2,683 | 780.1 |

Tripling the reworks moves neither output nor cycle time beyond the seed
spread (+/- 4 h): a rework repeats two cheap steps, and HVLM's cycle
time is made in its saturated planar groups. What does show is the PM
trigger: the weekly PM on drift at 0.07 (7 days after the last renewal)
runs 833 instead of 1,451 PMs, because the weekly failures renew the
tools too, and gives +52 lots and -7.8 h on every seed. That gain is
the PM time saved; it holds only if the weekly PM serves the drift
alone (by default PMs do not change the failure times).

## PMs that renew the tool

A PM plan with `"as_good_as_new": true` renews the tool's failure age
too: the failure due is cancelled and a new time to failure is drawn at
the PM's end. Only wear-out failures (Weibull, shape above 1) become
rarer for it; exponential ones have no age. Mini fab, 60 days, 5 seeds,
a 1 h PM on its Weibull types (FURNACE shape 2, ETCH 1.8, CMP 2.5):

| PM every | none | 168 h | 96 h | 72 h | 48 h | 24 h | 12 h |
| --- | --- | --- | --- | --- | --- | --- | --- |
| failures | 45.4 | 29.4 | 17.6 | 13.0 | 10.4 | 6.0 | 2.4 |
| CT h | 13.69 | 13.64 | 13.65 | 13.63 | 13.74 | 13.82 | 14.21 |

(without renewal the failures stay at 45.4 and every PM only costs:
13.73 / 13.87 / 14.06 h at 168 / 48 / 24 h). The classic age-replacement
trade-off; the optimum, near 72 h, gains little on this fab with room to
spare. On HVLM with the litho exposure tools' failures made Weibull
(shape 2, same MTBF) and drift 1 % a day, seeds 0-2:

| case | litho failures | litho PMs | shipped | CT h |
| --- | --- | --- | --- | --- |
| weekly PM, not renewing | 1,132 | 1,453 | 2,666 | 787.1 |
| weekly PM, renewing | 639 | 1,453 | 2,676 | 783.6 |
| PM at drift 0.07, renewing | 755 | 862 | 2,685 | 777.3 |
| PM at drift 0.05, renewing | 584 | 1,362 | 2,708 | 777.4 |

The drift trigger keeps its lead when PMs also prevent failures: at 0.05
it has fewer PMs and fewer failures than the weekly plan (a failure
renews the tool and postpones the next PM), and both drift cases beat
it on every seed.

## PMs that restore part of it

Real PMs restore part of a tool's condition: `"restoration": r` takes
that share off the tool's virtual age (Kijima type I; 1 = as good as
new), and the next failure is drawn from the failure distribution given
the age left. Mini fab as above, failures / CT h:

| restoration \ PM every | 168 h | 96 h | 72 h | 48 h | 24 h |
| --- | --- | --- | --- | --- | --- |
| 0.25 | 42.6 / 13.79 | 38.0 / 13.80 | 38.2 / 13.75 | 32.4 / 13.79 | 24.2 / 13.91 |
| 0.5 | 39.8 / 13.74 | 33.4 / 13.71 | 28.4 / 13.72 | 20.2 / 13.80 | 13.4 / 13.85 |
| 0.75 | 35.2 / 13.69 | 25.0 / 13.67 | 19.4 / 13.63 | 14.2 / 13.75 | 9.2 / 13.83 |
| 1 | 29.6 / 13.64 | 17.4 / 13.65 | 13.0 / 13.63 | 10.6 / 13.74 | 6.0 / 13.82 |

Without PMs: 45.4 / 13.69. A PM that restores half the age or less
still prevents failures but never pays for its own downtime here; from
0.75 on, the 72 h optimum appears. On HVLM (as above, restoration 0.5)
the drift trigger keeps its lead: weekly 786.4 h (891 failures, 1,452
PMs), at drift 0.07 781.1 h (981, 790), at 0.05 778.2 h (881, 1,249),
both better than weekly on every seed. (Before [two fixes](failure-fit.md#a-pm-interval-from-the-fit) this
read 782.0 / 778.8 / 780.3 h, mixed per seed: back-to-back PMs, three
plans on each litho tool, renewed the tool fully.)

## Drift seen by a sensor

The drift can drive a sensor: `drift.sensor` names one of the type's
sensors (its own or its template's) and `drift.sensor_change` the
sensor's change per unit of rework probability, so the sensor ages
`rework_per_day` x `sensor_change` a day from the same renewals (in place
of its own `aging_per_day`, which must stay 0). When that sensor has
`apc`, `sensors.drift_apc_shares(events, tools)` (Rust
`wafertwin_sensors::drift_apc_shares`) gives the `drift.apc` that matches
it: the EWMA run on the sensor's ageing alone, job by job (a job's mean
ageing less the correction, the correction moved by `weight` x that,
reset at renewals, no update after a job a failure cut short), and
share = 1 - corrected / uncorrected ageing over processing time. On
hand-made jobs it matches the corrected readings within 0.01.

```python
first = sensors.sensors_for(eq)[0]
eq = eq.model_copy(
    update={
        "drift": ProcessDrift(rework_per_day=0.01, sensor=first.id, sensor_change=1.0),
        "sensors": [first.model_copy(update={"apc": Apc(weight=0.1)})],
    }
)
equipment = {**fab.equipment, eq.id: eq}
events = sim.run(fab.products, fab.routes, groups, line, scenario, rails, equipment)
shares = sensors.drift_apc_shares(events, sensors.tool_equipment(line, groups, equipment))
```

The share depends on the jobs (more, shorter jobs: higher), so run once
with `apc` 0 and again with the shares; a second round moves them by
0.03 at most. Mini fab, 60 days, seeds 0-2, the drift study above (1 %
a day on LITHO, ETCH, CVD, CMP, each linked to its first sensor):

| APC weight | apc LITHO / ETCH / CVD / CMP | reworks | CT h |
| --- | --- | --- | --- |
| none | 0 | 281 | 14.46 |
| 0.05 | 0.91 / 0.77 / 0.84 / 0.74 | 69 | 13.70 |
| 0.1 | 0.95 / 0.87 / 0.91 / 0.85 | 53 | 13.64 |
| 0.3 | 0.98 / 0.96 / 0.97 / 0.95 | 39 | 13.60 |

(No drift: 35 reworks, 13.58 h.) An EWMA controller follows a linear
drift with a constant lag (weight 0.05: 20 jobs' worth), so even a
light controller removes most of a slow drift; the earlier guesses of
0.5 and 0.9 were pessimistic for this fab. A share scales the drift
linearly by (1 - `apc`): the mean added rework matches, its growth after
a renewal does not, because the corrected process levels off.
`drift.apc_lag_days` (L, not with `apc`) models that: the drift adds
`rework_per_day` x L x (1 - exp(-days / L)), levelling off at
`rework_per_day` x L, and an `at_drift` PM above that level never falls
due. `drift_apc_shares` also returns `lag_days`, the L with the same mean
corrected ageing over the same jobs; it comes out near the job gap /
weight (test: 2 h jobs, within 20 %). Same study, the shares and lags
from one recalibrated run per seed:

| APC weight | lag days LITHO / ETCH / CVD / CMP | reworks share / lag | CT h share / lag |
| --- | --- | --- | --- |
| 0.05 | 0.72 / 1.08 / 1.42 / 1.44 | 69 / 59 | 13.70 / 13.66 |
| 0.1 | 0.36 / 0.54 / 0.72 / 0.73 | 53 / 46 | 13.64 / 13.61 |
| 0.3 | 0.12 / 0.18 / 0.24 / 0.24 | 39 / 37 | 13.60 / 13.59 |

The lag gives fewer reworks at the same mean: a loop reworks with the
largest drift among its tools, and the share lets a tool long without a
renewal (no PM here) keep growing. With weight 0.05 a PM at drift 0.01
runs 66 times with the share and 164 with the lag (CT 13.67 vs 13.75 h:
the levels of ETCH, CVD and CMP sit just above 0.01, so the PM falls due
late in every renewal); at 0.02 the share still runs 19, the lag none,
as no level reaches it. With APC, set `at_drift` from the lag's level,
not from the uncontrolled rate.

HVLM again (90 days, seeds 0-2; litho exposure Weibull 2, PMs restoring
0.5, drift 1 % a day linked to a sensor `overlay` with APC, calibrated
per seed from a run without `apc`): weight 0.1 gives a share of 0.73-0.80
and a lag of 0.56-0.78 days (level 0.006-0.008), weight 0.02 a share of
0.33-0.42 and a lag of 2.8-3.8 days (level 0.03-0.04).

| case (weekly PM on the exposure tools, or `at_drift` instead) | weight 0.1: reworks / PMs / CT h | weight 0.02 |
| --- | --- | --- |
| no APC, weekly | 676 / 1,452 / 786.4 | same |
| share, weekly | 312 / 1,453 / 784.9 | 498 / 1,452 / 784.9 |
| share, at 0.05 | 408 / 302 / 777.9 | 610 / 654 / 777.5 |
| lag, weekly | 313 / 1,453 / 782.1 | 498 / 1,453 / 788.8 |
| lag, at 0.05 (above the level: never due) | 325 / 302 / 780.8 | 586 / 302 / 781.7 |
| lag, at 0.95 x level | 291 / 3,412 / 784.2 | 576 / 481 / 783.1 |
| lag, at 0.99 x level | 308 / 2,176 / 780.6 | 582 / 319 / 781.4 |

(PMs: all PMs of the exposure tools, 302 = the other plans alone.) With
a calibrated lag the drift trigger is no lever: under APC the drift
levels off within days, so a trigger below the level runs more PMs than
the weekly plan and one above it never runs. What the earlier drift-PM
result gained was the weekly PM's tool time: dropping it costs ~190 more
failures and gains 2-7 h of cycle time (by the lag model, every seed at
weight 0.02, two of three at 0.1). The share model credits the drift
trigger with ~3 h more than the lag model, inside the seed spread
(+/- 5 h).

## Tried, not kept: the tool renewed last

Drift-aware tool choice, tried 2026-12-18 and not kept: of several free
tools of a drifting group, start the job on the one renewed last. Mini
fab (5 seeds, drift study above): reworks 298 -> 283 and CT 14.78 ->
14.71 h without APC or PM, nothing with a weekly PM (95 / 94, 14.15 /
14.14 h) or an APC lag of 1 day (51 / 52, 13.87 / 13.85 h). HVLM
(seeds 0-2, drift 1 % a day on the exposure tools, SMT2020's PMs):
reworks 667 -> 676, CT 784.6 -> 789.8 h, worse on every seed. A busy
group seldom has two tools free, and PMs and repairs keep its tools'
drift alike; the choice only moves work between tools.
