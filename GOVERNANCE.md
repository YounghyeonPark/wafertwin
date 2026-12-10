# Governance

## Roles

- **Contributors**: anyone who opens an issue or PR.
- **Module maintainers**: own one or more crates or modules (see `.github/CODEOWNERS`),
  review and merge PRs there.
- **Core maintainers**: own `wafertwin-core`, `spec/` and releases; decide
  disputes. Listed in [MAINTAINERS.md](MAINTAINERS.md).

## Decisions

Day-to-day changes: lazy consensus in the PR. Schema, plugin-protocol and
governance changes: an ADR PR open for at least 7 days, merged with approval
of two core maintainers and no unresolved objection from one.

## Becoming a maintainer

Sustained, high-quality contributions to a module; nominated by an existing
maintainer and approved by the core maintainers.

## Releases

One distribution, `wafertwin` (the Python API and the Rust engine as prebuilt
wheels), is versioned by release-please from Conventional Commits on `main`
and published by the release workflow. The crates share the workspace
version. `SCHEMA_VERSION` is versioned on its own (semver of the data model).
