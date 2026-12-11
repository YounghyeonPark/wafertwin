//! Value constraints that serde cannot express (the Python `Field(gt=..)` rules).

use std::fmt;

/// One broken constraint, e.g. `Route.steps[2].process_time_min: must be > 0, got 0`.
#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// Dotted path to the field.
    pub path: String,
    /// What is wrong.
    pub message: String,
}

/// All constraints an object breaks.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationError(pub Vec<Issue>);

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} validation error(s): ", self.0.len())?;
        for (i, issue) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str("; ")?;
            }
            write!(f, "{}: {}", issue.path, issue.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationError {}

/// Checks the value constraints of a canonical object.
pub trait Validate {
    /// Appends every broken constraint under `path` to `issues`.
    fn check(&self, path: &str, issues: &mut Vec<Issue>);

    /// Returns all broken constraints, or `Ok` if there are none.
    fn validate(&self) -> Result<(), ValidationError> {
        let mut issues = Vec::new();
        self.check(type_name::<Self>(), &mut issues);
        if issues.is_empty() { Ok(()) } else { Err(ValidationError(issues)) }
    }
}

fn type_name<T: ?Sized>() -> &'static str {
    let full = std::any::type_name::<T>();
    full.rsplit("::").next().unwrap_or(full)
}

/// Collects issues for the fields of one object.
pub(crate) struct Checker<'a> {
    path: &'a str,
    issues: &'a mut Vec<Issue>,
}

impl<'a> Checker<'a> {
    pub(crate) fn new(path: &'a str, issues: &'a mut Vec<Issue>) -> Self {
        Self { path, issues }
    }

    fn push(&mut self, field: &str, message: String) {
        self.issues.push(Issue { path: format!("{}.{field}", self.path), message });
    }

    /// `value > min`. NaN fails.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // written this way so that NaN fails
    pub(crate) fn gt(&mut self, field: &str, value: f64, min: f64) -> &mut Self {
        if !(value > min) {
            self.push(field, format!("must be > {min}, got {value}"));
        }
        self
    }

    /// `value >= min`. NaN fails.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // written this way so that NaN fails
    pub(crate) fn ge(&mut self, field: &str, value: f64, min: f64) -> &mut Self {
        if !(value >= min) {
            self.push(field, format!("must be >= {min}, got {value}"));
        }
        self
    }

    /// `value <= max`. NaN fails.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // written this way so that NaN fails
    pub(crate) fn le(&mut self, field: &str, value: f64, max: f64) -> &mut Self {
        if !(value <= max) {
            self.push(field, format!("must be <= {max}, got {value}"));
        }
        self
    }

    /// `value < max`. NaN fails.
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // written this way so that NaN fails
    pub(crate) fn lt(&mut self, field: &str, value: f64, max: f64) -> &mut Self {
        if !(value < max) {
            self.push(field, format!("must be < {max}, got {value}"));
        }
        self
    }

    pub(crate) fn ge_opt(&mut self, field: &str, value: Option<f64>, min: f64) -> &mut Self {
        if let Some(v) = value {
            self.ge(field, v, min);
        }
        self
    }

    /// A rule across fields.
    pub(crate) fn fail(&mut self, field: &str, message: String) -> &mut Self {
        self.push(field, message);
        self
    }

    pub(crate) fn gt_opt(&mut self, field: &str, value: Option<f64>, min: f64) -> &mut Self {
        if let Some(v) = value {
            self.gt(field, v, min);
        }
        self
    }

    pub(crate) fn min_len<T>(&mut self, field: &str, items: &[T], min: usize) -> &mut Self {
        if items.len() < min {
            self.push(field, format!("needs at least {min} item(s), got {}", items.len()));
        }
        self
    }

    /// Validates each element of a nested list.
    pub(crate) fn each<T: Validate>(&mut self, field: &str, items: &[T]) -> &mut Self {
        for (i, item) in items.iter().enumerate() {
            item.check(&format!("{}.{field}[{i}]", self.path), self.issues);
        }
        self
    }
}
