//! The empirical side: running schedules, one seeded run at a time.
//!
//! [`Simulation::run`](crate::Simulation::run) steps a simulation until the run ends, asking a
//! [`crate::Strategy`] which task goes next. Over many seeds, the rate a bug shows up at approaches
//! the exact `p_b` that [`crate::analytical`] computes from the same step code and distributions.
//! Exact PCT also uses this loop, once per combination of PCT's choices.
//!
//! Every strategy only picks among the enabled tasks. A notification never forces a switch: it
//! makes the waiting task enabled, and the strategy decides when it runs.

mod run;

pub use run::Outcome;
