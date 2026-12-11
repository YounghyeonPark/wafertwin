//! wafertwin-core (M0): canonical schema, ids, plugin registry and event bus.
//!
//! Modules talk to each other only through the types in [`models`]. Parse
//! external JSON with [`from_json`] or [`from_value`]: they reject unknown
//! fields and check value constraints, like the Python reference does.

pub mod error;
pub mod events;
pub mod ids;
pub mod models;
pub mod plugins;
pub mod schema;
pub mod validate;

pub use error::CoreError;
pub use events::{EventBus, Topic, read_jsonl, write_jsonl};
pub use ids::{fab_uri, product_of_lot, usd_name};
pub use models::*;
pub use plugins::Registry;
pub use validate::{Validate, ValidationError};

use serde::de::DeserializeOwned;

/// Parses and validates one canonical object from JSON text.
pub fn from_json<T: DeserializeOwned + Validate>(text: &str) -> Result<T, CoreError> {
    let obj: T = serde_json::from_str(text)?;
    obj.validate()?;
    Ok(obj)
}

/// Parses and validates one canonical object from a JSON value.
pub fn from_value<T: DeserializeOwned + Validate>(value: serde_json::Value) -> Result<T, CoreError> {
    let obj: T = serde_json::from_value(value)?;
    obj.validate()?;
    Ok(obj)
}
