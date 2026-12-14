# wafertwin-sim

wafertwin M7: discrete-event simulation from lot release to ship.

Part of [wafertwin](https://github.com/YounghyeonPark/wafertwin), an
open-source digital twin of a semiconductor fab: customer requirements and
design drawings -> generated production line -> release-to-ship simulation
-> sensor data -> 3D view. This crate: the discrete-event simulator from lot release to ship: batching, dispatching rules, breakdowns and PM, setups, rework, critical queue times, AMHS vehicles and rail blocking, bay buffers, release control.

The crates share the canonical model of
[`wafertwin-core`](https://docs.rs/wafertwin-core); their types are
`#[non_exhaustive]` (build them with `default()` or `new(..)` and set
fields, see ADR 0008). The Python package
[`wafertwin`](https://pypi.org/project/wafertwin/) wraps the same engine.

Status: 0.x, pre-alpha. API docs: <https://docs.rs/wafertwin-sim>; project docs:
<https://younghyeonpark.github.io/wafertwin/>.

License: Apache-2.0.
