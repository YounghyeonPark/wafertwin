//! A comparison repeated with other equipment types ([`Verdict`]): the ends
//! of what a log leaves open (`wafertwin fit --equipment-range`), given to
//! `break-even` and `load-curve` as cases.

use std::collections::BTreeMap;

use wafertwin_core::{EquipmentType, Validate};

use super::BoxError;

/// A case: its name and the equipment types that differ in it.
pub type EquipmentCase = (String, BTreeMap<String, EquipmentType>);

/// What a comparison repeated in several cases says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verdict {
    /// The same line is better beyond the 95 % interval in every case
    /// (`true`: the changed one).
    Holds(bool),
    /// One line is clearly better in one case, the other in another: the
    /// answer depends on what the cases differ in, and more seeds do not
    /// change that.
    Depends,
    /// The seeds do not settle every case, and the settled ones agree: more
    /// seeds may, unless the lines are level there.
    Unsettled,
}

impl Verdict {
    /// From each case's better line (`None`: not settled).
    pub(crate) fn of(better: impl IntoIterator<Item = Option<bool>>) -> Self {
        let all: Vec<Option<bool>> = better.into_iter().collect();
        match (all.contains(&Some(true)), all.contains(&Some(false))) {
            (true, true) => Self::Depends,
            (yes, no) if yes != no && !all.contains(&None) => Self::Holds(yes),
            _ => Self::Unsettled,
        }
    }
}

/// Refuses cases without a name or with one taken, cases without equipment,
/// and one seed (no interval, so no verdict).
pub(crate) fn check_cases(cases: &[EquipmentCase], seeds: u32) -> Result<(), BoxError> {
    for (i, (name, types)) in cases.iter().enumerate() {
        if name.is_empty() || cases[..i].iter().any(|(n, _)| n == name) {
            return Err(format!("case name {name:?} is empty or taken").into());
        }
        if types.is_empty() {
            return Err(format!("case {name:?} changes no equipment type").into());
        }
    }
    if !cases.is_empty() && seeds < 2 {
        return Err("cases need at least two seeds".into());
    }
    Ok(())
}

/// `equipment` with the case's types in place of its own.
pub(crate) fn with_case(
    equipment: &BTreeMap<String, EquipmentType>,
    (name, types): &EquipmentCase,
) -> Result<BTreeMap<String, EquipmentType>, BoxError> {
    let mut all = equipment.clone();
    for (id, eq) in types {
        if !all.contains_key(id) {
            return Err(format!("case {name}: {id} is not an equipment type of the spec").into());
        }
        eq.validate().map_err(|e| format!("case {name}: equipment {id}: {e}"))?;
        all.insert(id.clone(), eq.clone());
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::Verdict;

    #[test]
    fn a_verdict_holds_only_when_every_case_is_settled_alike() {
        let (yes, no) = (Some(true), Some(false));
        assert_eq!(Verdict::of([yes, yes]), Verdict::Holds(true));
        assert_eq!(Verdict::of([no, no, no]), Verdict::Holds(false));
        assert_eq!(Verdict::of([yes, None]), Verdict::Unsettled);
        assert_eq!(Verdict::of([None, None]), Verdict::Unsettled);
        assert_eq!(Verdict::of([yes, None, no]), Verdict::Depends);
    }
}
