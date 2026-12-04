//! Scheduling: which enabled task steps next.
//!
//! - A [`Policy`] (Uniform, Biased, Sticky) is a probability distribution over the enabled tasks.
//!   [`crate::analytical`] follows every branch of it to build a Markov chain.
//! - A [`Strategy`] makes one choice per step, which is what running a schedule needs. [`Sampled`]
//!   turns a policy and a seed into one; [`Pct`] is one already.
//! - [`PolicyChoice`] and [`StrategyChoice`] name a policy or strategy and its parameters, for the
//!   command line and the experiments.

mod choice;
mod pct;
mod policy;
mod sampled;
mod strategy;

pub use choice::{PolicyChoice, StrategyChoice};
pub use pct::Pct;
pub use policy::{Biased, Policy, Sticky, Uniform};
pub use sampled::Sampled;
pub use strategy::Strategy;
