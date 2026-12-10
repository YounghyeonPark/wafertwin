# Contributing to wafertwin

Thanks for helping. This page covers setup, the rules that keep modules
swappable, and how changes get merged.

## Setup

```bash
uv sync                      # needs a Rust toolchain: builds the engine
uv run pre-commit install
uv run pytest
cargo test --workspace
```

## Ground rules

1. **Modules talk only through `wafertwin-core`.** A crate depends only on
   `wafertwin-core` and the crates in its own `Cargo.toml`; a Python module
   imports `wafertwin.core` and never a module "above" it (for example
   `wafertwin.sim` must not import the viewer). Pass callables instead.
2. **Schema changes are semver.** Adding an optional field is a minor bump of
   `SCHEMA_VERSION`; renaming or removing one is a major bump and needs an ADR
   in `docs/adr/`. Change the Rust types in `crates/wafertwin-core` (and, during
   the pydantic models in `python/wafertwin/core`), run `cargo run -p wafertwin-cli -- schema`
   and commit `spec/`.
3. **New algorithms are plugins.** Implement the protocol in
   `wafertwin.core.plugins` and register an entry point instead of adding
   `if solver == ...` branches.
4. **No real fab data.** No customer drawings, recipes, equipment lists or
   production logs, anonymised or not. Use synthetic data in `examples/`.
5. **Tests with every change.** Rust tests live in each crate
   (`crates/<crate>/tests`), Python tests in `tests/`.

## Pull requests

- One topic per PR; link the issue.
- Use Conventional Commits (`feat(sim): add breakdowns`), which drive the
  changelog and the version.
- CI must pass: lint, tests, schema check, example run.
- Two approvals for changes to `wafertwin-core` or `spec/`; one elsewhere
  (see `CODEOWNERS`).

## Design decisions

Larger changes start as an ADR (`docs/adr/NNNN-title.md`, copy
`0001-canonical-model.md`) opened as a PR for discussion before the code.

## Developer Certificate of Origin

Sign off each commit (`git commit -s`) to certify you wrote it or have the
right to submit it under the project license.
