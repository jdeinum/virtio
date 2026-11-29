//! Sans-IO model of the split virtqueue protocol, checked by the harness.
//!
//! The driver and device here never touch memory. Each one is a plain state machine that says what
//! it wants to do next ([`Task::effect`]) and is told what happened ([`Task::complete`]). Whoever
//! drives them (here, [`crate::Simulation`]) owns the memory and decides when each effect
//! takes place.
//!
//! Every effect is exactly one shared access, and therefore exactly one scheduling point. This is
//! what makes the step boundaries (and so `p_b` and the PCT step count `k`) well defined.
//!
//! Memory is sequentially consistent, so there are no fence effects. A missing barrier is planted
//! by reordering states, not discovered by the memory model. Not sure if this will matter yet.

mod device;
mod driver;
mod effect;
mod layout;

pub use device::{Device, DeviceFault, DevicePc};
pub use driver::{Driver, DriverFault, DriverPc};
pub use effect::{Effect, EffectResult, RawDescriptor, Width};
pub use layout::{DESCRIPTOR_SIZE, Layout, descriptor_field};

use std::{
    fmt::{Debug, Display},
    hash::Hash,
};

/// One side of the protocol, written as a state machine.
///
/// The whole state of a task must be in `Self` and must be hashable, so the harness can clone a
/// state, try every successor, and merge states it has already seen.
pub trait Task: Clone + Eq + Hash + Debug {
    /// The bugs this task can report. Kept as a value, not text, so the harness can match on the
    /// kind of failure and states that differ only in wording are never merged or split.
    type Fault: Copy + Eq + Hash + Debug + Display;

    /// What this task does next. Depends only on `self`, so asking twice is harmless.
    fn effect(&self) -> Effect;

    /// Moves the task forward, given the outcome of the effect returned by[`Task::effect`].
    fn complete(&mut self, result: EffectResult);

    /// A bug the task noticed about itself or about what it read, such as a head index the other
    /// side should never have posted. The harness treats it as a failed run.
    fn violation(&self) -> Option<Self::Fault> {
        None
    }
}
