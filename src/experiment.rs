//! The report's experiments, each producing one CSV row per measurement.
//!
//! [`pct_sweep`] and [`policy_sweep`] are exact, computed by [`crate::analytical`]. [`fn@validate`]
//! samples seeded runs alongside those exact values and records the raw results; [`fn@report`]
//! reads them back and computes the statistics, so the analysis can change without sampling again.
//! [`Experiment`] and [`Preset`] wrap them for the command line, and [`run_suite`] runs a whole
//! preset. Jobs are independent, so they run on every core.

mod parallel;
mod pct_bound;
mod policies;
mod report;
mod suite;
mod table;
mod validate;

pub use parallel::set_jobs;
pub use pct_bound::{PctRow, pct_sweep};
pub use policies::{PolicyRow, policies, policy_sweep};
pub use report::report;
pub use suite::{Experiment, Preset, run_suite};
pub use table::Table;
pub use validate::{Budget, ValidationRow, validate};

use parallel::{parallel_map, worker_count};
