//! Errors shared by wafertwin crates.

use std::path::PathBuf;

use crate::validate::ValidationError;

/// Any error from parsing, validating or reading canonical data.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// Malformed JSON, a wrong type or an unknown field.
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Well-formed JSON that breaks a value constraint.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// A bad line in a JSONL file.
    #[error("{path}:{line}: {source}")]
    Jsonl {
        /// The file.
        path: PathBuf,
        /// 1-based line number.
        line: usize,
        /// What was wrong with the line.
        source: Box<CoreError>,
    },
    /// File system error.
    #[error("{path}: {source}")]
    Io {
        /// The file or directory.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// Anything a plugin reports.
    #[error("{0}")]
    Plugin(String),
}

impl CoreError {
    /// An I/O error on `path`.
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io { path: path.into(), source }
    }
}
