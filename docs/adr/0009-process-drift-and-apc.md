# 0009. Process drift and run-to-run control in the simulator

- Status: accepted
- Date: 2026-12-16
- Amends: 0002 (the simulator knows nothing about sensors), 0003 (setting
  changes are data, not simulated decisions)

## Context

Run-to-run control (APC) exists only in the sensor model: an EWMA
correction per tool and sensor that cancels slow deviations in the
readings (`SensorSpec.apc`). The readings come after the simulation
(ADR 0002), so APC changes alarms but nothing the line does. What a fab
expects from APC is quality: a process that drifts between cleans
produces more out-of-spec lots, those are reworked, and rework costs
cycle time and capacity. APC holds the process on target and so keeps
lots out of rework.

Running the controller inside the simulator would need the sensor
readings there, with all the costs ADR 0007 listed for alarms: the event
stream would depend on every sensor setting, the hot loop would sample
sensors, and the sensor model could no longer change on its own. ADR
0007 avoided that for condition monitoring by describing the detector by
its effect (lead time, recall). The same works here.

## Decision

- An equipment type may declare `drift` (`ProcessDrift`): the rework
  probability its process adds per day since the tool's last renewal
  (`rework_per_day`), a cap on a step's total rework probability
  (`max_rework`, below 1), and the share of the drift that run-to-run
  control cancels (`apc`, 0 to 1).
- A renewal is the end of a repair, of a PM, or of a predictive
  maintenance. The sensor model's `aging_per_day` counts from the same
  events.
- Drift acts where the route has a rework loop (`Step.rework_to`): the
  step that decides rework (a metrology step, typically) adds the largest
  drift among the tools that ran the loop's steps for this lot, its own
  tool included: `min(base + rate x days x (1 - apc), max(base,
  max_rework))`. Steps with `rework_to` and a base probability of 0 rework
  through drift alone.
- A rework decided on a drifting tool carries the probability it was drawn
  with as its event `value`.
- The simulator still knows nothing about sensors: `apc` stands for a
  controller, as `ConditionMonitoring` stands for a detector. Calibrating
  it from the sensor model (how much of a sensor's ageing the APC weight
  removes) or from a real controller's record is left to the user.
- A PM plan may fall due on drift instead of time or wafers
  (`Maintenance.at_drift`, schema 0.48.0): when the drift a tool adds
  reaches that rework probability. Drift is a known function of time
  since the last renewal, so the plan is scheduled at each renewal and
  voided by the next; a renewal also drops such a plan that is due but not
  yet started. Like any PM it waits for the tool to turn idle.

## Consequences

- APC, PM intervals and predictive maintenance can be compared on rework,
  cycle time and throughput with everything else equal: a shorter PM
  interval cuts drift, APC cuts it without the downtime.
- The sensor model and the simulator hold two views of the same drift
  (`aging_per_day` per sensor, `rework_per_day` per equipment type) that
  need not agree; no link is enforced. (Since schema 0.51.0 a drift may
  name a sensor that then ages with it, and `drift_apc_shares` derives
  `apc` from that sensor's controller; the link stays optional. Since
  0.52.0 `apc_lag_days` describes the controller as a lag instead of a
  share, so the drift levels off after a renewal as a controlled process
  does.)
- Settings remain data (ADR 0003): APC does not write `ToolSetting`
  changes.
- Without `drift` nothing changes: the rework stream draws only where it
  did, and event streams, golden hashes and parity fixtures stay the same.
