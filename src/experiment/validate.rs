//! Validation (plan step 4): sample seeded runs of every strategy and compare them with the exact
//! `p_b` from [`crate::analytical`].
//!
//! For each bug and strategy, seeds run in order from a starting seed until `failures` runs have
//! exposed the bug. A strategy whose exact `p_b` is zero runs a fixed number of times instead, and
//! must never fail.
//!
//! This only records what happened: the exact `p_b`, the counts, and the runs until each failure.
//! The statistics (intervals, goodness of fit) are computed later from the CSV by
//! [`fn@super::report`], so they can change without sampling again.

use super::parallel_map;
use crate::{
    Bug, RunStatus, StrategyChoice,
    analytical::{enumerate, pct_probability, run_length},
    model::{Config, INVARIANTS},
};

/// How long to keep sampling
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// Stop once this many runs have exposed the bug
    pub failures: u64,

    /// Stop after this many runs no matter what, so a tiny `p_b` can't run forever
    pub max_runs: u64,

    /// Runs to try when the exact `p_b` is zero, all of which must pass
    pub zero_runs: u64,

    /// The first seed. Seeds then count up from it.
    pub seed: u64,
}

/// One bug and strategy: the exact `p_b` and what the seeds saw
#[derive(Debug, Clone)]
pub struct ValidationRow {
    pub bug: Bug,
    pub config: Config,
    pub sampler: StrategyChoice,
    pub k: usize,
    pub exact: f64,
    /// The first seed; run `i` used seed `seed + i`
    pub seed: u64,
    pub runs: u64,
    pub failures: u64,
    /// Runs that ended in something other than a clean finish or the bug. Non-zero means the bug
    /// shows up in a way [`Bug::exposed_by`] does not expect
    pub other: u64,
    /// The number of runs up to and including each failure, in order. They sum to at most `runs`;
    /// the difference is the runs after the last failure.
    pub gaps: Vec<u64>,
}

impl ValidationRow {
    /// The columns of the raw CSV, which [`fn@super::report`] reads back
    pub const HEADER: &'static str =
        "bug,number,queue_size,requests,strategy,param,k,exact,seed,runs,failures,other,gaps";

    /// One CSV line. `exact` is written with full precision so the report sees exactly the value
    /// the runs were compared against; `gaps` is space separated.
    pub fn csv(&self) -> String {
        let gaps: Vec<String> = self.gaps.iter().map(u64::to_string).collect();
        format!(
            "{},{},{},{},{},{},{},{:e},{},{},{},{},{}",
            self.bug.name(),
            self.bug.number().unwrap_or(0),
            self.config.queue_size,
            self.config.requests,
            self.sampler.name(),
            self.sampler.param(),
            self.k,
            self.exact,
            self.seed,
            self.runs,
            self.failures,
            self.other,
            gaps.join(" "),
        )
    }
}

/// Validates every bug, configuration and sampler. Each job runs its seeds in order, since the
/// runs until failure depend on that order, and jobs run in parallel.
///
/// # Panics
///
/// Panics if a state graph has more than `max_states` states or a cycle.
pub fn validate(
    bugs: &[Bug],
    configs: &[Config],
    samplers: &[StrategyChoice],
    budget: Budget,
    max_states: usize,
) -> Vec<ValidationRow> {
    let jobs: Vec<_> = bugs
        .iter()
        .flat_map(|&bug| {
            configs.iter().flat_map(move |&config| {
                samplers.iter().map(move |&sampler| (bug, config, sampler))
            })
        })
        .collect();
    parallel_map(jobs, |(bug, config, sampler)| {
        validate_one(bug, config, sampler, budget, max_states)
    })
}

fn validate_one(
    bug: Bug,
    config: Config,
    sampler: StrategyChoice,
    budget: Budget,
    max_states: usize,
) -> ValidationRow {
    let initial = config.simulation(bug);

    // k is the longest run, which also bounds every sampled run, so none hits a step limit
    let k = run_length(&initial, INVARIANTS, max_states)
        .unwrap_or_else(|e| panic!("bug {bug}, {config:?}: {e}"));

    let exact = match sampler {
        StrategyChoice::Policy(policy) => {
            enumerate(initial.clone(), INVARIANTS, &*policy.policy(), max_states)
                .unwrap_or_else(|e| panic!("bug {bug}, {config:?}, {policy:?}: {e}"))
                .absorption_probability(|_, s| bug.exposed_by(s))
        }
        StrategyChoice::Pct { depth } => {
            pct_probability(&initial, INVARIANTS, depth, k, |s| bug.exposed_by(s))
        }
    };

    let (target, max_runs) = if exact > 0.0 {
        (budget.failures, budget.max_runs)
    } else {
        (u64::MAX, budget.zero_runs)
    };

    let mut runs = 0;
    let mut failures = 0;
    let mut other = 0;
    let mut gaps = Vec::new();
    let mut since_failure = 0;
    while failures < target && runs < max_runs {
        let seed = budget.seed.wrapping_add(runs);
        let mut strategy = sampler.strategy(seed, k);
        let status = initial.clone().run(&mut *strategy, INVARIANTS, k).status;
        runs += 1;
        since_failure += 1;
        if bug.exposed_by(&status) {
            failures += 1;
            gaps.push(since_failure);
            since_failure = 0;
        } else if status != RunStatus::Done {
            other += 1;
        }
    }

    ValidationRow {
        bug,
        config,
        sampler,
        k,
        exact,
        seed: budget.seed,
        runs,
        failures,
        other,
        gaps,
    }
}
