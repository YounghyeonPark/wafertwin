# 0007. Condition-based maintenance in the simulator

- Status: accepted
- Date: 2026-12-12
- Amends: 0002 (sensors cannot influence the simulation)

## Context

Predictive maintenance is a main use of a fab twin: does stopping a tool on
a precursor alarm pay for itself in availability and cycle time? ADR 0002
synthesises sensor data after the simulation, so alarms cannot change what
the simulator does. Running the sensor model inside the simulator would make
the event stream depend on every sensor setting (noise, recipes, tool
offsets), slow the hot loop by the sampling rate and break the separation
that lets the sensor model change without touching the simulator.

Almost all synthetic alarms are failure precursors (163 of 175 in the
example): what matters to a maintenance policy is how long before a failure
an alarm comes and how many failures get one.

## Decision

- An equipment type may declare `monitoring` (`ConditionMonitoring`): the
  alarm lead time `lead_h`, the share of failures detected `recall`, and the
  duration of a maintenance after an alarm `maintenance_h`. It stands for a
  detector (limits on sensors, or a model) without evaluating sensors.
- When the simulator schedules a failure on such a tool it draws (stream
  `tool_rng(seed, tool, "monitor")`, only when `recall` < 1) whether the
  failure is detected; if so it emits a `condition_alarm` event `lead_h`
  before it (at once if the failure is nearer), with `value` = minutes to
  the failure.
- `Scenario.maintenance_policy` names a `MaintenancePolicy` plugin
  (`wafertwin_core::plugins`) that answers each alarm: ignore, maintain
  after the current job, or maintain now (the job is paused and resumes
  after it, as after a failure). Built-ins: `predictive` (after the job) and
  `predictive-now`. Without a policy alarms are only recorded.
  Amended 2026-12-14: the policy also sees the group's tools and tools up,
  minutes to the tool's next time-based PM, the lead time and the alarm's
  age, and may answer maintain in the next PM (`WithPm`: the PM takes the
  longer of the two durations and renews the tool) or ask again later
  (`Defer`). Built-ins `predictive-pm`, `predictive-defer`.
- A maintenance runs in tool state `PM` (it counts against availability)
  and renews the tool like a repair: the pending failure is cancelled and a
  new time to failure is drawn when it ends. Its start is a
  `predictive_maintenance` event with `value` = minutes the averted failure
  was ahead. A failure that comes first (a long job, a short lead) happens
  as before and the maintenance is dropped.
- The sensor model treats an averted failure like a failure that ends at
  the maintenance: precursor drift until the maintenance starts, and
  `minutes_to_failure` labels counting to the averted failure.

## Consequences

- Policies can be compared on availability, failures and cycle time with
  everything else equal; the KPIs count `condition_alarms` and
  `predictive_maintenances` per tool group.
- The simulator still knows nothing about sensors. The sensor alarms and the
  condition alarms are two views of the same degradation and need not agree
  in time; `lead_h` and `recall` can be calibrated from synthetic sensor
  data (the lead of the first alarm before each failure) or from a real
  detector's record.
- No false alarms yet (an alarm without a coming failure): they belong to
  the sensor realism work.
- Without `monitoring` and `maintenance_policy` nothing changes: event
  streams, golden hashes and parity fixtures stay the same.
