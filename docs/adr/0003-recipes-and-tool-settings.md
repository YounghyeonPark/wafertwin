# 0003. Recipes and per-tool settings shape sensor values

- Status: accepted; amended by 0009 (APC acts on rework in the simulator,
  not on settings)
- Date: 2026-12-08

## Context

Tools of the same type read differently: each step runs its own recipe with
several phases, each physical tool has its own calibration (chamber
matching), and settings change over time. Sensor data that ignores this is
useless for fault detection, which works per recipe and per tool.

## Decision

- `Recipe` (per equipment type) holds phases with relative durations,
  setpoints and optional tolerances; `Step.recipe_id` links a step to it.
  Phases are scaled to the step's process time; time DOWN pauses the recipe.
- Each tool draws its own gain and offset per sensor from
  `tool_gain_std` / `tool_offset_std` (reproducible per seed).
- `ToolSetting` records a tool's offsets and gains from a given hour: the
  setting history.
- `time_constant_min` adds first-order dynamics; alarms are suppressed for
  three time constants after a target change.
- While a recipe sets a sensor, limits follow the setpoint. Absolute limits
  apply otherwise.
- Readings carry `recipe_id`, `phase` and the nominal `target`.

## Consequences

- Recipe and phase contexts make per-recipe FDC models and tool-matching
  analyses possible on synthetic data.
- Recipes do not yet change process times in the simulator: `Step.process_time_min`
  still governs. A later ADR can let the recipe drive it.
- Setting changes are data in the fab spec, not simulated decisions; a
  maintenance or APC policy would generate them in future.
