//! wafertwin-sim (M7): discrete-event simulation from lot release to ship.
//!
//! A heap of timed events, no simulation library. Modelled now: lot release
//! at a steady rate, re-entrant routes, batching with a maximum wait
//! (`Scenario::max_batch_wait_min`), a pluggable dispatcher (built-ins:
//! [`dispatch::BUILT_IN`]; due dates from `ProductSpec::due_flow_factor`), AMHS transport
//! time, and tool breakdowns. Not yet: setups, PM, hot lots.
//!
//! Breakdowns follow each equipment type's reliability model in calendar
//! time. A tool that fails while processing is preempted: its batch resumes
//! after the repair (preempt-resume), so no lot is scrapped.
//!
//! The only output is a list of [`SimEvent`]; viewers, analytics and the
//! sensor model read that.
//!
//! The engine reproduces the Python reference event for event: the same heap
//! order (time, then insertion sequence), the same random draws in the same
//! order, and the same floating-point operations.

pub mod dispatch;

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use wafertwin_amhs::{HANDLING_MIN, travel_time_min};
use wafertwin_capacity::MINUTES_PER_MONTH;
use wafertwin_core::plugins::{Dispatcher, PluginError, QueueEntry};
use wafertwin_core::{
    AmhsGraph, EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup,
};
use wafertwin_equipment::{PyRandom, can_fail, sample_ttf_h, sample_ttr_h, tool_rng};
use wafertwin_numeric::py_sum;

/// Location of a lot before its first move.
pub const START_BAY: &str = "__start__";

/// Everything a run needs.
#[derive(Debug, Clone, Copy)]
pub struct SimInput<'a> {
    /// Products to release.
    pub products: &'a [ProductSpec],
    /// Routes by id.
    pub routes: &'a BTreeMap<String, Route>,
    /// Tool groups from the capacity plan.
    pub tool_groups: &'a [ToolGroup],
    /// Where tools stand; groups without placements get default tool names.
    pub layout: &'a Layout,
    /// Run settings.
    pub scenario: &'a Scenario,
    /// Rail network for transport times; `None` means a fixed minute per move.
    pub amhs: Option<&'a AmhsGraph>,
    /// Equipment types by id, for reliability.
    pub equipment: &'a BTreeMap<String, EquipmentType>,
}

/// Why a run cannot start.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SimError {
    /// A product names a route that is not given.
    #[error("product {product:?} uses unknown route {route:?}")]
    UnknownRoute {
        /// The product.
        product: String,
        /// The missing route.
        route: String,
    },
    /// A route step runs on a tool group that is not in the plan.
    #[error("route {route:?} step {step:?} needs tool group {group:?}, which is not planned")]
    UnknownToolGroup {
        /// The route.
        route: String,
        /// The step.
        step: String,
        /// The missing group.
        group: String,
    },
    /// A tool group's dispatch rule is not registered.
    #[error(transparent)]
    Dispatcher(#[from] PluginError),
}

/// What a scheduled event does.
#[derive(Debug, Clone, Copy)]
enum Action {
    Release { product: usize, n: u64 },
    Arrive { lot: usize, group: usize },
    BatchTimeout { group: usize },
    Done { tool: usize, epoch: u64 },
    Fail { tool: usize },
    Repair { tool: usize },
}

/// A scheduled event; ordered like Python's `(t, seq, ...)` heap tuples.
#[derive(Debug)]
struct Pending {
    t: f64,
    seq: u64,
    action: Action,
}

impl PartialEq for Pending {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Pending {}
impl PartialOrd for Pending {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Pending {
    fn cmp(&self, other: &Self) -> Ordering {
        self.t.total_cmp(&other.t).then(self.seq.cmp(&other.seq))
    }
}

struct Lot {
    id: String,
    route: usize,
    step: usize,
    /// Bay index; `None` before the first move.
    bay: Option<usize>,
    release_t: f64,
    due_t: f64,
}

struct Group<'a> {
    tg: &'a ToolGroup,
    bay: usize,
    free: Vec<usize>,
    queue: Vec<QueueEntry>,
    /// Lot index of each queue entry.
    queue_lots: Vec<usize>,
    dispatcher: Box<dyn Dispatcher>,
}

struct Job {
    batch: Vec<usize>,
    end: f64,
}

struct Tool<'a> {
    id: String,
    group: usize,
    eq: Option<&'a EquipmentType>,
    rng: PyRandom,
    /// Bumps when a job is preempted; stale `Done` events are ignored.
    epoch: u64,
    job: Option<Job>,
}

struct Sim<'a> {
    input: SimInput<'a>,
    routes: Vec<&'a Route>,
    /// Route index of each product.
    product_route: Vec<usize>,
    /// Group index of each step of each route.
    step_groups: Vec<Vec<usize>>,
    /// Process time of each step and all later ones, per route (`[0]` is the raw process time).
    remaining: Vec<Vec<f64>>,
    bays: Vec<String>,
    groups: Vec<Group<'a>>,
    tools: Vec<Tool<'a>>,
    lots: Vec<Lot>,
    travel: HashMap<(usize, usize), f64>,
    heap: BinaryHeap<Reverse<Pending>>,
    seq: u64,
    events: Vec<SimEvent>,
}

/// Runs the scenario and returns its events in time order.
pub fn run(input: SimInput<'_>, registry: &Registry) -> Result<Vec<SimEvent>, SimError> {
    let mut sim = Sim::new(input, registry)?;
    sim.run();
    Ok(sim.events)
}

/// Each product's flow allowance in minutes: a lot released at `t` is due at
/// `t + allowance`, with `due_flow_factor` x the route's raw process time
/// summed as the simulator does. Products with an unknown route are left out.
pub fn due_allowances(products: &[ProductSpec], routes: &BTreeMap<String, Route>) -> BTreeMap<String, f64> {
    products
        .iter()
        .filter_map(|p| {
            let route = routes.get(&p.route_id)?;
            Some((p.id.clone(), p.due_flow_factor * py_sum(route.steps.iter().map(|s| s.process_time_min))))
        })
        .collect()
}

/// The product of a lot id as the simulator writes it (`{product}-L{n:05}`).
pub fn product_of_lot(lot_id: &str) -> Option<&str> {
    let (product, n) = lot_id.rsplit_once("-L")?;
    (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).then_some(product)
}

fn event(t: f64, kind: EventKind) -> SimEvent {
    SimEvent::new(t, kind)
}

impl<'a> Sim<'a> {
    fn new(input: SimInput<'a>, registry: &Registry) -> Result<Self, SimError> {
        let group_index: HashMap<&str, usize> =
            input.tool_groups.iter().enumerate().map(|(i, tg)| (tg.id.as_str(), i)).collect();

        // Routes used by products, with each step's group resolved up front.
        let mut route_index: HashMap<&str, usize> = HashMap::new();
        let (mut routes, mut step_groups, mut product_route) = (Vec::new(), Vec::new(), Vec::new());
        for p in input.products {
            let route = input
                .routes
                .get(&p.route_id)
                .ok_or_else(|| SimError::UnknownRoute { product: p.id.clone(), route: p.route_id.clone() })?;
            if let Some(&ri) = route_index.get(route.id.as_str()) {
                product_route.push(ri);
                continue;
            }
            let groups = route
                .steps
                .iter()
                .map(|s| {
                    group_index.get(s.tool_group.as_str()).copied().ok_or_else(|| SimError::UnknownToolGroup {
                        route: route.id.clone(),
                        step: s.id.clone(),
                        group: s.tool_group.clone(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            route_index.insert(&route.id, routes.len());
            product_route.push(routes.len());
            routes.push(route);
            step_groups.push(groups);
        }

        // Tools and bays from the placements (the last placement's bay wins, as in Python).
        let mut tools_by_group: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut bay_by_group: HashMap<&str, &str> = HashMap::new();
        for p in &input.layout.placements {
            tools_by_group.entry(&p.tool_group).or_default().push(&p.tool_id);
            bay_by_group.insert(&p.tool_group, &p.bay);
        }

        let mut sim = Sim {
            input,
            remaining: routes
                .iter()
                .map(|r| (0..r.steps.len()).map(|i| py_sum(r.steps[i..].iter().map(|s| s.process_time_min))).collect())
                .collect(),
            routes,
            product_route,
            step_groups,
            bays: Vec::new(),
            groups: Vec::new(),
            tools: Vec::new(),
            lots: Vec::new(),
            travel: HashMap::new(),
            heap: BinaryHeap::new(),
            seq: 0,
            events: Vec::new(),
        };
        let seed = input.scenario.seed;
        let mut group_tools: Vec<Vec<usize>> = Vec::new();
        for (gi, tg) in input.tool_groups.iter().enumerate() {
            let bay_name = bay_by_group.get(tg.id.as_str()).map_or_else(|| format!("bay-{}", tg.id), |b| b.to_string());
            let bay = match sim.bays.iter().position(|b| *b == bay_name) {
                Some(i) => i,
                None => {
                    sim.bays.push(bay_name);
                    sim.bays.len() - 1
                }
            };
            let names: Vec<String> = match tools_by_group.get(tg.id.as_str()) {
                Some(t) => t.iter().map(|s| s.to_string()).collect(),
                None => (1..=tg.count).map(|k| format!("{}-{k:02}", tg.id)).collect(),
            };
            let eq = input.equipment.get(&tg.equipment_type);
            let mut ids = Vec::new();
            for name in names {
                ids.push(sim.tools.len());
                let rng = tool_rng(seed, &name, "reliability");
                sim.tools.push(Tool { id: name, group: gi, eq, rng, epoch: 0, job: None });
            }
            let dispatcher = registry.dispatchers.get(&tg.dispatch_rule)?;
            sim.groups.push(Group { tg, bay, free: Vec::new(), queue: Vec::new(), queue_lots: Vec::new(), dispatcher });
            group_tools.push(ids);
        }

        // Initial state and first failures, in Python's order.
        for (gi, ids) in group_tools.into_iter().enumerate() {
            sim.groups[gi].free = ids.clone();
            for tool in ids {
                let mut e = event(0.0, EventKind::ToolState);
                e.tool_id = Some(sim.tools[tool].id.clone());
                e.state = Some("IDLE".into());
                sim.events.push(e);
                if input.scenario.failures && can_fail(sim.tools[tool].eq) {
                    let t = sim.sample_ttf_min(tool);
                    sim.at(t, Action::Fail { tool });
                }
            }
        }

        // Releases at a steady rate up to the horizon.
        let horizon = sim.horizon();
        for (pi, prod) in input.products.iter().enumerate() {
            let lots_per_month = prod.wafer_starts_per_month / f64::from(prod.lot_size);
            let interval = f64::from(MINUTES_PER_MONTH) / lots_per_month;
            let (mut n, mut t) = (0u64, 0.0);
            while t < horizon {
                sim.at(t, Action::Release { product: pi, n });
                n += 1;
                t = n as f64 * interval;
            }
        }
        Ok(sim)
    }

    fn horizon(&self) -> f64 {
        self.input.scenario.horizon_h * 60.0
    }

    fn at(&mut self, t: f64, action: Action) {
        self.heap.push(Reverse(Pending { t, seq: self.seq, action }));
        self.seq += 1;
    }

    fn sample_ttf_min(&mut self, tool: usize) -> f64 {
        let tl = &mut self.tools[tool];
        sample_ttf_h(tl.eq.expect("only tools that can fail are scheduled"), &mut tl.rng).expect("MTBF known") * 60.0
    }

    fn sample_ttr_min(&mut self, tool: usize) -> f64 {
        let tl = &mut self.tools[tool];
        sample_ttr_h(tl.eq.expect("only tools that can fail are scheduled"), &mut tl.rng).expect("MTTR known") * 60.0
    }

    fn step_id(&self, lot: usize) -> String {
        let l = &self.lots[lot];
        self.routes[l.route].steps[l.step].id.clone()
    }

    fn emit_tool_state(&mut self, t: f64, tool: usize, state: &str) {
        let mut e = event(t, EventKind::ToolState);
        e.tool_id = Some(self.tools[tool].id.clone());
        e.state = Some(state.into());
        self.events.push(e);
    }

    fn emit_lot(&mut self, t: f64, kind: EventKind, lot: usize, tool: Option<usize>, step: bool) {
        let mut e = event(t, kind);
        e.lot_id = Some(self.lots[lot].id.clone());
        e.tool_id = tool.map(|i| self.tools[i].id.clone());
        e.step_id = step.then(|| self.step_id(lot));
        self.events.push(e);
    }

    fn transport(&mut self, lot: usize, now: f64) {
        let l = &self.lots[lot];
        let group = self.step_groups[l.route][l.step];
        let dst = self.groups[group].bay;
        let dt = match (self.input.scenario.transport_min, self.input.amhs, l.bay) {
            (Some(dt), _, _) => dt,
            (None, Some(amhs), Some(src)) => *self
                .travel
                .entry((src, dst))
                .or_insert_with(|| travel_time_min(amhs, &self.bays[src], &self.bays[dst], HANDLING_MIN)),
            _ => 1.0,
        };
        let mut e = event(now, EventKind::MoveStart);
        e.lot_id = Some(l.id.clone());
        e.location = Some(l.bay.map_or(START_BAY.to_string(), |b| self.bays[b].clone()));
        self.events.push(e);
        self.at(now + dt, Action::Arrive { lot, group });
    }

    fn try_start(&mut self, gi: usize, now: f64) {
        let max_wait = self.input.scenario.max_batch_wait_min;
        loop {
            let g = &self.groups[gi];
            if g.free.is_empty() || g.queue.is_empty() {
                return;
            }
            // Batch size and process time come from the step of the lot at the head of the queue.
            let first = &self.lots[g.queue_lots[0]];
            let step = &self.routes[first.route].steps[first.step];
            let (batch_size, process_time) = (step.batch_size_lots as usize, step.process_time_min);
            let oldest = g.queue.iter().map(|q| q.arrival_t).fold(f64::INFINITY, f64::min);
            let oldest_wait = now - oldest;
            if g.queue.len() < batch_size && oldest_wait < max_wait {
                // Wait for a fuller batch, but not longer than max_batch_wait_min.
                let timeout = now + max_wait - oldest_wait;
                // Past 2^19 min (~364 days) the remaining wait can round away, so the
                // timeout lands on `now` again and the Python reference loops forever
                // there. Treat a timeout that cannot advance time as expired.
                if timeout > now {
                    self.at(timeout, Action::BatchTimeout { group: gi });
                    return;
                }
            }
            let g = &mut self.groups[gi];
            let tool = g.free.remove(0);
            let mut batch = Vec::with_capacity(batch_size);
            while !g.queue.is_empty() && batch.len() < batch_size {
                let i = g.dispatcher.pick(&g.queue, now);
                assert!(i < g.queue.len(), "dispatcher {:?} picked {i} of {}", g.tg.dispatch_rule, g.queue.len());
                g.queue.remove(i);
                batch.push(g.queue_lots.remove(i));
            }
            self.emit_tool_state(now, tool, "PROD");
            for &lot in &batch {
                self.emit_lot(now, EventKind::TrackIn, lot, Some(tool), true);
            }
            let end = now + process_time;
            self.tools[tool].job = Some(Job { batch, end });
            let epoch = self.tools[tool].epoch;
            self.at(end, Action::Done { tool, epoch });
        }
    }

    fn run(&mut self) {
        let horizon = self.horizon();
        while let Some(Reverse(Pending { t: now, action, .. })) = self.heap.pop() {
            if now > horizon {
                break;
            }
            match action {
                Action::Release { product, n } => {
                    let prod = &self.input.products[product];
                    let route = self.product_route[product];
                    let id = format!("{}-L{n:05}", prod.id);
                    let due_t = now + prod.due_flow_factor * self.remaining[route][0];
                    self.lots.push(Lot { id, route, step: 0, bay: None, release_t: now, due_t });
                    let lot = self.lots.len() - 1;
                    self.emit_lot(now, EventKind::LotRelease, lot, None, false);
                    self.transport(lot, now);
                }
                Action::Arrive { lot, group } => {
                    let bay = self.groups[group].bay;
                    self.lots[lot].bay = Some(bay);
                    let mut e = event(now, EventKind::MoveEnd);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.location = Some(self.bays[bay].clone());
                    self.events.push(e);
                    let mut e = event(now, EventKind::Queue);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.step_id = Some(self.step_id(lot));
                    e.location = Some(self.bays[bay].clone());
                    self.events.push(e);
                    let l = &self.lots[lot];
                    let mut entry = QueueEntry::new(l.id.clone(), now);
                    entry.release_t = l.release_t;
                    entry.due_t = l.due_t;
                    entry.step_process_min = self.routes[l.route].steps[l.step].process_time_min;
                    entry.remaining_process_min = self.remaining[l.route][l.step];
                    let g = &mut self.groups[group];
                    g.queue.push(entry);
                    g.queue_lots.push(lot);
                    self.try_start(group, now);
                }
                Action::BatchTimeout { group } => self.try_start(group, now),
                Action::Done { tool, epoch } => {
                    if epoch != self.tools[tool].epoch {
                        continue; // preempted by a failure; a later Done replaces this one
                    }
                    let job = self.tools[tool].job.take().expect("a current Done has a job");
                    for &lot in &job.batch {
                        self.emit_lot(now, EventKind::TrackOut, lot, Some(tool), true);
                        let l = &mut self.lots[lot];
                        l.step += 1;
                        if l.step >= self.routes[l.route].steps.len() {
                            self.emit_lot(now, EventKind::LotShip, lot, None, false);
                        } else {
                            self.transport(lot, now);
                        }
                    }
                    let gi = self.tools[tool].group;
                    self.groups[gi].free.push(tool);
                    self.emit_tool_state(now, tool, "IDLE");
                    self.try_start(gi, now);
                }
                Action::Fail { tool } => {
                    let ttr = self.sample_ttr_min(tool);
                    let mut e = event(now, EventKind::Failure);
                    e.tool_id = Some(self.tools[tool].id.clone());
                    e.state = Some("DOWN".into());
                    self.events.push(e);
                    self.emit_tool_state(now, tool, "DOWN");
                    let tl = &mut self.tools[tool];
                    if let Some(job) = tl.job.as_mut() {
                        // preempt: remaining process time resumes after repair
                        tl.epoch += 1;
                        job.end = now + ttr + (job.end - now);
                        let (end, epoch) = (job.end, tl.epoch);
                        self.at(end, Action::Done { tool, epoch });
                    } else {
                        let g = &mut self.groups[tl.group];
                        let pos = g.free.iter().position(|&t| t == tool).expect("an idle tool is free");
                        g.free.remove(pos);
                    }
                    self.at(now + ttr, Action::Repair { tool });
                }
                Action::Repair { tool } => {
                    let mut e = event(now, EventKind::Repair);
                    e.tool_id = Some(self.tools[tool].id.clone());
                    self.events.push(e);
                    if self.tools[tool].job.is_some() {
                        self.emit_tool_state(now, tool, "PROD");
                    } else {
                        self.emit_tool_state(now, tool, "IDLE");
                        let gi = self.tools[tool].group;
                        self.groups[gi].free.push(tool);
                        self.try_start(gi, now);
                    }
                    let t = now + self.sample_ttf_min(tool);
                    self.at(t, Action::Fail { tool });
                }
            }
        }
    }
}
