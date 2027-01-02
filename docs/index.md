# wafertwin

Open-source 3D digital twin of a semiconductor fab: from customer requirements and
drawings to a generated production line, a release-to-ship simulation and a 3D
playback. To install and run it, see
[the README](https://github.com/YounghyeonPark/wafertwin#quick-start).

The guide says what each feature does and shows the study behind it, with what was
tried and not kept. The fabs are synthetic or the published SMT2020 testbeds, so the
numbers say how the method behaves, not what your fab will gain.

## Fabs

- [SMT2020 and SMAT2022 fabs](guide/smt2020.md): running the published testbeds at production scale.
- [A large synthetic fab](guide/synthetic-fab.md): generating a fab of any size, and what its layout, rails, vehicles and buffers do.
- [Lines from drawings](guide/drawings.md): reading an existing line from an image, a DXF or IFC file, or a scan.
- [Large runs](guide/large-runs.md): memory, files and threads when a run has millions of events.

## The line

- [Failures, maintenance and drift](guide/equipment.md): what an equipment type's failure, PM and process-drift models do in the simulator.
- [Sensors and recipes](guide/sensors.md): synthetic sensor data, alarms, faults, run-to-run control and recipes.
- [Transport](guide/transport.md): vehicles, rails, stockers and blocking in the AMHS model.
- [Batching, dispatching and setups](guide/dispatching.md): how lots are chosen at the tools, and how due dates are met.
- [Release control](guide/release-control.md): holding lots back in front of the line, and searching for the limit (`wafertwin tune`).

## Searches

- [Searching PM intervals](guide/pm-search.md): `wafertwin tune-pm`, and the same search on setup campaigns.
- [Searching PMs and the release limit together](guide/joint-search.md): `wafertwin tune-joint`.
- [What downtime costs](guide/downtime.md): `wafertwin downtime`: the price of PMs, failures and setups, and PMs that fall due together.
- [What to improve](guide/improve.md): `wafertwin improve`: levers alone, in combination, and built into a set.
- [By cycle time, lots or worth](guide/improve-objectives.md): the objectives of `wafertwin improve`, unclear steps and scrap.
- [Budgets, PM levers and refining](guide/improve-sets.md): checking, pricing and refining the sets that `wafertwin improve` builds.
- [What release plan a line keeps up with](guide/release-plans.md): `wafertwin keep-up` and `wafertwin load-curve`.
- [When PMs pay](guide/break-even.md): `wafertwin break-even`, repair times and failures that damage the tool.

## From logs

- [Failure models from a log](guide/failure-fit.md): `wafertwin fit`: failures, repairs and PM intervals from events.
- [Several logs, tools in use, tools unlike](guide/failure-logs.md): joining logs, ages at their start, tools taken out and tools that fail more often.
- [PM plans in the line](guide/pm-plans.md): what fitted plans are worth in the line, and PMs that come together.

## Extending

- [Extending](guide/extending.md): plugins: solvers, dispatchers, maintenance policies.

## Reference

- [Architecture decision records](adr/0001-canonical-model.md)
- [JSON Schemas](https://github.com/YounghyeonPark/wafertwin/tree/main/spec)
- [Changelog](https://github.com/YounghyeonPark/wafertwin/blob/main/CHANGELOG.md)
