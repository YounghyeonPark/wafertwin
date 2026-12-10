//! Built-in dispatching rules. Add your own by registering a
//! [`Dispatcher`] in the application's [`Registry`].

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

/// Registers `fifo` and `lifo`.
pub fn register(registry: &mut Registry) {
    registry.dispatchers.register("fifo", |_| Ok(Box::new(Fifo)));
    registry.dispatchers.register("lifo", |_| Ok(Box::new(Lifo)));
}
