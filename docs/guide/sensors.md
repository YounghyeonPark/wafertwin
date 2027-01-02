# Sensors and recipes

Synthetic sensor data, alarms, faults, run-to-run control and recipes.

## In short

**Use it when:** You need labelled sensor data, or alarms to base maintenance on.

```bash
wafertwin run SPEC --format parquet
```

- Every reading has the minutes to the next failure and, in a sensor fault, its kind.
- APC with a light weight (0.05) cuts false alarms from 49 to 7 and misses no failure; a strong one (0.3) hides most of them.
- The numbers are illustrative: replace the templates with those of your tools.

## Readings from events

`wafertwin.sensors` turns the event stream into `sensors.csv`
(`t, tool_id, sensor_id, value, state, minutes_to_failure`): value by tool
state, a drift ramp in the window before each failure, Gaussian noise.
Leaving a limit raises an `alarm` event.

## Ageing, faults and false alarms

Not every alarm is a precursor. `aging_per_day` lets a sensor creep since
the tool's last PM or repair (a drift unrelated to failures), and `fault`
gives the sensor faults of its own: `stuck` (holds its last reading),
`offset` (reads `offset` away), `noise` (a burst with `noise_std` more
noise, drawn apart so the readings outside it stay the same) or `dropout`
(no readings, so no limit checks) for `duration_h`, `per_week` on average
per tool. Readings during a fault carry `sensor_fault` (`stuck`,
`offset`, `noise`), a label for sensor fault detection; the CSV gets that
column only when some sensor has a fault model. Faults that name the same
`common` cause (a shared module, cable or power supply; same `per_week`
and `duration_h`) come at the same times on all those sensors of a tool,
each in its own kind: a common-cause fault to tell apart from a tool
problem.

## Run-to-run control (APC)

Run-to-run control: a sensor's `apc` (`weight`, optional
`max_correction`) is an EWMA controller of the process it measures.
After each job the tool's correction moves by `weight` x the job's mean
deviation from the targets; readings in the drift states show the
corrected process, and a PM or repair resets it. It cancels slow
deviations (ageing, tool offsets, setting errors) and so false alarms,
but it also chases the precursor ramp before a failure. Mini fab, 60
days, APC on every sensor: false alarms 49 -> 7 / 4 / 3 at weight 0.05 /
0.1 / 0.3, failures detected 67 -> 68 / 67 / 10 of 68, median lead per
type 3.5-8.9 h -> 2.1-6.1 / 1.5-5.1 / 0.2-3.7 h.
Monitoring re-set from those alarms (seeds 0-2, `predictive`, no PM):
maintenances of false alarms 52 / 33 / 56 -> 7 / 6 / 10 at weight 0.05,
cycle time 12.57 / 12.47 / 12.52 h -> 12.39 / 12.38 / 12.40 h,
availability +0.2-0.3 points; the shorter leads (1.5 h and up) still
leave time for a 1.5 h maintenance. Weight 0.1 gains nothing more (one
seed lets 4 failures through). With a 1 h PM every 12 h, `predictive-pm`
beats `predictive` by 0.04-0.24 h without APC but not with it (13.44-13.49
h either way): its gain was folding false-alarm maintenances into PMs.
`alarm_correction` watches the controller's effort instead of the
corrected readings: an alarm `{sensor}:apc` (value = the correction)
when the correction reaches it, once until the next PM or repair. Set it
above the correction a tool needs as a matter of course (its offset and
gain), or every cycle ends in a false alarm. Mini fab, weight 0.1,
threshold 20 % of each sensor's `drift_to_failure`, monitoring re-set
from the alarms, `predictive`, seeds 0-2: failures detected 67 / 76 / 79
-> 68 / 79 / 81, the shortest median lead 1.5-1.8 -> 1.8-2.3 h, failures
left 0 / 4 / 2 -> 0 / 1 / 0, but false-alarm maintenances 4 / 6 / 10 ->
21 / 22 / 19 and availability -0.1-0.2 points; cycle time unchanged
(12.37-12.44 h). At 40 % it changes little. On this fab, where the
readings already foretell nearly every failure, the correction adds a
few catches at the price of false maintenances. Most of those come from
tools whose own offset or gain the controller cancels all the time:
`baseline_jobs` N takes the correction after N jobs from the start or a
PM or repair as the tool's baseline and alarms on the change from it.
Same study, baseline 10 jobs: false-alarm maintenances 21 / 22 / 19 ->
7 / 8 / 11 (4 / 6 / 10 without correction alarms), failures detected
still 68 / 79 / 81, failures left 0 / 2 / 0 (0 / 4 / 2 without),
availability as without; cycle time unchanged. A threshold of 10 % with
a 5-job baseline lengthens the median lead to 4.2-7.6 h but raises 24-32
false alarms.

## Labels and templates

`minutes_to_failure` is the label for remaining-useful-life and
anomaly-detection models. Built-in sensor templates: furnace, litho, etch,
implant, wet, cvd, cmp, metrology, generic. Their numbers are illustrative;
replace them with values from your tool design.

## Recipes and tool settings

The same equipment type reads differently depending on what it runs and on
the individual tool:

```json
"recipes": [{"id": "ETCH-POLY", "equipment_type": "ETCH", "phases": [
  {"name": "stabilize", "duration": 1, "setpoints": {"chamber_pressure": 30, "rf_forward": 0}},
  {"name": "main_etch", "duration": 6, "setpoints": {"chamber_pressure": 30, "rf_forward": 1500}},
  {"name": "over_etch", "duration": 2, "setpoints": {"chamber_pressure": 45, "rf_forward": 900},
   "tolerance": {"chamber_pressure": 2}}]}],
"tool_settings": [{"tool_id": "ETCH-03", "from_h": 96, "gains": {"rf_forward": 1.02},
                   "note": "RF generator replaced"}]
```

- A step names its recipe (`"recipe_id"`); phase lengths are relative and
  scaled to the step's process time. Downtime pauses the recipe.
- A recipe with `"time_min"` (per job) and/or `"wafer_time_min"` (per wafer
  of the job, all lots of a batch) sets the simulated process time of the
  steps naming it; the step's `process_time_min` stays the planning time
  (capacity, due dates), so keep it at the recipe's time for a full batch.
  The spec check (`wafertwin run`, `capacity.recipe_time_issues`) reports a
  step more than 10 % off its recipe's time for a full batch of a product's
  lots.
- While a recipe sets a sensor, alarm limits follow the setpoint (the phase's
  `tolerance`, or the sensor's limits shifted with it).
- Each tool gets its own gain and offset per sensor (`tool_gain_std`,
  `tool_offset_std`; see `sensor_catalog.json`), and `tool_settings` add a
  per-tool history of calibrations and setpoint changes.
- `time_constant_min` gives a first-order response at phase changes; alarms
  wait three time constants after a change.
- `sensors_trace.csv` (6 h at 6 s) shows the phases; `sensors.csv` (whole
  run at 5 min) the long-term trends. Both carry `recipe_id`, `phase` and the
  nominal `target`, so residuals (value - target) are one subtraction.
