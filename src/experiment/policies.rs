//! Exact `p_b` across the Markovian policies and their parameters

use super::parallel_map;
use crate::{
    Bug, PolicyChoice,
    analytical::enumerate,
    model::{Config, INVARIANTS},
};
use std::fmt::Write as _;

/// Exact `p_b` for one bug and configuration under one policy
#[derive(Debug, Clone)]
pub struct PolicyRow {
    pub bug: Bug,
    pub config: Config,
    pub policy: PolicyChoice,
    pub states: usize,
    pub p_b: f64,
    pub expected_steps: Option<f64>,
}

impl PolicyRow {
    pub const HEADER: &'static str = "bug,number,queue_size,requests,policy,param,states,p_b,\
        expected_steps,expected_runs,steps_to_bug";

    pub fn csv(&self) -> String {
        let mut line = format!(
            "{},{},{},{},{},{},{},{:.9e},",
            self.bug.name(),
            self.bug.number().unwrap_or(0),
            self.config.queue_size,
            self.config.requests,
            self.policy.name(),
            self.policy.param(),
            self.states,
            self.p_b,
        );
        if let Some(e) = self.expected_steps {
            let _ = write!(line, "{e:.6}");
        }
        line.push(',');
        if self.p_b > 0.0 {
            let _ = write!(line, "{:.6}", 1.0 / self.p_b);
        }
        line.push(',');
        if let Some(steps) = self.steps_to_bug() {
            let _ = write!(line, "{steps:.6}");
        }
        line
    }

    /// `T(s0) / p_b`, the expected number of steps spent before the bug is found, counting the
    /// runs that miss it. `None` if `p_b` is zero or the run length is undefined.
    pub fn steps_to_bug(&self) -> Option<f64> {
        self.expected_steps
            .filter(|_| self.p_b > 0.0)
            .map(|steps| steps / self.p_b)
    }
}

/// Every policy in a sweep: uniform, then biased and sticky at each of `params`
pub fn policies(params: &[f64]) -> Vec<PolicyChoice> {
    std::iter::once(PolicyChoice::Uniform)
        .chain(params.iter().map(|&driver| PolicyChoice::Biased { driver }))
        .chain(params.iter().map(|&stay| PolicyChoice::Sticky { stay }))
        .collect()
}

/// For every bug, configuration and policy, the exact `p_b` and expected run length
///
/// # Panics
///
/// Panics if a state graph has more than `max_states` states.
pub fn policy_sweep(
    bugs: &[Bug],
    configs: &[Config],
    policies: &[PolicyChoice],
    max_states: usize,
) -> Vec<PolicyRow> {
    let jobs: Vec<_> = bugs
        .iter()
        .flat_map(|&bug| {
            configs
                .iter()
                .flat_map(move |&config| policies.iter().map(move |&policy| (bug, config, policy)))
        })
        .collect();
    parallel_map(jobs, |(bug, config, policy)| {
        let graph = enumerate(
            config.simulation(bug),
            INVARIANTS,
            &*policy.policy(),
            max_states,
        )
        .unwrap_or_else(|e| panic!("bug {bug}, {config:?}, {policy:?}: {e}"));
        PolicyRow {
            bug,
            config,
            policy,
            states: graph.states.len(),
            p_b: graph.absorption_probability(|_, s| bug.exposed_by(s)),
            expected_steps: graph.expected_steps(),
        }
    })
}
