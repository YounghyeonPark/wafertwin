# 0001. One canonical model in wafertwin-core

- Status: accepted
- Date: 2026-12-08

## Context

A fab twin combines inputs from many sources (requirement documents, CAD,
equipment catalogs, MES) and many engines (layout solvers, simulators,
renderers), most of which will be replaced over time.

## Decision

- All modules exchange data only as the Pydantic models in `wafertwin-core`;
  parsers convert into them at the edge (M1) and nothing downstream sees a
  source format.
- Logical data, 3D geometry (OpenUSD) and asset data (AAS) are kept separate
  and linked by one id, `fab://<type>/<id>[@<version>]`.
- Simulation and live data share one event schema, `SimEvent`.
- The models are published as JSON Schema in `spec/` and versioned with
  semver (`SCHEMA_VERSION`).

## Consequences

- Swapping an engine means writing one adapter to the canonical model.
- Schema changes are the main coordination cost; they need an ADR when breaking.
- `spec/` can move to its own repository once other implementations exist.
