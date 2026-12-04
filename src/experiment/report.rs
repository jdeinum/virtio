//! The analysis half of validation: statistics from the raw CSVs, without running the model
//! (`analysis.rs`, with the maths in `stats.rs`)

mod analysis;
mod stats;

pub use analysis::report;
