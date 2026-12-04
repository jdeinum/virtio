//! A policy or strategy chosen by name with its parameters, as the command line and experiments use
//! them, and how to build it

use super::{Biased, Pct, Policy, Sampled, Sticky, Strategy, Uniform};

/// A [`Policy`] and its parameter. Also the `analyze` command's policy subcommand.
#[derive(Debug, Clone, Copy, PartialEq, clap::Subcommand)]
pub enum PolicyChoice {
    /// Uniformly random among the enabled tasks
    #[command(name = "random")]
    Uniform,

    /// The driver with probability `driver` when both can run
    Biased {
        #[arg(long)]
        driver: f64,
    },

    /// Keep running the last task with probability `stay` when both can run
    Sticky {
        #[arg(long)]
        stay: f64,
    },
}

impl PolicyChoice {
    /// The name used in CSVs
    pub const fn name(self) -> &'static str {
        match self {
            Self::Uniform => "uniform",
            Self::Biased { .. } => "biased",
            Self::Sticky { .. } => "sticky",
        }
    }

    /// The policy's parameter: the driver's share for biased, the chance of staying for sticky, and
    /// 0.5 for uniform (both of the others match uniform at 0.5)
    pub const fn param(self) -> f64 {
        match self {
            Self::Uniform => 0.5,
            Self::Biased { driver: p } | Self::Sticky { stay: p } => p,
        }
    }

    /// The policy itself, for the analytical side to follow every branch of
    pub fn policy(self) -> Box<dyn Policy> {
        match self {
            Self::Uniform => Box::new(Uniform),
            Self::Biased { driver } => Box::new(Biased { driver }),
            Self::Sticky { stay } => Box::new(Sticky { stay }),
        }
    }

    /// The policy sampled with `seed`, for one run
    pub fn sampled(self, seed: u64) -> Box<dyn Strategy> {
        match self {
            Self::Uniform => Box::new(Sampled::new(Uniform, seed)),
            Self::Biased { driver } => Box::new(Sampled::new(Biased { driver }, seed)),
            Self::Sticky { stay } => Box::new(Sampled::new(Sticky { stay }, seed)),
        }
    }
}

/// Anything a run can be scheduled by: a sampled policy, or PCT at some depth
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StrategyChoice {
    Policy(PolicyChoice),
    Pct { depth: usize },
}

impl StrategyChoice {
    /// The name used in CSVs
    pub const fn name(self) -> &'static str {
        match self {
            Self::Policy(policy) => policy.name(),
            Self::Pct { .. } => "pct",
        }
    }

    /// The parameter used in CSVs: the policy's, or PCT's depth
    #[expect(clippy::cast_precision_loss, reason = "depth is small")]
    pub const fn param(self) -> f64 {
        match self {
            Self::Policy(policy) => policy.param(),
            Self::Pct { depth } => depth as f64,
        }
    }

    /// The seeded strategy for one run. `k` is PCT's run length; the policies ignore it.
    pub fn strategy(self, seed: u64, k: usize) -> Box<dyn Strategy> {
        match self {
            Self::Policy(policy) => policy.sampled(seed),
            Self::Pct { depth } => Box::new(Pct::sample(seed, depth, k)),
        }
    }
}
