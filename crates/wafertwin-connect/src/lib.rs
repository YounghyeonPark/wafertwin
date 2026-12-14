//! wafertwin-connect (M10): bring real fab data in as [`SimEvent`](wafertwin_core::SimEvent)s.
//!
//! Built-in: `replay` re-plays a JSONL event log marked as live, which is
//! handy for testing viewers and analytics. MES, SECS/GEM and OPC UA adapters
//! belong here as [`LiveSource`] plugins in `Registry::live_sources`.
//!
//! Port of the Python reference `wafertwin.connect`.

use std::path::PathBuf;

use wafertwin_core::plugins::{EventStream, LiveSource, PluginConfig, config_error};
use wafertwin_core::{CoreError, Registry, Source, read_jsonl};

/// Re-plays a JSONL event log with every event's `source` set to `live`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplaySource {
    /// The event log; streaming fails without one.
    pub path: Option<PathBuf>,
}

impl ReplaySource {
    /// Registry name.
    pub const NAME: &'static str = "replay";

    /// A source for the log at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: Some(path.into()) }
    }

    /// From plugin config: `null`, a path string, or `{"path": "..."}`.
    pub fn from_config(config: &PluginConfig) -> Result<Self, String> {
        let path = match config {
            PluginConfig::Null => None,
            PluginConfig::String(p) => Some(p.as_str()),
            PluginConfig::Object(m) => match m.get("path") {
                None | Some(PluginConfig::Null) => None,
                Some(PluginConfig::String(p)) => Some(p.as_str()),
                Some(other) => return Err(format!("path must be a string, got {other}")),
            },
            other => return Err(format!("expected a path or {{\"path\": ...}}, got {other}")),
        };
        Ok(Self { path: path.filter(|p| !p.is_empty()).map(PathBuf::from) })
    }
}

impl LiveSource for ReplaySource {
    fn stream(&self) -> Result<EventStream<'_>, CoreError> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| CoreError::Plugin("ReplaySource needs a path to a JSONL event log".into()))?;
        Ok(Box::new(read_jsonl(path)?.map(|ev| {
            ev.map(|e| {
                let mut v = e;
                v.source = Source::Live;
                v
            })
        })))
    }
}

/// Registers the built-in sources.
pub fn register(registry: &mut Registry) {
    registry.live_sources.register(ReplaySource::NAME, |config| match ReplaySource::from_config(config) {
        Ok(s) => Ok(Box::new(s)),
        Err(e) => config_error(e),
    });
}
