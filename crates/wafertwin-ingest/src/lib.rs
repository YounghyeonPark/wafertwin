//! wafertwin-ingest (M1): turn customer inputs into canonical objects.
//!
//! Built-in: `fabspec-json` (a single JSON file with products, site, routes,
//! equipment, and optionally recipes, tool settings and fixed tool groups) and
//! `smt2020-xlsx` (an SMT2020 testbed workbook, see [`smt2020`]); [`synthetic`]
//! generates fab specs of any size. Add DWG/IFC/drawing
//! parsers as [`IngestPlugin`]s in `Registry::ingest`; image-based ingest stays
//! in Python (ADR 0004).
//!
//! Port of the Python reference `wafertwin.ingest`. Every object is validated
//! with [`wafertwin_core::from_value`] (unknown fields and broken constraints are
//! errors, as with pydantic).

pub mod smat2022;
pub mod smt2020;
pub mod synthetic;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;
use wafertwin_core::plugins::{IngestPlugin, PluginError};
use wafertwin_core::{
    CoreError, EquipmentType, ProductSpec, Recipe, Registry, Route, SiteSpec, Step, ToolGroup, ToolSetting, Validate,
    from_value,
};

/// Errors of [`load`].
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// No registered plugin can read the file.
    #[error("no ingest plugin can read {0}")]
    NoReader(PathBuf),
    /// The named plugin does not exist.
    #[error(transparent)]
    Plugin(#[from] PluginError),
    /// A required section is missing or not a list.
    #[error("{0}: missing or not a {1}")]
    Section(&'static str, &'static str),
    /// An object is invalid.
    #[error("{section}[{index}]: {source}")]
    Invalid {
        /// The section, e.g. `routes`.
        section: &'static str,
        /// Position in the section.
        index: usize,
        /// What is wrong.
        source: CoreError,
    },
    /// Reading or parsing failed.
    #[error(transparent)]
    Core(#[from] CoreError),
}

/// Everything the fab spec gives.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FabInputs {
    /// Products with their wafer starts.
    pub products: Vec<ProductSpec>,
    /// The cleanroom.
    pub site: SiteSpec,
    /// Routes by id.
    pub routes: BTreeMap<String, Route>,
    /// Route ids in the order of the spec (a later route with the same id replaces the earlier one in place).
    pub route_order: Vec<String>,
    /// Equipment types by id.
    pub equipment: BTreeMap<String, EquipmentType>,
    /// Recipes by id.
    pub recipes: BTreeMap<String, Recipe>,
    /// Setting history of physical tools.
    pub tool_settings: Vec<ToolSetting>,
    /// Tool groups with fixed counts (e.g. from SMT2020); when given, they
    /// replace the capacity plan. Empty in most specs.
    pub tool_groups: Vec<ToolGroup>,
}

impl FabInputs {
    /// Routes in the order of the spec.
    pub fn routes_in_order(&self) -> impl Iterator<Item = &Route> {
        self.route_order.iter().map(|id| &self.routes[id])
    }

    /// Steps of all routes by id; a later route's step replaces an earlier one with the same id.
    pub fn steps(&self) -> BTreeMap<String, Step> {
        self.routes_in_order().flat_map(|r| &r.steps).map(|s| (s.id.clone(), s.clone())).collect()
    }

    /// Validates a `fabspec-json` document.
    pub fn from_raw(raw: &Value) -> Result<Self, IngestError> {
        let products = section(raw, "products", true)?;
        let site = from_value(raw.get("site").cloned().ok_or(IngestError::Section("site", "object"))?)
            .map_err(|source| IngestError::Invalid { section: "site", index: 0, source })?;
        let mut routes = BTreeMap::new();
        let mut route_order = Vec::new();
        for r in section::<Route>(raw, "routes", true)? {
            if !routes.contains_key(&r.id) {
                route_order.push(r.id.clone());
            }
            routes.insert(r.id.clone(), r);
        }
        let by_id = |v: Vec<EquipmentType>| v.into_iter().map(|e| (e.id.clone(), e)).collect();
        Ok(Self {
            products,
            site,
            routes,
            route_order,
            equipment: by_id(section(raw, "equipment", true)?),
            recipes: section::<Recipe>(raw, "recipes", false)?.into_iter().map(|r| (r.id.clone(), r)).collect(),
            tool_settings: section(raw, "tool_settings", false)?,
            tool_groups: section(raw, "tool_groups", false)?,
        })
    }
}

fn section<T: DeserializeOwned + Validate>(
    raw: &Value,
    name: &'static str,
    required: bool,
) -> Result<Vec<T>, IngestError> {
    let items = match raw.get(name) {
        None if !required => return Ok(Vec::new()),
        None => return Err(IngestError::Section(name, "list")),
        Some(v) => v.as_array().ok_or(IngestError::Section(name, "list"))?,
    };
    items
        .iter()
        .enumerate()
        .map(|(index, v)| from_value(v.clone()).map_err(|source| IngestError::Invalid { section: name, index, source }))
        .collect()
}

/// The `fabspec-json` reader.
#[derive(Debug, Clone, Copy, Default)]
pub struct FabSpecJson;

impl FabSpecJson {
    /// Registry name.
    pub const NAME: &'static str = "fabspec-json";
}

impl IngestPlugin for FabSpecJson {
    fn can_read(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "json")
    }

    fn read(&self, path: &Path) -> Result<Value, CoreError> {
        let text = std::fs::read_to_string(path).map_err(|e| CoreError::io(path, e))?;
        Ok(serde_json::from_str(&text)?)
    }
}

/// Registers the built-in readers.
pub fn register(registry: &mut Registry) {
    registry.ingest.register(FabSpecJson::NAME, |_| Ok(Box::new(FabSpecJson)));
    registry.ingest.register(smt2020::Smt2020Xlsx::NAME, |_| Ok(Box::new(smt2020::Smt2020Xlsx)));
}

/// Reads a fab spec with the named plugin, or the first (by name) that can read `path`.
pub fn load(path: &Path, plugin: Option<&str>, registry: &Registry) -> Result<FabInputs, IngestError> {
    FabInputs::from_raw(&read_raw(path, plugin, registry)?)
}

/// The `fabspec-json` document a plugin makes of `path`, before validation.
pub fn read_raw(path: &Path, plugin: Option<&str>, registry: &Registry) -> Result<Value, IngestError> {
    let reader = match plugin {
        Some(name) => registry.ingest.get(name)?,
        None => registry
            .ingest
            .names()
            .map(|n| registry.ingest.get(n))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .find(|r| r.can_read(path))
            .ok_or_else(|| IngestError::NoReader(path.to_owned()))?,
    };
    Ok(reader.read(path)?)
}
