// SPDX-License-Identifier: MPL-2.0

//! What can go wrong, in four kinds the command line maps to exit codes.

use std::fmt;

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Something a run needs is not there — a die, a binary: a loud skip for a trial, exit
    /// 3 for the command line.
    Unavailable(String),
    /// A run failed: the machine refused, exited with an error, or left a file out.
    Run(String),
    /// A snapshot, schema or trace that does not read.
    Format(String),
    /// A request that makes no sense (exit 2).
    Usage(String),
}

impl Error {
    /// The command line's exit code for it (2 usage, 3 not found, 1 any other failure).
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Usage(_) => 2,
            Error::Unavailable(_) => 3,
            Error::Run(_) | Error::Format(_) => 1,
        }
    }

    /// An I/O failure on `path`, as a run failure.
    #[must_use]
    pub fn io(what: &str, path: &std::path::Path, e: &std::io::Error) -> Error {
        Error::Run(format!("cannot {what} {}: {e}", path.display()))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unavailable(why) => write!(f, "unavailable: {why}"),
            Error::Run(why) => write!(f, "run failed: {why}"),
            Error::Format(why) => write!(f, "format: {why}"),
            Error::Usage(why) => write!(f, "usage: {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<ngfxe_testkit::corpus::CacheError> for Error {
    fn from(e: ngfxe_testkit::corpus::CacheError) -> Error {
        match e {
            ngfxe_testkit::corpus::CacheError::Usage(s) => Error::Usage(s),
            ngfxe_testkit::corpus::CacheError::Unavailable(s) => Error::Unavailable(s),
        }
    }
}
