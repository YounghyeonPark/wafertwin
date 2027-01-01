//! Whether the tools of a key do their PMs at the same time ([`pm_overlaps`]).
//!
//! Tools that start their PM counters together come due together: a group
//! then loses many tools at once, which can cost a line more than the same
//! hours one tool after another. [`plan_pm`](crate::plan_pm) plans one tool
//! and does not see it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wafertwin_core::SimEvent;
use wafertwin_numeric::{PyRandom, py_round};

use crate::AnalyticsError;
use crate::down_times::of_tool;
use crate::logs::FailureLog;

/// Least share of the other tools in a PM during a PM for a test.
const LEAST_TOGETHER: f64 = 0.25;
/// Least ratio of it to the share expected by chance.
const LEAST_RATIO: f64 = 2.0;
/// Draws of the PMs' phases.
const DRAWS: u32 = 999;
/// The p-value below which PMs count as coming together.
const LEVEL: f64 = 0.01;

/// How much the PMs of one key's tools fall together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PmOverlap {
    /// The tools' key (as in [`fit_failures`](crate::fit_failures)).
    pub key: String,
    /// Tools with events.
    pub tools: usize,
    /// PMs seen (maintenances after condition alarms left out).
    pub pms: usize,
    /// Most tools of one log in a PM at the same time.
    pub most: usize,
    /// Mean share of a tool's fellows in a PM too while it is in one: 1 when
    /// all do their PMs at the same time.
    pub together: f64,
    /// That share if each tool did its PMs at times of its own.
    pub expected: f64,
    /// p-value of "each tool's PMs come at times of their own": the share of
    /// 999 draws, each shifting every tool's PMs by a random time, with as much
    /// overlap. `None` when `together` is below a quarter or twice `expected`:
    /// not worth a test.
    pub p: Option<f64>,
}

impl PmOverlap {
    /// Whether the PMs come together: a quarter of the other tools or more, at
    /// least twice what chance gives, and p below 0.01.
    pub fn is_clustered(&self) -> bool {
        self.p.is_some_and(|p| p < LEVEL)
    }
}

/// A tool's PMs in the time it was seen, minutes.
struct ToolPms {
    from: f64,
    to: f64,
    pms: Vec<(f64, f64)>,
}

impl ToolPms {
    fn minutes(&self) -> f64 {
        self.pms.iter().map(|(a, b)| b - a).sum()
    }
}

/// The overlap of the PMs of each key with two tools or more in one log and a
/// PM, over several logs (tools of different logs do not meet). Keys in name
/// order; `key_of` as in [`fit_failures`](crate::fit_failures).
pub fn pm_overlaps_in(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<PmOverlap>, AnalyticsError> {
    // per key, the tools of each log
    let mut keys: BTreeMap<String, BTreeMap<usize, Vec<ToolPms>>> = BTreeMap::new();
    for (i, log) in logs.iter().enumerate() {
        for tool in &log.tools {
            let steps = tool.steps(log);
            let (from, to) = (steps[0].1, steps[steps.len() - 1].1);
            let pms = of_tool(tool, log).spans;
            let key = log.key(&tool.id, key_of)?;
            keys.entry(key).or_default().entry(i).or_default().push(ToolPms { from, to, pms });
        }
    }
    let keys: Vec<(String, Vec<Vec<ToolPms>>)> = keys
        .into_iter()
        .map(|(k, logs)| (k, logs.into_values().filter(|tools| tools.len() > 1).collect::<Vec<_>>()))
        .filter(|(_, logs)| logs.iter().flatten().any(|t| !t.pms.is_empty()))
        .collect();
    Ok(crate::par_map(&keys, |(key, logs)| of_key(key, logs)))
}

/// [`pm_overlaps_in`] of one event stream.
pub fn pm_overlaps(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<PmOverlap>, AnalyticsError> {
    pm_overlaps_in(&[FailureLog::of(events)], key_of)
}

fn of_key(key: &str, logs: &[Vec<ToolPms>]) -> PmOverlap {
    // a tool's fellows in a PM during its PMs, and all its fellows, in minutes
    let possible: f64 = logs.iter().map(|l| (l.len() - 1) as f64 * l.iter().map(ToolPms::minutes).sum::<f64>()).sum();
    let share = |minutes: f64| if possible > 0.0 { minutes / possible } else { 0.0 };
    let mut ends = Vec::new();
    let (mut seen, mut most, mut chance) = (0.0, 0, 0.0);
    for tools in logs {
        let (minutes, peak) = overlap(tools.iter().flat_map(|t| t.pms.iter().copied()), &mut ends);
        seen += minutes;
        most = most.max(peak);
        for (i, a) in tools.iter().enumerate() {
            for b in &tools[i + 1..] {
                let both = a.to.min(b.to) - a.from.max(b.from);
                let parts = (a.to - a.from) * (b.to - b.from);
                if both > 0.0 && parts > 0.0 {
                    chance += 2.0 * a.minutes() * b.minutes() * both / parts;
                }
            }
        }
    }
    let (together, expected) = (share(seen), share(chance));
    let p = (together >= LEAST_TOGETHER && together >= LEAST_RATIO * expected).then(|| {
        let mut random = PyRandom::new(0);
        let mut as_much = 0;
        for _ in 0..DRAWS {
            let mut drawn = 0.0;
            for tools in logs {
                let mut shifted = Vec::new();
                for t in tools {
                    let by = random.random() * (t.to - t.from);
                    for &(a, b) in &t.pms {
                        let long = b - a;
                        let a = if a + by < t.to { a + by } else { a + by - (t.to - t.from) };
                        shifted.push((a, (a + long).min(t.to)));
                        if a + long > t.to {
                            shifted.push((t.from, t.from + (a + long - t.to)));
                        }
                    }
                }
                drawn += overlap(shifted.into_iter(), &mut ends).0;
            }
            as_much += u32::from(drawn >= seen * (1.0 - 1e-9));
        }
        f64::from(as_much + 1) / f64::from(DRAWS + 1)
    });
    PmOverlap {
        key: key.to_string(),
        tools: logs.iter().map(Vec::len).sum(),
        pms: logs.iter().flatten().map(|t| t.pms.len()).sum(),
        most,
        together: py_round(together, 4),
        expected: py_round(expected, 4),
        p,
    }
}

/// Minutes that tools in a PM have fellows in one too, each fellow counted, and
/// the most in a PM at once. `ends` is scratch space.
fn overlap(pms: impl Iterator<Item = (f64, f64)>, ends: &mut Vec<(f64, i32)>) -> (f64, usize) {
    ends.clear();
    ends.extend(pms.filter(|(a, b)| a < b).flat_map(|(a, b)| [(a, 1), (b, -1)]));
    // one that ends as another starts does not overlap it
    ends.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut n, mut most, mut last, mut minutes) = (0i32, 0, 0.0, 0.0);
    for &(t, d) in ends.iter() {
        minutes += f64::from(n * (n - 1)) * (t - last);
        (n, last) = (n + d, t);
        most = most.max(n);
    }
    (minutes, most as usize)
}
