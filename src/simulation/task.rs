use crate::{Effect, EffectResult};
use std::fmt::{Debug, Display};
use std::hash::Hash;

/// One side of the protocol, written as a state machine.
///
/// The whole state of a task must live in `Self` and be hashable, so the harness can clone a state,
/// try every successor, and merge states it has already seen.
pub trait Task: Clone + Eq + Hash + Debug {
    /// The bugs this task can report. An enum instead of text, so the harness can match on the kind
    /// of failure, and wording never causes states to merge or split.
    type Fault: Copy + Eq + Hash + Debug + Display;

    /// What this task does next. Depends only on `self`, so calling it twice is safe.
    fn effect(&self) -> Effect;

    /// Moves the task forward, given the outcome of the effect returned by [`Task::effect`].
    fn complete(&mut self, result: EffectResult);

    /// A bug the task noticed about itself or about what it read, such as a head index the other
    /// side should never have posted. The harness treats it as a failed run.
    fn violation(&self) -> Option<Self::Fault> {
        None
    }
}
