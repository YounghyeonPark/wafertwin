//! wafertwin-layout against the Python reference: identical layouts (positions,
//! issues) and `.usda` text (frozen fixtures, tag `python-reference-final`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};
use wafertwin_core::plugins::{PluginError, SolveContext};
use wafertwin_core::*;
use wafertwin_layout::{BayGridSolver, DEFAULT_FOOTPRINT_M, TOOL_GAP_M, generate, register, usda_text};
use wafertwin_numeric::py_round;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn list<T: DeserializeOwned + Validate>(v: &Value) -> Vec<T> {
    v.as_array().unwrap().iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

struct World {
    equipment: BTreeMap<String, EquipmentType>,
    usd_equipment: BTreeMap<String, EquipmentType>,
    fixture: Value,
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| {
        let spec = read(root().join("examples/minifab/fabspec.json"));
        let fixture = read(root().join("crates/wafertwin-layout/tests/fixtures/python.json"));
        World {
            equipment: list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect(),
            usd_equipment: fixture["usd_equipment"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), from_value(v.clone()).unwrap()))
                .collect(),
            fixture,
        }
    })
}

static NONE: BTreeMap<String, EquipmentType> = BTreeMap::new();

impl World {
    fn equipment(&self, name: &Value) -> &BTreeMap<String, EquipmentType> {
        match name.as_str() {
            Some("spec") => &self.equipment,
            Some("usd") => &self.usd_equipment,
            None => &NONE,
            Some(other) => panic!("unknown equipment {other}"),
        }
    }

    fn layout(&self, name: &str) -> Layout {
        from_value(self.fixture["layouts"][name].clone()).unwrap()
    }
}

fn registry() -> Registry {
    let mut r = Registry::new();
    register(&mut r);
    r
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Groups whose two facing rows fit the bay are laid out exactly as in Python;
/// the others (Python's overlap bug) get one row, which must not overlap.
#[test]
fn layouts_match_python_where_rows_fit() {
    let w = world();
    let registry = registry();
    let mut fixed = 0;
    for (name, input) in w.fixture["inputs"].as_object().unwrap() {
        let groups: Vec<ToolGroup> = list(&input["groups"]);
        let site: SiteSpec = from_value(input["site"].clone()).unwrap();
        let equipment = w.equipment(&input["equipment"]);
        let ctx = {
            let mut v = SolveContext::default();
            v.equipment = equipment;
            v
        };
        let ours = generate(&groups, &site, BayGridSolver::NAME, &registry, &ctx).unwrap();
        let python: Layout = from_value(w.fixture["layouts"][name].clone()).unwrap();
        assert_eq!((&ours.id, &ours.site_id, ours.bays.len()), (&python.id, &python.site_id, python.bays.len()));
        for (i, tg) in groups.iter().enumerate() {
            let (fw, depth) = equipment.get(&tg.equipment_type).map_or(DEFAULT_FOOTPRINT_M, |e| e.footprint_m);
            let of = |l: &Layout| -> (Bay, Vec<Placement>) {
                (l.bays[i].clone(), l.placements.iter().filter(|p| p.tool_group == tg.id).cloned().collect())
            };
            let ((bay, tools), (py_bay, py_tools)) = (of(&ours), of(&python));
            if 2.0 * depth <= site.bay_width_m || tg.count == 1 {
                assert_eq!((&bay, &tools), (&py_bay, &py_tools), "{name}/{}: same as Python", tg.id);
                continue;
            }
            fixed += 1;
            assert_eq!((bay.x_m, bay.width_m), (py_bay.x_m, py_bay.width_m), "{name}/{}", tg.id);
            assert!(tools.iter().all(|p| p.rotation_deg == 90.0 && p.x_m == py_round(bay.x_m + depth / 2.0, 3)));
            for pair in tools.windows(2) {
                assert!(pair[1].y_m - pair[0].y_m >= fw + TOOL_GAP_M - 1e-9, "{name}/{}: overlap", tg.id);
            }
            let last = tools.last().unwrap();
            assert!((bay.length_m - (last.y_m + fw / 2.0 + TOOL_GAP_M)).abs() < 1e-9, "{name}/{}: length", tg.id);
        }
        // the width issue is Python's; length issues follow the new bay lengths
        let width_issue =
            |l: &Layout| l.issues.iter().filter(|s| s.starts_with("bays need")).cloned().collect::<Vec<_>>();
        assert_eq!(width_issue(&ours), width_issue(&python), "{name}");
        for b in &ours.bays {
            let flagged = ours.issues.iter().any(|s| s.starts_with(&format!("{}: length", b.id)));
            assert_eq!(flagged, b.length_m > site.cleanroom_length_m, "{name}/{}", b.id);
        }
    }
    assert!(fixed >= 5, "the fixtures exercise the overlap fix ({fixed} groups)");
}

#[test]
fn no_two_tools_overlap() {
    let w = world();
    let registry = registry();
    for (name, input) in w.fixture["inputs"].as_object().unwrap() {
        let groups: Vec<ToolGroup> = list(&input["groups"]);
        let site: SiteSpec = from_value(input["site"].clone()).unwrap();
        let equipment = w.equipment(&input["equipment"]);
        let layout = generate(&groups, &site, BayGridSolver::NAME, &registry, &{
            let mut v = SolveContext::default();
            v.equipment = equipment;
            v
        })
        .unwrap();
        let fp: BTreeMap<&str, (f64, f64)> = groups
            .iter()
            .map(|g| (g.id.as_str(), equipment.get(&g.equipment_type).map_or(DEFAULT_FOOTPRINT_M, |e| e.footprint_m)))
            .collect();
        // footprint (w, d) is turned by 90/270 degrees: d along x, w along y
        let rect = |p: &Placement| {
            let (fw, d) = fp[p.tool_group.as_str()];
            (p.x_m - d / 2.0, p.x_m + d / 2.0, p.y_m - fw / 2.0, p.y_m + fw / 2.0)
        };
        for (i, a) in layout.placements.iter().enumerate() {
            for b in &layout.placements[i + 1..] {
                let (ra, rb) = (rect(a), rect(b));
                let overlap = ra.0 < rb.1 - 1e-9 && rb.0 < ra.1 - 1e-9 && ra.2 < rb.3 - 1e-9 && rb.2 < ra.3 - 1e-9;
                assert!(!overlap, "{name}: {} overlaps {}", a.tool_id, b.tool_id);
            }
        }
    }
}

#[test]
fn a_tool_deeper_than_the_bay_is_an_issue() {
    let w = world();
    let input = &w.fixture["inputs"]["minifab"];
    let groups: Vec<ToolGroup> = list(&input["groups"]);
    let mut site: SiteSpec = from_value(input["site"].clone()).unwrap();
    site.bay_width_m = 3.0;
    let ctx = {
        let mut v = SolveContext::default();
        v.equipment = &w.equipment;
        v
    };
    let layout = generate(&groups, &site, BayGridSolver::NAME, &registry(), &ctx).unwrap();
    assert!(
        layout.issues.iter().any(|s| s == "bay-FURNACE: tool depth 5.0 m exceeds bay width 3.0 m"),
        "{:?}",
        layout.issues
    );
}

fn sensors_for(eq: &EquipmentType) -> Result<Vec<SensorSpec>, String> {
    wafertwin_sensors::sensors_for(Some(eq)).map_err(|e| e.to_string())
}

#[test]
fn usda_matches_python() {
    let w = world();
    for case in w.fixture["usd"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let layout = w.layout(case["layout"].as_str().unwrap());
        let graph = wafertwin_amhs::build_loop(&layout, 3.0, 10);
        let amhs = (case["amhs"] == true).then_some(&graph);
        let of: Option<wafertwin_layout::SensorsOf<'_>> = (case["templates"] == true).then_some(&sensors_for);
        let text = usda_text(&layout, w.equipment(&case["equipment"]), amhs, of).unwrap();
        if sha(&text) != case["sha256"] {
            let theirs = std::fs::read_to_string(root().join(format!("target/parity/usd-{name}.usda")));
            let first = theirs.ok().and_then(|py| {
                py.lines()
                    .zip(text.lines())
                    .enumerate()
                    .find(|(_, (a, b))| a != b)
                    .map(|(i, (a, b))| format!("line {}:\n  python: {a}\n  rust:   {b}", i + 1))
            });
            let _ = std::fs::write(root().join(format!("target/parity/usd-{name}.rust.usda")), &text);
            panic!(
                "{name}: usda differs, {}",
                first.unwrap_or_else(|| "run dump_fixtures.py at tag python-reference-final".into())
            );
        }
    }
}

#[test]
fn tools_stay_in_their_bay_and_rows_face_each_other() {
    let layout = world().layout("minifab");
    let bays: BTreeMap<&str, &Bay> = layout.bays.iter().map(|b| (b.id.as_str(), b)).collect();
    for p in &layout.placements {
        let b = bays[p.bay.as_str()];
        assert!(b.x_m <= p.x_m && p.x_m <= b.x_m + b.width_m, "{}", p.tool_id);
        assert!(0.0 < p.y_m && p.y_m < b.length_m, "{}", p.tool_id);
        assert!(p.rotation_deg == 90.0 || p.rotation_deg == 270.0);
    }
    assert_eq!(layout.placements.len(), 14);
}

#[test]
fn unknown_solver_is_an_error() {
    let w = world();
    let site: SiteSpec = from_value(w.fixture["inputs"]["minifab"]["site"].clone()).unwrap();
    let err = generate(&[], &site, "nope", &registry(), &SolveContext::default()).unwrap_err();
    assert!(matches!(err, PluginError::Unknown { .. }), "{err}");
    assert!(registry().layout_solvers.contains(BayGridSolver::NAME));
}

#[test]
fn sensor_errors_and_bad_rails_are_reported() {
    let w = world();
    let layout = w.layout("minifab");
    let fail = |_: &EquipmentType| -> Result<Vec<SensorSpec>, String> { Err("boom".into()) };
    let err = usda_text(&layout, &w.equipment, None, Some(&fail)).unwrap_err();
    assert!(err.to_string().contains("boom"), "{err}");
    let mut graph = wafertwin_amhs::build_loop(&layout, 3.0, 10);
    graph.edges[0].dst = "missing".into();
    assert!(usda_text(&layout, &w.equipment, Some(&graph), None).is_err());
}
