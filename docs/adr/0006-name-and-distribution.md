# 0006. Name `wafertwin`, one distribution

- Status: accepted
- Date: 2026-12-10

## Context

The project was called `fabtwin`. Before the first release we checked the
name:

- PyPI `fabtwin` is taken by an active, unrelated project. Its import name is
  also `fabtwin`, so installing both would clash.
- `openfabtwin` is used by a factory-planning project.
- Other candidates were close to existing products: `waferverse` to Lam
  Research's "Semiverse", `twinfab` to MathWorks' "Twin Fabrica".
- `wafertwin` was free on PyPI, crates.io and GitHub, and we found no product
  using it.

The Python API was split into twelve distributions (`fabtwin-core`, ...,
`fabtwin-sensors`) plus the engine wheel. Since stage 8c (ADR 0005) they are
thin layers over one engine and are always used together. ADR 0005 already
planned to merge them.

## Decision

- The project, the GitHub repository (`YounghyeonPark/wafertwin`), the crates
  (`wafertwin-*`), the Python namespace (`wafertwin.*`), the CLI (`wafertwin`),
  the entry-point groups (`wafertwin.*`) and the schema key
  (`x-wafertwin-schema-version`) are renamed.
- There is one distribution, `wafertwin`. Maturin builds it from the root
  `pyproject.toml`:
  - the Python sources are in `python/wafertwin/`, a namespace package with
    no `__init__.py`;
  - the engine crate `crates/wafertwin-py` becomes `wafertwin._engine`, an
    abi3 extension for Python 3.11 and later;
  - CI builds wheels for Linux (x86_64, aarch64), Windows and macOS, plus an
    sdist.
- Optional extras are `aas`, `cad`, `opcua` and `usd`.
- release-please versions the distribution and the crate workspace together.
- Schema `$id`s use `https://younghyeonpark.github.io/wafertwin/schemas/<version>/`,
  served by the docs workflow, instead of `fabtwin.dev`, a domain we did not
  own. `SCHEMA_VERSION` becomes 0.3.1. The fields are unchanged.

## Consequences

- No compatibility shims: nothing was released under the old name.
- Third-party plugins register under `wafertwin.*` entry-point groups.
- The parity fixtures keep their data. Only the schema metadata in
  `python_schemas.json` changed (`$id` and the version key).
- Wheels cover the common platforms, so users no longer need a Rust
  toolchain. Contributors still need one.
- The crates are not yet published to crates.io. That is a separate decision.
