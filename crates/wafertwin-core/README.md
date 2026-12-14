# wafertwin-core

wafertwin M0: canonical schema, ids, plugin registry and event bus.

Part of [wafertwin](https://github.com/YounghyeonPark/wafertwin), an
open-source digital twin of a semiconductor fab: customer requirements and
design drawings -> generated production line -> release-to-ship simulation
-> sensor data -> 3D view. This crate: the canonical model every module shares (products, routes, equipment, layout, AMHS graph, scenario, events), `fab://` ids, the plugin registry and the event bus. Start here: the other crates talk only through these types.

The crates share the canonical model of
[`wafertwin-core`](https://docs.rs/wafertwin-core); their types are
`#[non_exhaustive]` (build them with `default()` or `new(..)` and set
fields, see ADR 0008). The Python package
[`wafertwin`](https://pypi.org/project/wafertwin/) wraps the same engine.

Status: 0.x, pre-alpha. API docs: <https://docs.rs/wafertwin-core>; project docs:
<https://younghyeonpark.github.io/wafertwin/>.

License: Apache-2.0.
