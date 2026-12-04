//! The simulation engine: how the driver and device share memory and take steps.
//!
//! A task never touches memory itself. Each task is a sans-IO state machine that says what it wants
//! to do next ([`Task::effect`]) and is told the result ([`Task::complete`]). The [`Simulation`]
//! owns the memory ([`SimMem`]) and decides when each effect happens. The engine is generic over
//! the task types, but there are always two: a driver and a device ([`TaskId`]).
//!
//! Every effect is one shared memory access, and so one scheduling point. That keeps step
//! boundaries well defined, and with them `p_b` and PCT's step count `k`.
//!
//! Memory is sequentially consistent, so there are no fence effects. A missing barrier is planted
//! as the reordering it allows; the memory model does not find it.

mod effect;
mod engine;
mod invariant;
mod memory;
mod task;

pub use effect::{Effect, EffectResult, RawDescriptor, Width};
pub use engine::{RunStatus, Simulation, TaskId, Violation};
pub use invariant::Invariant;
pub use memory::SimMem;
pub use task::Task;
