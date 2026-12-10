# fabtwin API (planned)

A thin service over the packages: scenario and version management, and
REST/gRPC endpoints that call the same functions the examples call
(`capacity.plan`, `layout.generate`, `sim.run`, …). SimEvents stream over the
event bus (NATS) instead of JSONL.

Not implemented yet; see the issues labelled `api`.
