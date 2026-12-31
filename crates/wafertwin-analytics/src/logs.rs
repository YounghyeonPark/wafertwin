//! Event logs cut down to what the failure fits read ([`FailureLog`]), and
//! whether several of them agree ([`LogAgreement`]).
//!
//! A fab's log of a year holds a handful of the failures that decide about
//! a PM. Several years, or several fabs with the same equipment types, hold
//! more: [`fit_failures_in`](crate::fit_failures_in) fits one model per key
//! to the tools of all logs. A tool belongs to its log: the same id in two
//! logs is two tools, each new at its first event, unless one log carries on
//! where the other ends ([`FailureLog::then`]): then it is one tool that keeps
//! its age.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use wafertwin_core::{EventKind, Name, SimEvent};
use wafertwin_numeric::PyRandom;
use wafertwin_numeric::math::{erfc, exp, ln, pow};
use wafertwin_numeric::{gamma, py_round};

use crate::AnalyticsError;
use crate::repairs::{RepairFit, majors_by_log};

/// Shuffles of the repairs in [`LogAgreement::repairs_p`].
const SHUFFLES: u32 = 4_999;
/// Repairs it takes at least.
const LEAST_REPAIRS: usize = 8;
/// Minutes that may always lie between a log's end and the first event of the
/// one carrying on (a day).
const LEAST_GAP: f64 = 1440.0;

/// What a tool's log says about its failures and PMs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Mark {
    Failure,
    Repair,
    /// The next PM is a maintenance after a condition alarm.
    Predictive,
    Pm,
    /// State DOWN right after a PM or as the first state in a log.
    Down,
    /// The first other state after a PM or in a log.
    Other,
}

/// A tool in the logs that carry each other on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolLog {
    pub id: Name,
    /// Its events in each of them that has any, in order.
    pub spells: Vec<Spell>,
}

/// A tool's events in one log.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spell {
    /// Which of the logs that carry each other on.
    pub part: usize,
    /// Minute of its first event.
    pub since: f64,
    pub marks: Vec<(f64, Mark)>,
    after_pm: bool,
}

/// What happens to a tool, in the logs that carry each other on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    Seen(Mark),
    /// The log ends here and the next carries on.
    Cut,
    /// Broken down at the end of a log and up in a later one: repaired in
    /// between, at a time not known.
    Repaired,
}

impl ToolLog {
    /// Its steps up to the end of `log`, each with its part and minute. A tool a
    /// log does not show had no event in it: what it did goes on.
    pub fn steps(&self, log: &FailureLog) -> Vec<(usize, f64, Step)> {
        let mut out = Vec::with_capacity(self.spells.iter().map(|s| s.marks.len() + 1).sum());
        let (mut in_pm, mut down) = (false, false);
        let mut part = self.spells[0].part;
        for (i, s) in self.spells.iter().enumerate() {
            out.extend((part..s.part).map(|p| (p, log.end(p), Step::Cut)));
            part = s.part;
            let first = s.marks.first();
            if down && !matches!(first, None | Some((_, Mark::Repair | Mark::Down))) {
                out.push((part, s.since, Step::Repaired));
                (in_pm, down) = (false, false);
            }
            // the state a log opens with is not another PM
            let known = i > 0 && in_pm && first == Some(&(log.spans[part].0, Mark::Pm));
            for &(t, mark) in &s.marks[usize::from(known)..] {
                match mark {
                    Mark::Failure => down = true,
                    Mark::Repair => down = false,
                    Mark::Pm => in_pm = true,
                    Mark::Down | Mark::Other => in_pm = false,
                    Mark::Predictive => {}
                }
                out.push((part, t, Step::Seen(mark)));
            }
        }
        out.extend((part..log.spans.len() - 1).map(|p| (p, log.end(p), Step::Cut)));
        out
    }
}

/// One event log cut down to its tools' failures, repairs and PMs: what
/// [`fit_failures_in`](crate::fit_failures_in),
/// [`select_failure_models_in`](crate::select_failure_models_in) and
/// [`down_times_in`](crate::down_times_in) take. Give it the events one by one, in
/// time order, so that a year's log need not fit into memory.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FailureLog {
    pub(crate) tools: Vec<ToolLog>,
    index: HashMap<Name, usize>,
    keys: BTreeMap<String, String>,
    events: usize,
    /// First and last minute of this log and of those carrying it on; one
    /// at least once an event was seen.
    spans: Vec<(f64, f64)>,
    /// Longest time between two events, minutes.
    quiet: f64,
    /// Hours of age of its tools where it starts (NaN: not known; `None`: new
    /// at its first event).
    ages: BTreeMap<String, Option<f64>>,
    /// The age of a tool not in `ages` is not known (else it is new).
    used: bool,
}

impl FailureLog {
    /// The log of `events`.
    pub fn of(events: &[SimEvent]) -> Self {
        let mut log = Self::default();
        events.iter().for_each(|e| log.push(e));
        log
    }

    /// This log with its own map tool id -> key, used instead of the
    /// `key_of` given for all logs (fabs that name their tools differently).
    #[must_use]
    pub fn keyed(mut self, key_of: BTreeMap<String, String>) -> Self {
        self.keys = key_of;
        self
    }

    /// This log with the ages of its tools at its first event: hours the
    /// failure clock ran since the tool was as good as new (its last repair, or
    /// a PM that restores all). Without one a tool is new at its first event, or
    /// of unknown age ([`FailureLog::in_use`]); so is one given NaN or a
    /// negative age.
    #[must_use]
    pub fn aged(mut self, ages: BTreeMap<String, f64>) -> Self {
        let known = |a: f64| if a >= 0.0 && a.is_finite() { a } else { f64::NAN };
        self.ages = ages.into_iter().map(|(tool, a)| (tool, Some(known(a)))).collect();
        self
    }

    /// This log of tools that were in use before it: the fits leave out what a
    /// tool not given an age ([`FailureLog::aged`]) did until it was first as
    /// good as new, by a repair, a maintenance after a condition alarm or a
    /// PM known to restore all.
    #[must_use]
    pub fn in_use(mut self) -> Self {
        self.used = true;
        self
    }

    /// Whether it shows the tool.
    pub fn has(&self, tool: &str) -> bool {
        self.index.contains_key(tool)
    }

    /// The age given to a tool, hours; NaN: not known, `None`: new at its first event.
    pub(crate) fn age(&self, tool: &str) -> Option<f64> {
        self.ages.get(tool).copied().unwrap_or(self.used.then_some(f64::NAN))
    }

    /// This log and `next`, which carries on where it ends (the next year of
    /// the same fab): a tool in both is one tool. Its age, a repair or a PM
    /// under way go on; one that ends this log broken down and is up in `next`
    /// was repaired in between, at a time not known, and starts as new; one that
    /// a log does not show had no event in it, and what it did went on. The
    /// ages given to `next` count for the tools that this log does not show. The
    /// logs stay two for [`FailureFit::agreement`](crate::FailureFit::agreement).
    ///
    /// `next`'s minutes go on from this log's, or start again at 0: they then
    /// count from this log's last event. An error when the time between the two
    /// is longer than a day and three times the longest either is without an
    /// event (a log is missing: what the tools went through is not known), when
    /// they overlap, when either is empty, or when they give a tool different
    /// keys.
    pub fn then(mut self, next: FailureLog) -> Result<FailureLog, AnalyticsError> {
        let order = |text: String| Err(AnalyticsError::LogOrder(text));
        let (Some(&(_, end)), Some(&(start, _))) = (self.spans.last(), next.spans.first()) else {
            return order("a log without events carries nothing on".into());
        };
        let shift = if start >= end { 0.0 } else { end };
        let gap = start + shift - end;
        if gap > LEAST_GAP.max(3.0 * self.quiet.max(next.quiet)) {
            return order(if shift > 0.0 {
                format!("a log carrying on overlaps the one before: it starts at minute {start}, that ends at {end}")
            } else {
                format!(
                    "a log carrying on starts {:.0} h after the end of the one before, longer than they are ever quiet",
                    gap / 60.0
                )
            });
        }
        if let Some((tool, _)) = next.keys.iter().find(|(t, k)| self.keys.get(*t).is_some_and(|own| own != *k)) {
            return order(format!("tool {tool:?} has another key in the log carrying on"));
        }
        let parts = self.spans.len();
        for mut tool in next.tools {
            for s in &mut tool.spells {
                s.part += parts;
                s.since += shift;
                s.marks.iter_mut().for_each(|m| m.0 += shift);
            }
            let Some(&i) = self.index.get(&tool.id) else {
                let age = next.ages.get(&*tool.id).copied().unwrap_or(next.used.then_some(f64::NAN));
                self.ages.insert(tool.id.to_string(), age);
                self.index.insert(tool.id.clone(), self.tools.len());
                self.tools.push(tool);
                continue;
            };
            self.tools[i].spells.append(&mut tool.spells);
        }
        self.keys.extend(next.keys);
        self.events += next.events;
        self.quiet = self.quiet.max(next.quiet).max(gap);
        self.spans.extend(next.spans.iter().map(|&(a, b)| (a + shift, b + shift)));
        Ok(self)
    }

    /// Adds the next event.
    pub fn push(&mut self, e: &SimEvent) {
        self.events += 1;
        match self.spans.last_mut() {
            Some((a, b)) => {
                self.quiet = self.quiet.max(e.t - *b);
                (*a, *b) = (a.min(e.t), b.max(e.t));
            }
            None => self.spans.push((e.t, e.t)),
        }
        let part = self.spans.len() - 1;
        let Some(id) = &e.tool_id else { return };
        let i = match self.index.get(id) {
            Some(&i) => i,
            None => {
                self.index.insert(id.clone(), self.tools.len());
                self.tools.push(ToolLog { id: id.clone(), spells: Vec::new() });
                self.tools.len() - 1
            }
        };
        let spells = &mut self.tools[i].spells;
        if spells.last().is_none_or(|s| s.part < part) {
            // the first state is kept: a PM may have begun in the log before
            spells.push(Spell { part, since: e.t, marks: Vec::new(), after_pm: true });
        }
        let tool = spells.last_mut().expect("just added");
        let mark = match e.kind {
            EventKind::Failure => Mark::Failure,
            EventKind::Repair => Mark::Repair,
            EventKind::PredictiveMaintenance => Mark::Predictive,
            EventKind::ToolState => match e.state.as_deref() {
                Some("PM") => {
                    tool.after_pm = true;
                    Mark::Pm
                }
                _ if !tool.after_pm => return,
                Some("DOWN") => Mark::Down,
                _ => {
                    tool.after_pm = false;
                    Mark::Other
                }
            },
            _ => return,
        };
        tool.marks.push((e.t, mark));
    }

    /// Events seen.
    pub fn events(&self) -> usize {
        self.events
    }

    /// Hours from the first to the last event, of each log carrying on summed.
    pub fn span_h(&self) -> f64 {
        self.spans.iter().map(|(a, b)| (b - a) / 60.0).sum()
    }

    /// Logs it is made of: 1, and one more for each [`FailureLog::then`].
    pub fn parts(&self) -> usize {
        self.spans.len().max(1)
    }

    /// Minute of the first event of a part.
    pub(crate) fn start(&self, part: usize) -> f64 {
        self.spans[part].0
    }

    /// Minute of the last event of a part.
    pub(crate) fn end(&self, part: usize) -> f64 {
        self.spans[part].1
    }

    /// The key of a tool: the log's own map, else `key_of`, else its id up to
    /// the last `-`.
    pub(crate) fn key(&self, tool: &str, key_of: Option<&BTreeMap<String, String>>) -> Result<String, AnalyticsError> {
        match Some(&self.keys).filter(|m| !m.is_empty()).or(key_of.filter(|m| !m.is_empty())) {
            Some(m) => m.get(tool).cloned().ok_or_else(|| AnalyticsError::UnknownTool(tool.into())),
            None => Ok(tool.rsplit_once('-').map_or(tool, |(g, _)| g).to_string()),
        }
    }
}

/// One log's part in a key's fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LogShare {
    /// Which log, from 0 in the order given (those carrying on count too).
    pub log: usize,
    /// Its tools of the key (one that carries on counts in each log).
    pub tools: usize,
    /// Failures observed in it.
    pub failures: usize,
    /// Failures the model fitted to all logs expects in it, for the ages its
    /// tools ran through.
    pub expected_failures: f64,
    /// Repairs seen to their end.
    pub repairs: usize,
    /// Their mean hours.
    pub mttr_h: Option<f64>,
    /// Of them, repairs long enough to be of a major failure (at least as
    /// likely one as a usual repair); when the fit has major failures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub majors: Option<usize>,
    /// Least age of a tool at one of these, hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youngest_major_h: Option<f64>,
}

/// Whether the logs fitted together tell the same story: one model for all is
/// wrong where they do not (another use, other parts, another crew).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LogAgreement {
    /// The logs with tools of the key.
    pub logs: Vec<LogShare>,
    /// p-value of "the tools fail alike in all logs": chi-square of the
    /// failures against those expected, over the logs with at least one
    /// expected (`None` with fewer than two such logs). It sees how often
    /// tools fail, not another shape at the same number of failures.
    pub failures_p: Option<f64>,
    /// p-value of "repairs take as long in all logs": the share of random
    /// distributions of the repairs over the logs whose means lie as far
    /// apart; with 8 or more repairs in two or more logs.
    pub repairs_p: Option<f64>,
    /// p-value of "failures damage the tool as often, from the same age, in
    /// all logs": the likelihood ratio of a probability and start age per log
    /// against the common ones, its distribution drawn from the fit at the ages
    /// seen; when the fit has major failures and two or more were seen.
    /// `repairs_p` hardly sees such a difference: a few long repairs make the
    /// hours of every log vary widely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub majors_p: Option<f64>,
}

/// The agreement of `logs`, `repairs` their repairs `(age, hours)` (one list
/// per log) and `fit` the repairs' common fit.
pub(crate) fn agreement(mut logs: Vec<LogShare>, repairs: &[Vec<(f64, f64)>], fit: Option<&RepairFit>) -> LogAgreement {
    let majors = fit.and_then(|f| majors_by_log(repairs, f));
    if let Some(m) = &majors {
        for (l, &(n, youngest)) in logs.iter_mut().zip(&m.logs) {
            l.majors = Some(n);
            l.youngest_major_h = youngest.map(|a| py_round(a, 1));
        }
    }
    let tested: Vec<&LogShare> = logs.iter().filter(|l| l.expected_failures >= 1.0).collect();
    let failures_p = (tested.len() >= 2).then(|| {
        let x = tested.iter().map(|l| pow(l.failures as f64 - l.expected_failures, 2.0) / l.expected_failures).sum();
        py_round(chi2_tail(x, tested.len() - 1), 6)
    });
    let hours: Vec<Vec<f64>> = repairs.iter().map(|l| l.iter().map(|s| s.1).collect()).collect();
    LogAgreement { failures_p, repairs_p: repairs_p(&hours), majors_p: majors.and_then(|m| m.p), logs }
}

/// Probability that chi-square with `df` >= 1 degrees of freedom reaches `x`.
pub(crate) fn chi2_tail(x: f64, df: usize) -> f64 {
    let h = x / 2.0;
    if df % 2 == 0 {
        // each term e^-h h^j / j!, by its logarithm: h may be large
        let mut term = -h;
        let terms = (0..df / 2).map(|j| {
            if j > 0 {
                term += ln(h / j as f64);
            }
            exp(term)
        });
        return terms.sum::<f64>().min(1.0);
    }
    let sum: f64 = (1..=df / 2).map(|j| pow(h, j as f64 - 0.5) / gamma(j as f64 + 0.5)).sum();
    (erfc(h.sqrt()) + exp(-h) * sum).min(1.0)
}

fn repairs_p(repairs: &[Vec<f64>]) -> Option<f64> {
    let sizes: Vec<usize> = repairs.iter().map(Vec::len).filter(|&n| n > 0).collect();
    let mut hours: Vec<f64> = repairs.iter().flatten().copied().collect();
    if sizes.len() < 2 || hours.len() < LEAST_REPAIRS {
        return None;
    }
    // the sum of squares between the logs, but for constants
    let between = |h: &[f64]| {
        let mut at = 0;
        sizes
            .iter()
            .map(|&n| {
                let s = h[at..at + n].iter().sum::<f64>();
                at += n;
                s * s / n as f64
            })
            .sum::<f64>()
    };
    let least = between(&hours) * (1.0 - 1e-9);
    let mut rng = PyRandom::new(0);
    let mut reached = 1;
    for _ in 0..SHUFFLES {
        for i in (1..hours.len()).rev() {
            hours.swap(i, (rng.random() * (i + 1) as f64) as usize);
        }
        reached += u32::from(between(&hours) >= least);
    }
    Some(f64::from(reached) / f64::from(SHUFFLES + 1))
}

#[cfg(test)]
mod tests {
    use super::chi2_tail;

    #[test]
    fn the_chi_square_tail_is_the_tables() {
        for (df, x) in [(1, 3.841_459), (2, 5.991_465), (3, 7.814_728), (4, 9.487_729), (7, 14.067_140)] {
            assert!((chi2_tail(x, df) - 0.05).abs() < 1e-6, "{df}");
        }
        assert_eq!((chi2_tail(0.0, 3), chi2_tail(0.0, 4)), (1.0, 1.0));
        // far out, where e^-h alone underflows
        assert!((chi2_tail(2000.0, 2000) - 0.496).abs() < 0.01 && chi2_tail(4000.0, 200) == 0.0);
    }
}
