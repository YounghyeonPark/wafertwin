# 0008. A Rust API that can grow

- Status: accepted
- Date: 2026-12-14

## Context

Almost every feature adds a field to a public type: `Scenario` grew from
5 to 13 fields in a week, and the CLI's `Options` gets one per flag. Rust
code that builds such a type with a struct expression, even with
`..Default::default()`, stops compiling when a field is added. Every
feature would then be a breaking change to the crates, which blocks
publishing them on crates.io (versions there cannot be withdrawn, only
yanked).

The JSON side does not have this problem: optional fields have serde
defaults, so a new optional field is a minor schema change.

## Decision

- The canonical types (`wafertwin_core::models`), the plugin contexts
  (`SolveContext`, `ExportContext`, `AlarmContext`; `QueueEntry` already
  was), `SimInput`, the CLI's `Options`, `Summary`, `Trial` and `Tuned`,
  the KPI types, and the result types of ingest, sensors and AMHS
  (`FabInputs`, `Import`, `SmatLine`, `Params`, `Sampling`, `CatalogEntry`,
  `AlarmStats`, `RailGraph`) are `#[non_exhaustive]`. `EventKind` is too:
  new event kinds come in minor versions, so a `match` on it needs a `_`
  arm.
- Other crates build them from a constructor and set fields:
  `default()` (the canonical types, `Options`, `Sampling`, `Params`,
  the contexts), `new(..)` with the required references
  (`SimInput::new`, `AlarmContext::new`, `SimEvent::new`,
  `Scenario::new`), then either `let mut x = ...; x.field = ...;` or
  `.with(|x| x.field = ...)`.
- A canonical type's `default()` is what JSON with only its required
  fields, empty or zero, deserializes to: the optional fields get their
  serde defaults (`ProductSpec::default().lot_size` is 25, not 0). Types
  without custom serde defaults derive `Default`.
- Inside a crate, struct expressions stay as they were.

## Consequences

- Adding a field or an event kind no longer breaks other crates; renaming
  or removing one still does, and still needs a schema major version or an
  ADR as before.
- Code in other crates is a little longer (the workspace's tests and the
  CLI were converted mechanically, about 200 struct expressions).
- Patterns that destructure these types in other crates need `..`.
- The Python API is unchanged: it passes JSON.
