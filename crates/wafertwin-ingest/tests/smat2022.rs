//! The SMAT2022 reader on the synthetic `smat2022_mini.xlsx` (see
//! `fixtures/make_smat2022_mini.py`). The real workbooks are not shipped.

use std::path::PathBuf;

use wafertwin_amhs::{shortest_path_m, travel_path_m};
use wafertwin_core::NodeKind;
use wafertwin_ingest::smat2022::read;

fn mini() -> wafertwin_ingest::smat2022::SmatLine {
    read(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/smat2022_mini.xlsx")).unwrap()
}

#[test]
fn rails_ports_and_stockers_become_the_amhs_graph() {
    let line = mini();
    let g = &line.amhs;
    // 16 rail nodes, 7 tool ports, 2 stocker in-ports, the start, 2 bay ports
    assert_eq!(g.nodes.len(), 28);
    assert_eq!((g.nodes[0].id.as_str(), g.nodes[0].kind), ("port-COMMIT1", NodeKind::Stocker), "the start first");
    let kind = |k| g.nodes.iter().filter(|n| n.kind == k).count();
    assert_eq!((kind(NodeKind::Port), kind(NodeKind::Stocker)), (7, 3));
    let tool = g.nodes.iter().find(|n| n.id == "tool-ETC02").unwrap();
    assert_eq!((tool.x_m, tool.y_m, tool.tool_id.as_deref()), (5.0, 9.0, Some("ETC02")));
    // 18 links, 8 split points, 2 x 2 bay port links
    assert_eq!(g.edges.len(), 32);
    assert_eq!((g.vehicles, g.vehicle_speed_m_s), (3, 4.0));
    assert_eq!((g.vehicle_accel_m_s2, g.vehicle_decel_m_s2), (Some(2.0), Some(3.5)));
    // up the bay's rail to the port 8 m in; back out round the bay
    assert_eq!(shortest_path_m(g, "port-A1", "tool-ETC02"), 8.0);
    // up to the bay's end, round it, out, the whole interbay loop and in again
    let back = 3.0 + 10.0 + 11.0 + 1.0 + 10.0 + 10.0 + 5.0 + 3.0 + 40.0 + 3.0 + 5.0 + 1.0;
    assert!((shortest_path_m(g, "tool-ETC02", "port-A1") - back).abs() < 1e-9);
    // the two 1 m curves out of and into the bay run at 1 m/s, not 4: each counts 4 m
    assert!((travel_path_m(g, "tool-ETC02", "port-A1") - (back + 2.0 * 3.0)).abs() < 1e-9);
    // straight links allow 5 m/s, faster than the vehicles: no penalty
    assert_eq!(travel_path_m(g, "port-A1", "tool-ETC02"), 8.0);
    for n in g.nodes.iter().filter(|n| n.kind != NodeKind::Junction) {
        for bay in ["port-A1", "port-A2"] {
            assert!(
                shortest_path_m(g, bay, &n.id).is_finite() && shortest_path_m(g, &n.id, bay).is_finite(),
                "{}",
                n.id
            );
        }
    }
}

#[test]
fn equipment_becomes_bays_and_placements() {
    let line = mini();
    let l = &line.layout;
    let a1 = l.bays.iter().find(|b| b.id == "A1").unwrap();
    // rail x 5-15 m, y 1-12 m; tools reach west to 2.5 m, the stocker east to 17.75 m
    assert_eq!((a1.x_m, a1.y_m, a1.width_m, a1.length_m), (2.5, 1.0, 15.25, 11.0));
    assert_eq!(l.bays.len(), 2, "interbays are not bays");
    assert_eq!(l.placements.len(), 7, "stockers and start/complete points are not tools");
    // Etch_1 stands in A1 (2 tools) and A2 (1): A1 comes last, the simulator's group bay
    let etch: Vec<&str> = l.placements.iter().filter(|p| p.tool_group == "Etch_1").map(|p| p.bay.as_str()).collect();
    assert_eq!(etch, ["A2", "A1", "A1"]);
    let notes = line.notes.join("\n");
    for want in [
        "1 tool groups stand in more than one bay",
        "9 EQPPort ports",
        "2 LSTB ports",
        "1 COMPLETE ports",
        "zone control",
    ] {
        assert!(notes.contains(want), "{want}: {notes}");
    }
}

/// With `WAFERTWIN_SMAT2022=<workbook>` (a real SMAT2022 model, not shipped):
/// every tool's port is reachable from its bay's port and back.
#[test]
fn a_real_workbook_reads_when_given() {
    let Some(path) = std::env::var_os("WAFERTWIN_SMAT2022") else { return };
    let line = read(&PathBuf::from(path)).unwrap();
    assert!(line.layout.placements.len() > 100);
    let g = &line.amhs;
    for p in line.layout.placements.iter().take(60) {
        let (bay, tool) = (format!("port-{}", p.bay), format!("tool-{}", p.tool_id));
        if g.nodes.iter().any(|n| n.id == tool) {
            assert!(shortest_path_m(g, &bay, &tool).is_finite(), "{bay} -> {tool}");
            assert!(shortest_path_m(g, &tool, &bay).is_finite(), "{tool} -> {bay}");
        }
    }
}
