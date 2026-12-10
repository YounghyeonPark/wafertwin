//! Write a [`Layout`] as a plain-text USD (`.usda`) stage, no USD library needed.
//!
//! Each tool is an Xform whose prim name is derived from its tool id, holding a
//! Cube scaled to the equipment footprint, or a reference to `usd_asset` when
//! the catalog gives one. Each designed-in sensor becomes a child Scope with
//! its unit and limits as `fab:` attributes, so live or simulated readings can
//! be bound to the right prim. Open the result in usdview, Omniverse or Blender.
//!
//! As in the Python reference, a tool's equipment type is looked up by its
//! *tool group* id (they are equal in the bay-grid layouts of the examples).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use wafertwin_core::{AmhsGraph, EquipmentType, Layout, SensorSpec, usd_name};
use wafertwin_numeric::py_repr;

use crate::DEFAULT_FOOTPRINT_M;

/// Resolves an equipment type's sensors (e.g. `wafertwin_sensors::sensors_for`, which adds
/// templates). The error is reported as [`LayoutError::Sensors`].
pub type SensorsOf<'a> = &'a dyn Fn(&EquipmentType) -> Result<Vec<SensorSpec>, String>;

/// Errors of the USD export.
#[derive(Debug, thiserror::Error)]
pub enum LayoutError {
    /// `sensors_of` failed.
    #[error("sensors of {equipment}: {message}")]
    Sensors {
        /// Equipment type id.
        equipment: String,
        /// What went wrong.
        message: String,
    },
    /// An AMHS edge names a node that does not exist.
    #[error("AMHS edge refers to unknown node {0:?}")]
    UnknownNode(String),
    /// Writing the file failed.
    #[error("{path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
}

/// The `.usda` text. Without `sensors_of`, only `EquipmentType::sensors` are written.
pub fn usda_text(
    layout: &Layout,
    equipment: &BTreeMap<String, EquipmentType>,
    amhs: Option<&AmhsGraph>,
    sensors_of: Option<SensorsOf<'_>>,
) -> Result<String, LayoutError> {
    let f = py_repr;
    let mut lines: Vec<String> = [
        "#usda 1.0",
        "(",
        "    defaultPrim = \"Fab\"",
        "    metersPerUnit = 1",
        "    upAxis = \"Z\"",
        ")",
        "",
        "def Xform \"Fab\"",
        "{",
        "    def Xform \"Bays\"",
        "    {",
    ]
    .map(String::from)
    .into();
    for b in &layout.bays {
        lines.extend([
            format!("        def Cube \"{}\"", usd_name(&b.id)),
            "        {".into(),
            "            double size = 1".into(),
            format!(
                "            double3 xformOp:translate = ({}, {}, 0.005)",
                f(b.x_m + b.width_m / 2.0),
                f(b.y_m + b.length_m / 2.0)
            ),
            format!("            float3 xformOp:scale = ({}, {}, 0.01)", f(b.width_m), f(b.length_m)),
            "            uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:scale\"]".into(),
            "            color3f[] primvars:displayColor = [(0.85, 0.87, 0.9)]".into(),
            "        }".into(),
        ]);
    }
    lines.extend(["    }".into(), "    def Xform \"Tools\"".into(), "    {".into()]);
    for p in &layout.placements {
        let eq = equipment.get(&p.tool_group);
        let (w, d) = eq.map_or(DEFAULT_FOOTPRINT_M, |e| e.footprint_m);
        let h = eq.map_or(2.5, |e| e.height_m);
        lines.extend([
            format!("        def Xform \"{}\" (", usd_name(&p.tool_id)),
            format!("            customData = {{ string fabId = \"fab://tool/{}\" }}", p.tool_id),
            "        )".into(),
            "        {".into(),
            format!("            double3 xformOp:translate = ({}, {}, 0)", f(p.x_m), f(p.y_m)),
            format!("            float xformOp:rotateZ = {}", f(p.rotation_deg)),
            "            uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateZ\"]".into(),
        ]);
        match eq.and_then(|e| e.usd_asset.as_deref()).filter(|a| !a.is_empty()) {
            Some(asset) => lines.push(format!("            def \"Asset\" ( prepend references = @{asset}@ ) {{}}")),
            None => lines.extend([
                "            def Cube \"Body\"".into(),
                "            {".into(),
                "                double size = 1".into(),
                format!("                double3 xformOp:translate = (0, 0, {})", f(h / 2.0)),
                format!("                float3 xformOp:scale = ({}, {}, {})", f(d), f(w), f(h)),
                "                uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:scale\"]".into(),
                "                color3f[] primvars:displayColor = [(0.35, 0.55, 0.8)]".into(),
                "            }".into(),
            ]),
        }
        let specs = match (eq, sensors_of) {
            (None, _) => Vec::new(),
            (Some(e), None) => e.sensors.clone(),
            (Some(e), Some(of)) => {
                of(e).map_err(|message| LayoutError::Sensors { equipment: e.id.clone(), message })?
            }
        };
        if !specs.is_empty() {
            lines.extend(["            def Scope \"Sensors\"".into(), "            {".into()]);
            for sp in &specs {
                lines.extend([
                    format!("                def Scope \"{}\"", usd_name(&sp.id)),
                    "                {".into(),
                    format!("                    custom string fab:name = \"{}\"", sp.name),
                    format!("                    custom string fab:unit = \"{}\"", sp.unit),
                    format!(
                        "                    custom string fab:sensorId = \"fab://sensor/{}/{}\"",
                        p.tool_id, sp.id
                    ),
                ]);
                if let Some(lo) = sp.low_limit {
                    lines.push(format!("                    custom double fab:lowLimit = {}", f(lo)));
                }
                if let Some(hi) = sp.high_limit {
                    lines.push(format!("                    custom double fab:highLimit = {}", f(hi)));
                }
                lines.push("                }".into());
            }
            lines.push("            }".into());
        }
        lines.push("        }".into());
    }
    lines.push("    }".into());
    if let Some(amhs) = amhs {
        let pts: HashMap<&str, _> = amhs.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
        let node = |id: &str| pts.get(id).copied().ok_or_else(|| LayoutError::UnknownNode(id.into()));
        lines.extend(["    def Xform \"AMHS\"".into(), "    {".into()]);
        for (i, e) in amhs.edges.iter().enumerate() {
            let (a, b) = (node(&e.src)?, node(&e.dst)?);
            lines.extend([
                format!("        def BasisCurves \"rail_{i}\""),
                "        {".into(),
                "            uniform token type = \"linear\"".into(),
                "            int[] curveVertexCounts = [2]".into(),
                format!(
                    "            point3f[] points = [({}, {}, 3.5), ({}, {}, 3.5)]",
                    f(a.x_m),
                    f(a.y_m),
                    f(b.x_m),
                    f(b.y_m)
                ),
                "            float[] widths = [0.15, 0.15]".into(),
                "            color3f[] primvars:displayColor = [(0.9, 0.5, 0.2)]".into(),
                "        }".into(),
            ]);
        }
        lines.push("    }".into());
    }
    lines.extend(["}".into(), String::new()]);
    Ok(lines.join("\n"))
}

/// Writes [`usda_text`] to `path` (with `\n` line ends on every platform), creating its directory.
pub fn export_usda(
    layout: &Layout,
    path: &Path,
    equipment: &BTreeMap<String, EquipmentType>,
    amhs: Option<&AmhsGraph>,
    sensors_of: Option<SensorsOf<'_>>,
) -> Result<(), LayoutError> {
    let text = usda_text(layout, equipment, amhs, sensors_of)?;
    let io = |source| LayoutError::Io { path: path.display().to_string(), source };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    std::fs::write(path, text).map_err(io)
}
