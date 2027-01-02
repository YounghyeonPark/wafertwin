# Extending

Plugins: solvers, dispatchers, maintenance policies.

## In short

**Use it when:** A rule or solver of your own should run in the pipeline.

```bash
python examples/minifab/dispatcher.py
```

- A dispatcher or maintenance policy is a small Python class; the engine calls it.
- A call costs about 1 us a decision, so Python rules are fast enough for large fabs.

## Plugins

Every swappable part is a plugin found through Python entry points:

```toml
[project.entry-points."wafertwin.layout_solvers"]
my-solver = "my_package.solver:MySolver"
```

Groups: `wafertwin.ingest`, `wafertwin.layout_solvers`, `wafertwin.dispatchers`,
`wafertwin.maintenance_policies`, `wafertwin.viewers`, `wafertwin.live_sources`. The protocols are in
`wafertwin.core.plugins`; the Rust crates have the same plugin points as traits
(`wafertwin_core::plugins`). Besides the built-in dispatchers (`fifo`, `lifo`,
`spt`, `edd`, `cr`, `ls`, `lsm`, `cqt`, `winq`, run in Rust), the simulator runs
dispatchers registered from Python: it calls their `pick(queue, now)` once
per decision with the queue's `QueueEntry` objects (lot id, arrival,
release, due date, step and remaining process time, priority, setup
minutes and state, queue-time deadline, and with `needs_next_work = True` the work
waiting at the next step's group). `entry[0]`, `entry[1]` still give
`(lot_id, arrival_t)`. An exception stops the run as `RuntimeError` with it
as the cause.

```python
class LeastSlack:
    def pick(self, queue, now):
        return min(range(len(queue)), key=lambda i: queue[i].due_t - now - queue[i].remaining_process_min)


registry.register("dispatchers", "least-slack", LeastSlack)
```

The call costs about 1 us a decision: a Python FIFO takes the large
synthetic fab's 30 days (208 k decisions) in 0.47 s against 0.28 s for the
built-in one. Full example: `examples/minifab/dispatcher.py`. Maintenance
policies registered from Python run the same way: `on_alarm(alarm)` gets a
dict (`tool_id`, `tool_group`, `state`, `queue_lots`, `now`, `tools`,
`tools_up`, `pm_in_min`, `lead_h`, `alarm_age_min`) for each condition
alarm and answers `"ignore"`, `"after_job"`, `"now"`, `"with_pm"` or
`("defer", minutes)` (built-ins `predictive`, `predictive-now`,
`predictive-pm`, `predictive-defer`):

```python
class IdleOnly:
    def on_alarm(self, alarm):
        return "now" if alarm["state"] == "IDLE" else "ignore"


registry.register("maintenance_policies", "idle-only", IdleOnly)
scenario = Scenario(id="s", maintenance_policy="idle-only")
```
