//! The analytical side: exact bug finding probabilities, computed instead of sampled.
//!
//! For a [`crate::Policy`], [`enumerate`] builds the Markov chain it induces over global states
//! (`graph.rs`) and `StateGraph::absorption_probability` solves it for `p_b` (`absorption.rs`). PCT
//! is not Markovian in the global state, since its priorities and change points live outside it, so
//! [`pct_probability`] instead enumerates every random choice PCT can make; each choice fixes the
//! whole schedule (`pct.rs`).
//!
//! It uses [`crate::Simulation::step`] and [`crate::Policy::distribution`], the same code
//! [`crate::empirical`] runs, so the exact answers and the sampled runs can't disagree.

mod absorption;
mod graph;
mod pct;
mod run_length;

pub use graph::enumerate;
pub use pct::pct_probability;
pub use run_length::run_length;
