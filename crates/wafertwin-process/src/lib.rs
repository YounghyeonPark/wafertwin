//! wafertwin-process (M2): route analysis.
//!
//! Wafer-level process simulation (e.g. ViennaPS) plugs in here later.

use wafertwin_core::Route;
use wafertwin_numeric::py_sum;

/// Tool groups in order of first use along the route.
pub fn tool_groups_used(route: &Route) -> Vec<&str> {
    let mut seen: Vec<&str> = Vec::new();
    for s in &route.steps {
        if !seen.contains(&s.tool_group.as_str()) {
            seen.push(&s.tool_group);
        }
    }
    seen
}

/// How many times each tool group is visited (re-entrant flow), in order of first use.
pub fn reentrancy(route: &Route) -> Vec<(&str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in &route.steps {
        match counts.iter_mut().find(|(g, _)| *g == s.tool_group) {
            Some((_, n)) => *n += 1,
            None => counts.push((&s.tool_group, 1)),
        }
    }
    counts
}

/// Expected process time of a lot in minutes: the sum of all step process
/// times, sampled steps weighted by their probability (`Step::expected_min`).
pub fn raw_process_time_min(route: &Route) -> f64 {
    py_sum(route.steps.iter().map(|s| s.expected_min()))
}
