# Large runs

Memory, files and threads when a run has millions of events.

## In short

**Use it when:** A run has millions of events and fills the disk or the memory.

```bash
wafertwin run SPEC --horizon-h 8760 --format parquet --stream --alarms-apart --scene-hours 24
```

- Parquet holds 31 million events in 200 MB instead of 3.9 GB as JSONL.
- `--stream` with `--alarms-apart` runs a year of a large synthetic fab within 0.59 GB, with the same results.
- The searches use every thread, and each holds a line of its own: cap them with `WAFERTWIN_THREADS`.

## Parquet and a short scene

At the scale of the [SMT2020 fabs](smt2020.md), write Parquet and keep the 3D scene short:

```bash
wafertwin run SMT_2020_Model_Data_-_HVLM.xlsx --horizon-h 4320 --format parquet --scene-hours 24
```

With these options, 180 days of HVLM take about 20 s. The run makes 31
million events: 200 MB as `events.parquet` instead of 3.9 GB as JSONL, and
`scene.json` shrinks from 489 MB to 0.2 MB. Mean cycle time is 578 h and the
bottleneck is `Diffusion_FE_100`, with FIFO everywhere. That figure
predates the import of the PM sheet. With its weekly, monthly and quarterly
PMs, `Planar_FE_77` and `Planar_FE_79` are down 17 % of the time and run
95 % of the rest. The line then ships fewer lots than it releases: 6,425
shipped of 10,298 in 180 days, with a mean cycle time of 1,072 h. WIP grows
from 2,514 lots at 90 days to 3,873 at 180 and 5,398 at 360. The other three
models grow too (180 days, FIFO: LVHM 6,875 of 10,300 shipped, HVLM_E
8,603 of 11,330, LVHM_E 9,586 of 12,364).

## Memory and streaming

By default, all events stay in memory during a run. Their ids and states
are shared (`Arc<str>`, one allocation per distinct text), about 145 bytes
per event. On the large synthetic fab over 365 days (19 million events, 89
million sensor readings) the run peaks at 4.6 GB. When every event held its
own strings, the peak was 9.9 GB, with byte-identical output.

`--stream` (with `--format parquet`; Python `run(stream=True)`) holds no
events. The simulator writes them to a temporary Parquet file. Meanwhile,
each event goes into a per-tool index of what the sensors need: tool states,
jobs, failures, repairs and maintenances. A second pass over the file then
merges in the sensor alarms, writes `events.parquet` and computes the KPIs.
The output is the same byte for byte. On the same 365-day run, the peak
drops from 4.5 GB to 1.0 GB. The run takes 112 s instead of about 105 s,
because the events are written twice and read back once.

`--alarms-apart` (Python `run(alarms_apart=True)`) writes the sensor alarms
to their own file, `alarms.parquet` (or `alarms.jsonl`), in time order.
`events.parquet` then holds only the simulator's events. Merging the two
by time, alarms after events of the same time, gives the merged file
exactly (`wafertwin_cli::merge_alarms`). The KPIs and `scene.json` stay the
same. With `--stream` the second pass goes away: the temporary file becomes
`events.parquet`, and the KPIs and the scene window are taken while the
simulator runs. The same 365-day run takes 97 s instead of 118 s, and its
peak drops from 0.98 GB to 0.59 GB.

## In Python

In Python, `sim.run_log(...)` keeps the events in the engine as an
`EventLog`:

- `analytics.compute`, `sensors.write_csv` and `sensors.write_parquet`, and
  the viewer take it like a list;
- `log.write_parquet(path)` and `EventLog.read_parquet(path)` save and load
  it;
- iterating it yields `SimEvent`s.

For HVLM over 90 days (14 million events) that is 3 s of simulation and
1 s of KPIs.

## Threads of the searches

The searches (`tune`, `tune-pm`, `tune-joint`, `downtime`, `improve`,
`fit`) run their simulations on as many threads as the machine has;
`WAFERTWIN_THREADS=N` (Rust `wafertwin_cli::threads`) caps them. Each
holds its own line: a 360-day HVLM search ran out of memory on 32
threads with ~20 GB free and ran on 12.
