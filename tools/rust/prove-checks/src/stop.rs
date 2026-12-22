//! The one error: something kept the run from judging, which is never a finding (SH-11).

use std::fmt;
use std::io;
use std::path::Path;

/// Why the run stopped before it could finish. The process exits 2.
#[derive(Debug)]
pub(crate) struct Stop(String);

impl Stop {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// For `map_err`: what was being done to which path when the system refused.
    pub(crate) fn io(doing: &str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let context = format!("{doing} {}", path.display());
        move |error| Self(format!("{context}: {error}"))
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
