# fabtwin spec

JSON Schemas for the canonical model, generated from the Rust types in
`crates/fabtwin-core` by `cargo run -p fabtwin-cli -- schema` (`--check` in CI).
Do not edit the files in `schemas/` by hand. During the migration (ADR 0004,
0005) the parity tests check them against the Python reference's pydantic
schemas.

| Schema | Produced by | Read by |
| --- | --- | --- |
| ProductSpec, SiteSpec | M1 ingest | M2, M4, M5 |
| Route | M2 process | M4, M7 |
| EquipmentType | M3 equipment | M4, M5, M7, M8 |
| ToolGroup | M4 capacity | M5, M7 |
| Layout | M5 layout | M6, M7, M8 |
| AmhsGraph | M6 AMHS | M7, M8 |
| Scenario | user / API | M7 |
| SimEvent | M7 simulation, M10 connect, sensors (alarms) | M8, M9, sensors |
| SensorSpec | M3 equipment design | sensors, M5 USD export |
| Recipe | M2 process design | sensors (later: M7 for recipe-dependent times) |
| ToolSetting | equipment engineering / M10 connect | sensors |
| SensorReading | sensors, M10 connect | M9, ML pipelines |

Ids follow `fab://<type>/<id>[@<version>]` and are shared with USD prims
(`customData.fabId`) and AAS assets.

This folder can become its own repository (`fabtwin-spec`) once
implementations in other languages exist.
