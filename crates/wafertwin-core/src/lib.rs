//! wafertwin-core (M0): canonical schema, ids, plugin registry and event bus.
//!
//! Modules talk to each other only through the types in [`models`]. Parse
//! external JSON with [`from_json`] or [`from_value`]: they reject unknown
//! fields and check value constraints, like the Python reference does.
//!
//! The types are `#[non_exhaustive]` (ADR 0008): new fields come in minor
//! versions. Outside this crate, build them from `default()` (required
//! fields empty or zero, the rest at their serde defaults) or `new(..)`,
//! then set fields, or read them from JSON:
//!
//! ```
//! use wafertwin_core::{ProductSpec, Scenario, ToolGroup, from_json};
//!
//! let scenario = Scenario::new("base").with(|s| {
//!     s.horizon_h = 24.0 * 30.0;
//!     s.failures = false;
//! });
//! assert_eq!(scenario.max_batch_wait_min, 60.0); // a serde default
//!
//! let product: ProductSpec =
//!     from_json(r#"{"id": "P1", "name": "Logic", "route_id": "R1", "wafer_starts_per_month": 5000}"#)?;
//! assert_eq!(product.lot_size, 25);
//!
//! let mut group = ToolGroup::default();
//! group.id = "LITHO".into();
//! group.equipment_type = "LITHO".into();
//! group.count = 3;
//! assert_eq!(group.dispatch_rule, "fifo");
//! # Ok::<(), wafertwin_core::CoreError>(())
//! ```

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
