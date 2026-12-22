"""Type stubs of wafertwin._engine (crates/wafertwin-py/src/lib.rs).

JSON text in and out: objects as ``model_dump_json(exclude_none=True)``, lists
of objects as JSON arrays, events as JSONL (inputs also as one JSON array, or
an ``Events`` handle that keeps them in Rust). Errors raise ``ValueError``.
The public ``wafertwin.*`` functions call these through ``wafertwin.core.engine``.
"""

from collections.abc import Callable

SCHEMA_VERSION: str
__version__: str

class Events:
    """Events held in Rust (``wafertwin.core.EventLog`` wraps it)."""

    def __init__(self, text: str = "") -> None: ...
    @staticmethod
    def from_parquet(path: str) -> Events: ...
    def __len__(self) -> int: ...
    def jsonl(self, start: int = 0, stop: int | None = None) -> str: ...
    def kinds(self) -> dict[str, int]: ...
    def to_jsonl(self, path: str) -> int: ...
    def to_parquet(self, path: str) -> int: ...
    def with_alarms(self, alarms: str) -> Events: ...
    def until(self, end_min: float) -> Events: ...

EventsArg = str | Events

class QueueEntry:
    """A lot waiting in a queue, as the engine passes it to a Python dispatcher."""

    lot_id: str
    arrival_t: float
    release_t: float
    due_t: float
    step_process_min: float
    remaining_process_min: float
    priority: int
    setup_min: float
    queue_deadline_t: float
    next_work_min: float
    setup: str | None
    def __len__(self) -> int: ...
    def __getitem__(self, i: int) -> str | float: ...

def load(path: str, plugin: str | None = None) -> str: ...
def read_smt2020(path: str) -> str: ...
def synthetic_fab(
    tool_types: int = 30,
    layers: int = 20,
    products: int = 3,
    wafer_starts_per_month: float = 40000.0,
    lot_size: int = 25,
    seed: int = 0,
    target_utilization: float = 0.85,
    rows: int = 1,
) -> str: ...
def plan(products: str, routes_: str, equipment_: str, target_utilization: float = 0.85) -> str: ...
def recipe_time_issues(products: str, routes_: str, recipes_: str) -> str: ...
def generate_layout(
    tool_groups: str,
    site: str,
    equipment_: str = "[]",
    solver: str = "bay-grid",
    flows: str = "[]",
    config: str = "null",
) -> str: ...
def group_flows(products: str, routes_: str) -> str: ...
def flow_distance_m(layout: str, flows: str) -> float: ...
def build_loop(layout: str, speed_m_s: float = 3.0, vehicles: int = 10) -> str: ...
def add_stocker(graph: str, name: str, x_m: float) -> str: ...
def add_lane_stockers(graph: str, prefix: str) -> str: ...
def add_intrabay(graph: str, layout: str, tool_groups: str, equipment_: str = "[]") -> str: ...
def rail_graph(rails: str, ports: str, id: str = "amhs", speed_m_s: float = 3.0, vehicles: int = 10) -> str: ...
def shortest_path_m(graph: str, src: str, dst: str) -> float: ...
def travel_time_min(graph: str, src_bay: str, dst_bay: str, handling_min: float = 1.0) -> float: ...
def sensors_for(equipment_type: str) -> str: ...
def templates() -> str: ...
def simulate(
    products: str,
    routes_: str,
    tool_groups: str,
    layout: str,
    scenario: str,
    amhs: str | None = None,
    equipment_: str = "[]",
    recipes_: str = "[]",
    dispatchers: dict[str, object] | None = None,
    policy: object | None = None,
) -> str: ...
def simulate_events(
    products: str,
    routes_: str,
    tool_groups: str,
    layout: str,
    scenario: str,
    amhs: str | None = None,
    equipment_: str = "[]",
    recipes_: str = "[]",
    dispatchers: dict[str, object] | None = None,
    policy: object | None = None,
) -> Events: ...
def write_sensors_csv(
    events_: EventsArg,
    tools_: str,
    path: str,
    period_min: float = 5.0,
    seed: int = 0,
    steps: str = "[]",
    recipes: str = "[]",
    settings: str = "[]",
    start_min: float = 0.0,
    end_min: float | None = None,
) -> tuple[int, str]: ...
def write_sensors_parquet(
    events_: EventsArg,
    tools_: str,
    path: str,
    period_min: float = 5.0,
    seed: int = 0,
    steps: str = "[]",
    recipes: str = "[]",
    settings: str = "[]",
    start_min: float = 0.0,
    end_min: float | None = None,
) -> tuple[int, str]: ...
def readings(
    events_: EventsArg,
    tools_: str,
    period_min: float = 5.0,
    seed: int = 0,
    steps: str = "[]",
    recipes: str = "[]",
    settings: str = "[]",
    start_min: float = 0.0,
    end_min: float | None = None,
) -> tuple[str, str]: ...
def sensor_catalog(tools_: str, seed: int = 0) -> str: ...
def alarm_stats(events_: EventsArg, alarms_: EventsArg, tools_: str) -> str: ...
def drift_apc_shares(events_: EventsArg, tools_: str) -> str: ...
def kpis(events_: EventsArg, tool_group_of: str | None = None, due_allowance_min: str | None = None) -> str: ...
def fit_failures(
    events_: EventsArg, key_of: str | None = None, pm_clock: str = "stops", restoration: float | None = None
) -> str: ...
def plan_pm(
    fit: str,
    mttr_h: float,
    pm_h: float,
    restoration: float | None = None,
    pm_clock: str = "stops",
    alpha: float = 0.05,
    cycles: int = 20000,
    seed: int = 0,
) -> str: ...
def down_times(events_: EventsArg, key_of: str | None = None) -> str: ...
def select_failure_models(events_: EventsArg, key_of: str | None = None) -> str: ...
def due_allowances(products: str, routes_: str) -> str: ...
def usda(layout: str, equipment_: str = "[]", amhs: str | None = None, templates: bool = False) -> str: ...
def scene(layout: str, events_: EventsArg, equipment_: str = "[]", amhs: str | None = None) -> str: ...

class RunOptions:
    """The options of ``run`` and ``tune`` (``run_options``)."""

def run_options(
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> RunOptions: ...
def run(
    spec: str,
    out: str,
    *,
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> list[str]: ...
def tune(
    spec: str,
    control: str = "workload",
    max_loss: float = 0.01,
    tolerance: float = 0.05,
    seeds: int = 1,
    progress: Callable[[str], object] | None = None,
    max_seeds: int = 0,
    *,
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> str: ...
def downtime(
    spec: str,
    types: list[str] | None = None,
    causes: list[str] | None = None,
    seeds: int = 3,
    progress: Callable[[str], object] | None = None,
    *,
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> str: ...
def tune_pm(
    spec: str,
    types: list[str] | None = None,
    factors: list[float] | None = None,
    max_loss: float = 0.01,
    seeds: int = 1,
    min_gain: float = 0.0,
    passes: int = 1,
    confirm_seeds: int = 0,
    progress: Callable[[str], object] | None = None,
    max_seeds: int = 0,
    from_plan: bool = False,
    campaigns: bool = False,
    *,
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> str: ...
def tune_joint(
    spec: str,
    control: str = "workload",
    types: list[str] | None = None,
    factors: list[float] | None = None,
    max_loss: float = 0.01,
    seeds: int = 1,
    max_seeds: int = 0,
    min_gain: float = 0.0,
    tolerance: float = 0.05,
    rounds: int = 2,
    progress: Callable[[str], object] | None = None,
    confirm_seeds: int = 0,
    baseline_seeds: int = 0,
    from_plan: bool = False,
    campaigns: bool = False,
    *,
    horizon_h: float = 336.0,
    failures: bool = True,
    sensor_period_min: float = 5.0,
    seed: int = 0,
    target_utilization: float = 0.85,
    layout: str | None = None,
    parquet: bool = False,
    scene_hours: float | None = None,
    vehicles: int | None = None,
    stocker: bool = False,
    intrabay: bool = False,
    rail_blocking_m: float | None = None,
    ports_on_line: bool = False,
    solver: str = "bay-grid",
    bay_buffer: int | None = None,
    stocker_lots: int = 0,
    stocker_handling_min: float = 0.0,
    stocker_cranes: int = 1,
    hold_at_origin: bool = False,
    layout_rows: str | None = None,
    batch_policy: str = "max_wait",
    look_ahead_steps: int = 1,
    batch_wait_weight: float = 0.0,
    dispatch_rule: str | None = None,
    conwip: int | None = None,
    bottleneck_h: float | None = None,
    bottleneck: str | None = None,
    stream: bool = False,
    port_lots: int = 0,
    smat: str | None = None,
    alarms_apart: bool = False,
    reserve_ahead: bool = False,
    transport_min: float | None = None,
    transport_offset_min: float = 0.0,
    deliver_to_tool_bay: bool = False,
    send_to_free_tool: bool = False,
    pre_dispatch: bool = False,
    intrabay_vehicles: int = 0,
    intrabay_blocking_m: float | None = None,
    intrabay_ports_on_line: bool = False,
    single_track: bool = False,
    intrabay_single_track: bool = False,
    lanes: int = 1,
    intrabay_lanes: int = 1,
    port_lanes: int | None = None,
    vehicle_accel_m_s2: float | None = None,
    vehicle_decel_m_s2: float | None = None,
    equipment: str | None = None,
    pm_stagger: bool = False,
) -> str: ...
