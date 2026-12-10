# Contributing to fabtwin

Thanks for helping. This page covers setup, the rules that keep modules
swappable, and how changes get merged.

## Setup

```bash
uv sync
uv run pre-commit install
uv run pytest
```

## Ground rules

1. **Modules talk only through `fabtwin-core`.** A package may import
   `fabtwin.core` and the packages listed in its own `pyproject.toml`, never a
   module "above" it (for example `fabtwin-sim` must not import the viewer).
2. **Schema changes are semver.** Adding an optional field is a minor bump of
   `SCHEMA_VERSION`; renaming or removing one is a major bump and needs an ADR
   in `docs/adr/`. Change the Rust types in `crates/fabtwin-core` (and, during
   the migration, the Python models), run `cargo run -p fabtwin-cli -- schema`
   and commit `spec/`.
3. **New algorithms are plugins.** Implement the protocol in
   `fabtwin.core.plugins` and register an entry point instead of adding
   `if solver == ...` branches.
4. **No real fab data.** No customer drawings, recipes, equipment lists or
   production logs, anonymised or not. Use synthetic data in `examples/`.
5. **Tests with every change.** Unit tests live next to the package
   (`packages/<pkg>/tests`), end-to-end tests in `tests/`.

## Pull requests

- One topic per PR; link the issue.
- Use Conventional Commits (`feat(sim): add breakdowns`), which drive the
  changelog and package versions.
- CI must pass: lint, tests, schema check, example run.
- Two approvals for changes to `fabtwin-core` or `spec/`; one elsewhere
  (see `CODEOWNERS`).

## Design decisions

Larger changes start as an ADR (`docs/adr/NNNN-title.md`, copy
`0001-canonical-model.md`) opened as a PR for discussion before the code.

## Developer Certificate of Origin

Sign off each commit (`git commit -s`) to certify you wrote it or have the
right to submit it under the project license.
