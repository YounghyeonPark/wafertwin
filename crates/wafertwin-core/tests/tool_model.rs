//! `EquipmentType::tools`: tools that fail, are repaired or maintained unlike their type.

use serde_json::json;
use wafertwin_core::{EquipmentType, ToolModel, from_value};

fn etch() -> EquipmentType {
    from_value(json!({
        "id": "ETCH", "name": "Etcher", "footprint_m": [3.0, 2.0], "scrap_on_failure": 0.1,
        "mtbf_h": 300.0, "mttr_h": 8.0, "failure_dist": "weibull", "weibull_shape": 3.0,
        "major_failure": {"probability": 0.1, "mttr_h": 100.0},
        "pm": [{"name": "week", "every_h": 168.0, "duration_h": 4.0, "restoration": 0.5}],
        "tools": {
            "ETCH-02": {"mtbf_h": 100.0, "pm": [{"name": "day", "every_h": 48.0, "duration_h": 2.0}]},
            "ETCH-03": {"mttr_h": 20.0},
        },
    }))
    .unwrap()
}

#[test]
fn a_tool_has_its_own_where_given_and_the_types_elsewhere() {
    let eq = etch();
    let two = eq.of_tool("ETCH-02");
    assert_eq!((two.mtbf_h, two.weibull_shape, two.mttr_h, two.scrap_on_failure), (Some(100.0), 3.0, Some(8.0), 0.1));
    assert_eq!((two.pm.len(), two.pm[0].name.as_str()), (1, "day"));
    assert!(two.major_failure.is_some() && two.tools.is_empty());
    // its own repairs: the type's major failures are not among them
    let three = eq.of_tool("ETCH-03");
    assert_eq!((three.mttr_h, three.major_failure, three.mtbf_h), (Some(20.0), None, Some(300.0)));
    // any other tool is the type
    let mut plain = eq.clone();
    plain.tools.clear();
    assert_eq!(eq.of_tool("ETCH-01"), plain);
    assert_eq!(eq.models().count(), 3);
}

#[test]
fn a_change_to_every_model_keeps_what_differs() {
    let eq = etch();
    assert_eq!(eq.map_models(Clone::clone), eq);
    let twice = eq.map_models(|e| e.clone().with(|e| e.mtbf_h = e.mtbf_h.map(|h| 2.0 * h)));
    assert_eq!(
        (twice.mtbf_h, twice.tools["ETCH-02"].mtbf_h, twice.tools["ETCH-03"].mtbf_h),
        (Some(600.0), Some(200.0), None)
    );
    // tools made like the type have no model of their own any more
    let same = eq.map_models(|e| {
        e.clone().with(|e| (e.mtbf_h, e.mttr_h, e.major_failure, e.pm) = (None, None, None, Vec::new()))
    });
    assert!(same.tools.is_empty());
    // no PMs at all is a difference too
    let none = eq.of_tool("ETCH-01").with(|e| e.pm.clear());
    assert_eq!(ToolModel::between(&eq, &none).pm, Some(Vec::new()));
    let mut longer = eq.clone();
    longer.scale_repairs(2.0);
    assert_eq!(longer.of_tool("ETCH-01").mttr_h, Some(16.0));
    assert_eq!(longer.of_tool("ETCH-02").major_failure.unwrap().mttr_h, 200.0);
    assert_eq!(longer.of_tool("ETCH-03").mttr_h, Some(40.0));
}

#[test]
fn a_tools_model_has_to_make_sense_in_its_type() {
    let bad = |tool: serde_json::Value| {
        let mut v = serde_json::to_value(etch()).unwrap();
        v["tools"] = json!({"ETCH-02": tool});
        from_value::<EquipmentType>(v).unwrap_err().to_string()
    };
    let e = bad(json!({"mtbf_h": 0.0}));
    assert!(e.contains("tools[ETCH-02].mtbf_h"), "{e}");
    let e = bad(json!({"pm": [{"name": "drift", "at_drift": 0.05, "duration_h": 1.0}]}));
    assert!(e.contains("tools[ETCH-02].pm[0].at_drift"), "{e}");
    assert!(bad(json!({"footprint_m": [1.0, 1.0]})).contains("footprint_m"));
}
