//! Running a [`Policy`] by sampling it, which turns a distribution into a [`Strategy`]

use crate::{Policy, Strategy, TaskId};
use rand::{RngExt, SeedableRng, rngs::ChaCha8Rng};

/// Runs a [`Policy`] by sampling it
#[derive(Debug)]
pub struct Sampled<P> {
    policy: P,

    /// `ChaCha8Rng` rather than `SmallRng`: its output is the same across platforms and rand
    /// versions, so a seed always replays the same schedule
    rng: ChaCha8Rng,

    /// The task this strategy picked last
    last: Option<TaskId>,
}

impl<P: Policy> Sampled<P> {
    pub fn new(policy: P, seed: u64) -> Self {
        Self {
            policy,
            rng: ChaCha8Rng::seed_from_u64(seed),
            last: None,
        }
    }
}

impl<P: Policy> Strategy for Sampled<P> {
    fn choose(&mut self, _step: usize, enabled: &[TaskId]) -> TaskId {
        let distribution = self.policy.distribution(self.last, enabled);
        let mut u: f64 = self.rng.random();
        let task = distribution
            .iter()
            .find(|&&(_, p)| {
                u -= p;
                u < 0.0
            })
            // rounding can leave `u` just past the last probability, so fall back to the last task
            .or_else(|| distribution.last())
            .map(|&(task, _)| task)
            .expect("enabled is never empty");
        self.last = Some(task);
        task
    }
}
