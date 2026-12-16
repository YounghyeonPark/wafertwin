# 0002. Sensor data is synthesised from the event stream

- Status: accepted; amended by 0007 (condition-based maintenance) and 0009
  (process drift and run-to-run control)
- Date: 2026-12-08

## Context

Equipment designs need realistic sensor data (for dashboards, alarm tuning
and predictive-maintenance models) that is consistent with what each tool
was doing: idle, processing, down, and degrading before a failure.

## Decision

- Sensors are declared per equipment type (`SensorSpec`, optionally from a
  built-in template) as part of the fab spec.
- The simulator only decides *when* tools fail and repair (`failure`,
  `repair`, `tool_state` events). It knows nothing about sensors.
- `wafertwin-sensors` derives readings from those events afterwards:
  level by state, a linear precursor drift in `degradation_window_h` before
  each failure, Gaussian noise, edge-triggered `alarm` events, and a
  `minutes_to_failure` label.
- Live readings from `wafertwin-connect` use the same `SensorReading` schema.

## Consequences

- Any simulator that emits SimEvents gets sensor data for free, and the
  sensor model can change without touching the simulator.
- Sensors cannot influence the simulation (no alarm-triggered stop or PM
  yet). If that is needed, alarms become inputs to a maintenance policy
  plugin in the simulator, which is a separate decision.
- Readings are reproducible per (seed, tool, sensor).
