//! Minimal in-process event bus and JSONL event log.
//!
//! Swap [`EventBus`] for a NATS/Kafka adapter in service mode; the interface is
//! just `publish` and `subscribe`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::error::CoreError;
use crate::models::{EventKind, SimEvent};

/// What a subscriber listens to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    /// One event kind.
    Kind(EventKind),
    /// Every event (`"*"` in the Python reference).
    All,
}

impl From<EventKind> for Topic {
    fn from(kind: EventKind) -> Self {
        Self::Kind(kind)
    }
}

type Handler = Box<dyn FnMut(&SimEvent)>;

/// Calls subscribers synchronously, kind-specific ones first, then [`Topic::All`].
#[derive(Default)]
pub struct EventBus {
    by_kind: HashMap<EventKind, Vec<Handler>>,
    all: Vec<Handler>,
}

impl EventBus {
    /// An empty bus.
    pub fn new() -> Self {
        Self::default()
    }

    /// Calls `handler` for every event of `topic`.
    pub fn subscribe(&mut self, topic: impl Into<Topic>, handler: impl FnMut(&SimEvent) + 'static) {
        let handler: Handler = Box::new(handler);
        match topic.into() {
            Topic::Kind(kind) => self.by_kind.entry(kind).or_default().push(handler),
            Topic::All => self.all.push(handler),
        }
    }

    /// Delivers `event` to its subscribers.
    pub fn publish(&mut self, event: &SimEvent) {
        if let Some(handlers) = self.by_kind.get_mut(&event.kind) {
            handlers.iter_mut().for_each(|h| h(event));
        }
        self.all.iter_mut().for_each(|h| h(event));
    }
}

/// Writes one JSON object per line, leaving out empty fields. Returns the count.
pub fn write_jsonl<'a>(events: impl IntoIterator<Item = &'a SimEvent>, path: &Path) -> Result<usize, CoreError> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    }
    let file = File::create(path).map_err(|e| CoreError::io(path, e))?;
    let mut out = BufWriter::new(file);
    let mut n = 0;
    for ev in events {
        serde_json::to_writer(&mut out, ev)?;
        out.write_all(b"\n").map_err(|e| CoreError::io(path, e))?;
        n += 1;
    }
    out.flush().map_err(|e| CoreError::io(path, e))?;
    Ok(n)
}

/// Reads events lazily, skipping blank lines. Errors carry the line number.
pub fn read_jsonl(path: &Path) -> Result<impl Iterator<Item = Result<SimEvent, CoreError>>, CoreError> {
    let file = File::open(path).map_err(|e| CoreError::io(path, e))?;
    let path: PathBuf = path.to_owned();
    Ok(BufReader::new(file).lines().enumerate().filter_map(move |(i, line)| {
        let line = match line {
            Ok(l) => l,
            Err(e) => return Some(Err(CoreError::io(&path, e))),
        };
        if line.trim().is_empty() {
            return None;
        }
        Some(serde_json::from_str::<SimEvent>(&line).map_err(|e| CoreError::Jsonl {
            path: path.clone(),
            line: i + 1,
            source: Box::new(e.into()),
        }))
    }))
}
