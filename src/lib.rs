//! A deterministic simulation harness for one virtio split virtqueue. It computes the exact chance
//! (`p_b`) that each scheduling strategy exposes each planted bug, and checks it against seeded
//! runs.
//!
//! - `simulation`: the engine. Two sans-IO tasks stepping on shared memory, one access per step.
//! - `model`: the system under test. The virtqueue's driver and device, and the planted bugs.
//! - `scheduling`: who steps next. The policies, PCT, and the `Strategy` they run through.
//! - `analytical`: exact `p_b`, by first-step analysis of a policy's Markov chain or by
//!   enumerating PCT's choices.
//! - `empirical`: seeded runs of a strategy, the measurement a real testing tool makes.
//! - `experiment`: the report's experiments and their statistics.
//! - `cli`: the command line, the crate's only public entry point.
//!
//! The tasks are sans-IO state machines rather than coroutines. Exact `p_b` needs global states
//! that can be cloned, hashed and merged, and a coroutine hides its program counter in its stack.

// how we represent errors in our simulation
mod error;

// the engine, and the virtqueue it simulates
mod model;
mod simulation;

// the strategies under study, and the two ways of measuring them
mod analytical;
mod empirical;
mod scheduling;

// the report's experiments
mod experiment;

// the command line, the crate's only public entry point
mod cli;

// the only function we export
pub use cli::run;

// tests live inside the lib so the public API stays small
#[cfg(test)]
mod tests;

// re-exports, so modules can write `crate::Simulation` instead of the full path
use empirical::Outcome;
use model::{Bug, Device, Driver};
use scheduling::{Pct, Policy, PolicyChoice, Strategy, StrategyChoice, Uniform};
use simulation::{
    Effect, EffectResult, Invariant, RawDescriptor, RunStatus, SimMem, Simulation, Task, TaskId,
    Violation, Width,
};
#[cfg(test)]
use {
    model::Observed,
    scheduling::{Biased, Sampled, Sticky},
};
