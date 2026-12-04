//! The interface every scheduler runs through

use crate::TaskId;

/// Picks the next task to run, one step at a time
pub trait Strategy {
    /// `enabled` is never empty. `step` counts the steps taken so far in this run.
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId;
}
