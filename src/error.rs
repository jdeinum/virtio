//! Error types for the harness. [`struct@Error`] is only ever printed, and keeps its representation
//! behind an `Arc` so it is small and cheap to clone.

use std::fmt::{Debug, Display};
use std::sync::Arc;
use thiserror::Error;

/// What went wrong. Only ever printed.
#[derive(Error, Debug)]
pub enum ErrorRepr {
    /// An access outside simulated memory. The correct protocol never does this, but a device
    /// following a stale or garbage descriptor index might.
    #[error("Out of bounds memory access at {addr:#x}")]
    OutOfBounds { addr: u64 },

    /// Exploration stopped because the state graph passed the state limit
    #[error("Too many states: more than {limit} reachable")]
    TooManyStates { limit: usize },

    /// The state graph has a cycle, so there is no longest run (PCT's `k`)
    #[error("Runs are unbounded: the state graph has a cycle")]
    Unbounded,

    #[error("Unexpected error")]
    UnexpectedError(#[from] anyhow::Error),
}

/// The harness's error type. `ErrorRepr` sits behind an `Arc`, so this is always 8 bytes and cheap
/// to clone.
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

impl From<ErrorRepr> for Error {
    fn from(value: ErrorRepr) -> Self {
        Self(Arc::new(value))
    }
}

/// Lets `?` convert anyhow errors. Use it sparingly; a specific error is better.
impl From<anyhow::Error> for Error {
    fn from(value: anyhow::Error) -> Self {
        ErrorRepr::from(value).into()
    }
}
