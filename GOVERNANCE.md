# Governance

## Roles

- **Contributors**: anyone who opens an issue or PR.
- **Module maintainers**: own one or more packages (see `.github/CODEOWNERS`),
  review and merge PRs there.
- **Core maintainers**: own `fabtwin-core`, `spec/` and releases; decide
  disputes. Listed in `MAINTAINERS.md` (to be added).

## Decisions

Day-to-day changes: lazy consensus in the PR. Schema, plugin-protocol and
governance changes: an ADR PR open for at least 7 days, merged with approval
of two core maintainers and no unresolved objection from one.

## Becoming a maintainer

Sustained, high-quality contributions to a module; nominated by an existing
maintainer and approved by the core maintainers.

## Releases

Each package is versioned and published to PyPI independently from `main`
by the release workflow. `SCHEMA_VERSION` is released with `fabtwin-core`.
