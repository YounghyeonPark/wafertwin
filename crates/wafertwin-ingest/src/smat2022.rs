//! SMAT2022: the AMHS sheets of the Semiconductor Manufacturing with AMHS
//! Testbed (Lee, Song, Chang and Park, WSC 2023), an extension of SMT2020.
//!
//! A SMAT2022 workbook (`SMAT_2022_Model_Data_-_HVLM.xlsx` and its siblings)
//! holds the fab's floor and OHT network; the process data stays in the
//! SMT2020 workbook of the same model ([`crate::smt2020`]). The workbooks
//! carry no license, so wafertwin does not ship them (they are in the
//! authors' repository `github.com/kwoo-lee/SMAT2022`). Coordinates are in
//! millimetres, vehicle speeds in mm/s.
//!
//! | sheet | becomes |
//! | --- | --- |
//! | `Address` | rail junctions (`junction` nodes, same names) |
//! | `Rail` | directed edges, `MAX_SPEED` (m/s) as their `max_speed_m_s`; a link carrying ports is split at them |
//! | `Bay` | the `INTRABAY` bays of the layout, each the box around its rail nodes and tools; an `INTERBAY` holds the main loop |
//! | `Equipment` | placements (centre, the group's tool group); `STOCKER` rows become stockers, `COMMIT` the line's start |
//! | `Port` | per tool its first `EQPPort` (node `tool-{name}`), per stocker its in-port (node `port-{name}`, kind stocker), the first `COMMIT` port (node `port-{name}`, the first stocker: lots start and ship there) |
//! | `VehicleType`, `Vehicle` | `vehicle_speed_m_s`, `vehicle_accel_m_s2`, `vehicle_decel_m_s2` (first type), `vehicles` (rows) |
//!
//! Each intrabay gets a node `port-{bay}` (as the simulator expects) on the
//! first rail node entered from an interbay, joined to it both ways at zero
//! length. The simulator keeps a tool group's queue in one bay (its last
//! placement's), so a group's placements are ordered with its tools in its
//! busiest bay last; its tools elsewhere are reached over the rails from that
//! bay's port, and their lots leave from their own bay. Not modelled, and
//! reported in [`SmatLine::notes`]: zone control units, side-track and
//! under-track buffers (`LSTB`, `RSTB`, `UTB`), the other ports of a tool, the
//! `COMPLETE` ports, the length of curves (taken along their chord) and
//! the vehicles' minimum distance.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use calamine::{Data, Range};
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, Bay, CoreError, Layout, NodeKind, Placement};
use wafertwin_numeric::math::hypot;

use crate::smt2020::{Table, read_sheets};

/// Tool groups of the `Equipment` sheet that are not tools.
pub const NOT_TOOLS: [&str; 3] = ["COMMIT", "COMPLETE", "STOCKER"];

/// The floor and OHT network of a SMAT2022 workbook.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SmatLine {
    /// Bays (the intrabays) and tool placements, in metres.
    pub layout: Layout,
    /// Rails, ports, stockers and vehicles.
    pub amhs: AmhsGraph,
    /// What the workbook has that wafertwin does not model, one line each.
    pub notes: Vec<String>,
}

/// Reads a SMAT2022 model workbook.
pub fn read(path: &Path) -> Result<SmatLine, CoreError> {
    let sheets = read_sheets(path)?;
    convert(&sheets).map_err(|e| CoreError::Plugin(format!("{}: {e}", path.display())))
}

fn table<'a>(sheets: &'a BTreeMap<String, Range<Data>>, name: &'a str) -> Result<Table<'a>, String> {
    sheets.get(name).map(|r| Table::new(name, r)).ok_or_else(|| format!("no sheet {name:?}"))
}

/// The bay of a rail node named `rn_{bay}_{n}`.
fn node_bay(node: &str) -> Option<&str> {
    node.strip_prefix("rn_")?.rsplit_once('_').map(|(bay, _)| bay)
}

struct Equipment {
    name: String,
    group: String,
    bay: String,
    size: (f64, f64),
    at: (f64, f64),
}

fn convert(sheets: &BTreeMap<String, Range<Data>>) -> Result<SmatLine, String> {
    const MM: f64 = 1000.0;
    let mut notes = Vec::new();

    // rail nodes
    let t = table(sheets, "Address")?;
    let mut nodes: Vec<AmhsNode> = Vec::new();
    let mut node_at: HashMap<String, usize> = HashMap::new();
    for row in &t.rows {
        let id = t.need_text(row, "NAME")?;
        let (x, y) = (t.need_num(row, "POSITION_X")? / MM, t.need_num(row, "POSITION_Y")? / MM);
        node_at.insert(id.clone(), nodes.len());
        nodes.push({
            let mut v = AmhsNode::default();
            v.id = id;
            v.x_m = x;
            v.y_m = y;
            v.kind = NodeKind::Junction;
            v.tool_id = None;
            v
        });
    }
    let zcus = t.rows.iter().filter_map(|r| t.text(r, "ZCU_NAME")).collect::<std::collections::BTreeSet<_>>().len();

    // bays
    let t = table(sheets, "Bay")?;
    let mut intrabays = Vec::new();
    let mut interbays = Vec::new();
    for row in &t.rows {
        let name = t.need_text(row, "NAME")?;
        match t.need_text(row, "TYPE")?.to_uppercase().as_str() {
            "INTERBAY" => interbays.push(name),
            _ => intrabays.push(name),
        }
    }

    // rails
    let t = table(sheets, "Rail")?;
    let mut rails: Vec<(String, usize, usize, Option<f64>)> = Vec::new();
    let mut rail_at: HashMap<String, usize> = HashMap::new();
    let mut curves = 0;
    for row in &t.rows {
        let name = t.need_text(row, "NAME")?;
        let node = |col: &str| -> Result<usize, String> {
            let id = t.need_text(row, col)?;
            node_at.get(&id).copied().ok_or_else(|| format!("sheet Rail: {name}: unknown node {id:?}"))
        };
        let (a, b) = (node("FROM_NODE")?, node("TO_NODE")?);
        curves += usize::from(t.num(row, "CURVE").is_some_and(|c| c != 0.0));
        let limit = t.num(row, "MAX_SPEED").filter(|s| *s > 0.0);
        rail_at.insert(name.clone(), rails.len());
        rails.push((name, a, b, limit));
    }

    // equipment
    let t = table(sheets, "Equipment")?;
    let mut equipment = Vec::new();
    for row in &t.rows {
        equipment.push(Equipment {
            name: t.need_text(row, "NAME")?,
            group: t.need_text(row, "TOOL_GROUP")?,
            bay: t.need_text(row, "BAY")?,
            size: (t.need_num(row, "WIDTH")? / MM, t.need_num(row, "HEIGHT")? / MM),
            at: (t.need_num(row, "POSITION_X")? / MM, t.need_num(row, "POSITION_Y")? / MM),
        });
    }
    let group_of: HashMap<&str, &str> = equipment.iter().map(|e| (e.name.as_str(), e.group.as_str())).collect();

    // ports: which ones become nodes, and where on their rail
    let t = table(sheets, "Port")?;
    let mut on_rail: Vec<Vec<(f64, usize)>> = vec![Vec::new(); rails.len()];
    let mut has_port: HashMap<String, ()> = HashMap::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut start: Option<usize> = None;
    for row in &t.rows {
        let name = t.need_text(row, "NAME")?;
        let kind = t.need_text(row, "PORT_TYPE")?;
        let eqp = t.text(row, "EQP_NAME").filter(|e| e != ",").unwrap_or_default();
        let group = group_of.get(eqp.as_str()).copied().unwrap_or("");
        let (id, node_kind, tool) = match (kind.as_str(), group) {
            ("COMMIT", _) if start.is_none() => (format!("port-{eqp}"), NodeKind::Stocker, None),
            ("EQPPort", "STOCKER") if name.ends_with("_INPORT") => (format!("port-{eqp}"), NodeKind::Stocker, None),
            ("EQPPort", g) if !g.is_empty() && !NOT_TOOLS.contains(&g) && !has_port.contains_key(&eqp) => {
                has_port.insert(eqp.clone(), ());
                (format!("tool-{eqp}"), NodeKind::Port, Some(eqp.clone()))
            }
            _ => {
                *skipped.entry(kind).or_default() += 1;
                continue;
            }
        };
        let rail = t.need_text(row, "RAILLINE_NAME")?;
        let r = *rail_at.get(&rail).ok_or_else(|| format!("sheet Port: {name}: unknown rail {rail:?}"))?;
        let (a, b) = (&nodes[rails[r].1], &nodes[rails[r].2]);
        let length = hypot(b.x_m - a.x_m, b.y_m - a.y_m);
        let d = (t.need_num(row, "DISTANCE")? / MM).clamp(0.0, length);
        let f = if length > 0.0 { d / length } else { 0.0 };
        let n = nodes.len();
        nodes.push({
            let mut v = AmhsNode::default();
            v.id = id;
            v.x_m = a.x_m + f * (b.x_m - a.x_m);
            v.y_m = a.y_m + f * (b.y_m - a.y_m);
            v.kind = node_kind;
            v.tool_id = tool;
            v
        });
        on_rail[r].push((d, n));
        if kind == "COMMIT" {
            start = Some(n);
        }
    }

    // edges, split at the ports along each link
    let mut edges = Vec::new();
    let dist = |a: &AmhsNode, b: &AmhsNode| hypot(b.x_m - a.x_m, b.y_m - a.y_m);
    for (r, (_, a, b, limit)) in rails.iter().enumerate() {
        let mut stops = std::mem::take(&mut on_rail[r]);
        stops.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut prev = *a;
        for (_, n) in stops.into_iter().chain([(0.0, *b)]) {
            let length_m = dist(&nodes[prev], &nodes[n]);
            edges.push({
                let mut v = AmhsEdge::new(nodes[prev].id.clone(), nodes[n].id.clone(), length_m);
                v.max_speed_m_s = *limit;
                v
            });
            prev = n;
        }
    }

    // a port per intrabay where the rail enters it from an interbay
    let mut entry: BTreeMap<&str, &str> = BTreeMap::new();
    let mut sorted: Vec<&(String, usize, usize, Option<f64>)> = rails.iter().collect();
    sorted.sort_by(|x, y| x.0.cmp(&y.0));
    for (_, a, b, _) in sorted {
        let (from, to) = (nodes[*a].id.as_str(), nodes[*b].id.as_str());
        let (Some(fb), Some(tb)) = (node_bay(from), node_bay(to)) else { continue };
        if interbays.iter().any(|i| i == fb) && intrabays.iter().any(|i| i == tb) {
            entry.entry(tb).or_insert(to);
        }
    }
    let entry: Vec<(String, String)> = entry.into_iter().map(|(b, n)| (b.to_string(), n.to_string())).collect();
    for (bay, node) in &entry {
        let at = &nodes[node_at[node]];
        let id = format!("port-{bay}");
        let (x_m, y_m) = (at.x_m, at.y_m);
        nodes.push({
            let mut v = AmhsNode::default();
            v.id = id.clone();
            v.x_m = x_m;
            v.y_m = y_m;
            v.kind = NodeKind::Junction;
            v.tool_id = None;
            v
        });
        edges.push(AmhsEdge::new(node.clone(), id.clone(), 0.0));
        edges.push(AmhsEdge::new(id, node.clone(), 0.0));
    }
    for bay in &intrabays {
        if !entry.iter().any(|(b, _)| b == bay) {
            notes.push(format!("bay {bay}: no rail enters it from an interbay (no port-{bay})"));
        }
    }
    // the line's start first among the stockers: the simulator takes the first
    if let Some(s) = start {
        let node = nodes.remove(s);
        nodes.insert(0, node);
    } else {
        notes.push("no COMMIT port: lots start at the line's start, not on the rails".into());
    }

    // bays: the box around their rail nodes and tools
    let mut boxes: BTreeMap<&str, (f64, f64, f64, f64)> = BTreeMap::new();
    let mut grow = |bay: &str, x0: f64, y0: f64, x1: f64, y1: f64| {
        let b = boxes.entry(intrabays.iter().find(|i| *i == bay).map_or("", |s| s.as_str())).or_insert((
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ));
        *b = (b.0.min(x0), b.1.min(y0), b.2.max(x1), b.3.max(y1));
    };
    for n in nodes.iter().filter(|n| n.kind == NodeKind::Junction) {
        if let Some(bay) = node_bay(&n.id) {
            grow(bay, n.x_m, n.y_m, n.x_m, n.y_m);
        }
    }
    for e in &equipment {
        let (hw, hh) = (e.size.0 / 2.0, e.size.1 / 2.0);
        grow(&e.bay, e.at.0 - hw, e.at.1 - hh, e.at.0 + hw, e.at.1 + hh);
    }
    let bays: Vec<Bay> = intrabays
        .iter()
        .filter_map(|id| {
            let (x0, y0, x1, y1) = *boxes.get(id.as_str())?;
            Some({
                let mut v = Bay::default();
                v.id = id.clone();
                v.x_m = x0;
                v.y_m = y0;
                v.width_m = x1 - x0;
                v.length_m = y1 - y0;
                v.faces = Default::default();
                v
            })
        })
        .collect();

    // placements: per group its busiest bay last (the simulator's group bay)
    let tools: Vec<&Equipment> = equipment.iter().filter(|e| !NOT_TOOLS.contains(&e.group.as_str())).collect();
    let mut per_bay: HashMap<(&str, &str), usize> = HashMap::new();
    for e in &tools {
        *per_bay.entry((&e.group, &e.bay)).or_default() += 1;
    }
    let mut main: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    for (&(g, b), &n) in &per_bay {
        let m = main.entry(g).or_insert((b, n));
        if n > m.1 || (n == m.1 && b < m.0) {
            *m = (b, n);
        }
    }
    let spread = main.keys().filter(|g| per_bay.keys().filter(|(h, _)| h == *g).count() > 1).count();
    if spread > 0 {
        notes.push(format!(
            "{spread} tool groups stand in more than one bay: their queue is in the bay with most of their \
             tools, lots ride on over the rails to the others and leave from there"
        ));
    }
    let mut ordered: Vec<(usize, &Equipment)> = tools.iter().enumerate().map(|(k, e)| (k, *e)).collect();
    ordered.sort_by_key(|(k, e)| (e.bay == main[e.group.as_str()].0, *k));
    let placements = ordered
        .into_iter()
        .map(|(_, e)| {
            let mut v = Placement::default();
            v.tool_id = e.name.clone();
            v.tool_group = e.group.clone();
            v.bay = e.bay.clone();
            v.x_m = e.at.0;
            v.y_m = e.at.1;
            v.rotation_deg = 0.0;
            v
        })
        .collect::<Vec<_>>();
    let unported = tools.iter().filter(|e| !has_port.contains_key(&e.name)).count();
    if unported > 0 {
        notes.push(format!("{unported} tools have no EQPPort"));
    }

    // vehicles
    let t = table(sheets, "VehicleType")?;
    let speed = t.rows.first().map(|r| t.need_num(r, "MAX_SPEED")).transpose()?.map_or(5.0, |s| s / MM);
    let ramp = |col: &str| t.rows.first().and_then(|r| t.num(r, col)).filter(|&x| x > 0.0).map(|x| x / MM);
    let (accel, decel) = (ramp("ACCELERATION"), ramp("DECELERATION"));
    let vehicles = table(sheets, "Vehicle")?.rows.len();

    if zcus > 0 {
        notes.push(format!("{zcus} zone control units are not modelled"));
    }
    for (kind, n) in &skipped {
        notes.push(format!("{n} {kind} ports are not modelled"));
    }
    if curves > 0 {
        notes.push(format!("{curves} curves are taken along their chord, at their speed limit"));
    }
    notes.push("vehicle minimum distance is not modelled (rail blocking spacing stands for it)".into());

    let pid = "smat2022".to_string();
    Ok(SmatLine {
        layout: {
            let mut v = Layout::default();
            v.id = pid.clone();
            v.site_id = pid.clone();
            v.bays = bays;
            v.placements = placements;
            v.issues = Vec::new();
            v
        },
        amhs: {
            let mut v = AmhsGraph::default();
            v.id = pid;
            v.nodes = nodes;
            v.edges = edges;
            v.vehicle_speed_m_s = speed;
            v.vehicle_accel_m_s2 = accel;
            v.vehicle_decel_m_s2 = decel.filter(|_| accel.is_some());
            v.vehicles = u32::try_from(vehicles).unwrap_or(u32::MAX);
            v
        },
        notes,
    })
}
