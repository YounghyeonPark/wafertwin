# wafertwin-connect

wafertwin M10: live sources that bring real fab data in as SimEvents.

Part of [wafertwin](https://github.com/YounghyeonPark/wafertwin), an
open-source digital twin of a semiconductor fab: customer requirements and
design drawings -> generated production line -> release-to-ship simulation
-> sensor data -> 3D view. This crate: live sources that bring real fab data in as SimEvents.

The crates share the canonical model of
[`wafertwin-core`](https://docs.rs/wafertwin-core); their types are
`#[non_exhaustive]` (build them with `default()` or `new(..)` and set
fields, see ADR 0008). The Python package
[`wafertwin`](https://pypi.org/project/wafertwin/) wraps the same engine.

Status: 0.x, pre-alpha. API docs: <https://docs.rs/wafertwin-connect>; project docs:
<https://younghyeonpark.github.io/wafertwin/>.

License: Apache-2.0.
