//! Built-in dispatching rules. Add your own by registering a
//! [`Dispatcher`] in the application's [`Registry`].
//!
//! | name | picks the lot with | goal |
//! | --- | --- | --- |
//! | `fifo` | the earliest queue arrival | fairness, the baseline |
//! | `lifo` | the latest queue arrival | a deliberately poor baseline |
//! | `spt` | the shortest process time at this step | short queues, throughput |
//! | `edd` | the earliest due date | on-time delivery |
//! | `cr` | the smallest critical ratio, (due - now) / remaining process time | on-time delivery, adapts to progress |
//! | `ls` | the least setup time on the tool being loaded | setup avoidance: runs lots of the tool's setup state first |
//! | `lsm` | as `ls`; when every lot needs a setup, the oldest of the setup state most lots wait for | setup avoidance with larger runs |
//! | `cqt` | the earliest critical queue time deadline, else the earliest arrival | fewer queue time violations |
//! | `winq` | the least work waiting at its next step's tool group, per tool | starvation avoidance: feeds idle tools downstream |
//!
//! Due dates come from `ProductSpec::due_flow_factor`. Ties go to the lot that
//! joined the queue first, so every rule is deterministic (`ls` is FIFO among
//! lots that need the same setup, and plain FIFO in groups without setups).

use wafertwin_core::Registry;
use wafertwin_core::plugins::{Dispatcher, QueueEntry};

/// First in, first out.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fifo;

impl Dispatcher for Fifo {
    fn pick(&self, _queue: &[QueueEntry], _now: f64) -> usize {
        0
    }
}

/// Last in, first out: a deliberately poor rule, useful as a baseline.
#[derive(Debug, Clone, Copy, Default)]
pub struct Lifo;

impl Dispatcher for Lifo {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        queue.len() - 1
    }
}

/// Shortest processing time of the step the lot waits for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spt;

impl Dispatcher for Spt {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        argmin(queue, |q| q.step_process_min)
    }
}

/// Earliest due date.
#[derive(Debug, Clone, Copy, Default)]
pub struct Edd;

impl Dispatcher for Edd {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        argmin(queue, |q| q.due_t)
    }
}

/// Smallest critical ratio: time left until the due date over the process
/// time still ahead. Below 1 a lot is late even without waiting again; below 0
/// it is already late.
#[derive(Debug, Clone, Copy, Default)]
pub struct CriticalRatio;

impl CriticalRatio {
    /// The ratio of one entry at time `now`.
    pub fn ratio(q: &QueueEntry, now: f64) -> f64 {
        (q.due_t - now) / q.remaining_process_min
    }
}

impl Dispatcher for CriticalRatio {
    fn pick(&self, queue: &[QueueEntry], now: f64) -> usize {
        argmin(queue, |q| Self::ratio(q, now))
    }
}

/// Least setup time: lots the tool is already set up for go first (setup
/// avoidance), FIFO among equals.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeastSetup;

impl Dispatcher for LeastSetup {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        argmin(queue, |q| q.setup_min)
    }
}

/// Least setup, most lots: as [`LeastSetup`] while a lot keeps the tool's
/// setup state (needs no setup time); when every lot needs one, the setup
/// state most lots wait for (`QueueEntry::setup`), the least setup time
/// among equal counts, then the first lot of it in the queue.
#[derive(Debug, Clone, Copy, Default)]
pub struct LeastSetupMostLots;

impl Dispatcher for LeastSetupMostLots {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        let i = argmin(queue, |q| q.setup_min);
        if queue[i].setup_min <= 0.0 || queue.len() == 1 {
            return i;
        }
        // (first index, lots) per state, in queue order
        let mut states: Vec<(usize, usize)> = Vec::new();
        for (k, q) in queue.iter().enumerate() {
            match states.iter_mut().find(|s| queue[s.0].setup == q.setup) {
                Some(s) => s.1 += 1,
                None => states.push((k, 1)),
            }
        }
        let mut best = states[0];
        for &s in &states[1..] {
            if s.1 > best.1 || (s.1 == best.1 && queue[s.0].setup_min < queue[best.0].setup_min) {
                best = s;
            }
        }
        best.0
    }
}

/// Critical queue times first: the lot whose window ending at this step runs
/// out first (`QueueEntry::queue_deadline_t`), FIFO among lots without one.
/// Lots already past their deadline still go first: they are the most overdue.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueueTimeFirst;

impl Dispatcher for QueueTimeFirst {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        argmin(queue, |q| q.queue_deadline_t)
    }
}

/// Work in next queue (WINQ): the lot whose next step's tool group has the
/// least work waiting per tool (`QueueEntry::next_work_min`), FIFO among
/// equals. Lots at their last step count as having none, so they go first.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorkInNextQueue;

impl Dispatcher for WorkInNextQueue {
    fn pick(&self, queue: &[QueueEntry], _now: f64) -> usize {
        argmin(queue, |q| q.next_work_min)
    }

    fn needs_next_work(&self) -> bool {
        true
    }
}

/// Index of the smallest key; the first one on ties (and when keys are NaN).
fn argmin(queue: &[QueueEntry], key: impl Fn(&QueueEntry) -> f64) -> usize {
    let mut best = (0, key(&queue[0]));
    for (i, q) in queue.iter().enumerate().skip(1) {
        let k = key(q);
        if k < best.1 {
            best = (i, k);
        }
    }
    best.0
}

/// Names of the built-in rules.
pub const BUILT_IN: [&str; 9] = ["fifo", "lifo", "spt", "edd", "cr", "ls", "lsm", "cqt", "winq"];

/// Registers the built-in rules.
pub fn register(registry: &mut Registry) {
    registry.dispatchers.register("fifo", |_| Ok(Box::new(Fifo)));
    registry.dispatchers.register("lifo", |_| Ok(Box::new(Lifo)));
    registry.dispatchers.register("spt", |_| Ok(Box::new(Spt)));
    registry.dispatchers.register("edd", |_| Ok(Box::new(Edd)));
    registry.dispatchers.register("cr", |_| Ok(Box::new(CriticalRatio)));
    registry.dispatchers.register("ls", |_| Ok(Box::new(LeastSetup)));
    registry.dispatchers.register("lsm", |_| Ok(Box::new(LeastSetupMostLots)));
    registry.dispatchers.register("cqt", |_| Ok(Box::new(QueueTimeFirst)));
    registry.dispatchers.register("winq", |_| Ok(Box::new(WorkInNextQueue)));
}
