//! This module contains the error types for the harness. Same approach as the `virtio` crate,
//! which follows `std::io`: a small public [`ErrorKind`] to match on, and a private representation
//! behind an `Arc`.

use std::fmt::{Debug, Display};
use std::sync::Arc;
use thiserror::Error;

/// The kind of errors the harness may run into, marked non-exhaustive so callers are always
/// expected to handle everything and new kinds can be added freely.
#[derive(Copy, Clone, PartialEq, Debug, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    Unexpected,
    OutOfBounds,
    TooManyStates,
}

/// The representation of our error. This is private and callers can not access it, the only use is
/// printing it.
#[derive(Error, Debug)]
pub enum ErrorRepr {
    /// An access outside simulated memory. A correct protocol never does this (for example, a
    /// device following a stale or garbage descriptor index).
    #[error("Out of bounds memory access at {addr:#x}")]
    OutOfBounds { addr: u64 },

    /// Exploration stopped because the state graph grew past the limit
    #[error("Too many states: more than {limit} reachable")]
    TooManyStates { limit: usize },

    #[error("Unexpected error")]
    UnexpectedError(#[from] anyhow::Error),
}

/// Our harness error. Because `ErrorRepr` is sized, this means our errors are always 8 bytes, and
/// the Arc allows cheap sharing.
#[derive(Clone)]
pub struct Error(Arc<ErrorRepr>);

impl Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl Debug for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&*self.0, f)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match &*self.0 {
            ErrorRepr::UnexpectedError(_) => ErrorKind::Unexpected,
            ErrorRepr::OutOfBounds { .. } => ErrorKind::OutOfBounds,
            ErrorRepr::TooManyStates { .. } => ErrorKind::TooManyStates,
        }
    }
}

impl From<ErrorRepr> for Error {
    fn from(value: ErrorRepr) -> Self {
        Self(Arc::new(value))
    }
}

/// Allows us to use ? on anyhow errors, but they should be used sparingly and more descriptive
/// errors should be preferred
impl From<anyhow::Error> for Error {
    fn from(value: anyhow::Error) -> Self {
        ErrorRepr::from(value).into()
    }
}
