//! Scheduling policies: the probability of each task running next.
//!
//! Used by both sides: [`crate::analytical`] follows every branch of a policy with its probability,
//! and [`crate::empirical`] samples one branch per step.

use crate::TaskId;

/// A scheduling policy that only looks at which tasks are enabled and which task ran last.
///
/// Under such a policy a run is a Markov chain over `(state, last task)`, which is what lets
/// [`crate::analytical`] compute `p_b` exactly. [`super::Sampled`] samples the same distribution
/// with a seeded rng, so the chain and the runs always agree.
pub trait Policy {
    /// The probability of picking each task in `enabled`, which is never empty. The probabilities
    /// must sum to one. `last` is the task that took the previous step, `None` on the first step.
    fn distribution(&self, last: Option<TaskId>, enabled: &[TaskId]) -> Vec<(TaskId, f64)>;

    /// Whether [`Policy::distribution`] looks at `last`. If not, [`crate::analytical::enumerate`]
    /// leaves `last` out of the state so the graph isn't doubled for no reason.
    fn uses_last(&self) -> bool {
        false
    }
}

/// Each enabled task with equal probability
#[derive(Debug, Clone, Copy)]
pub struct Uniform;

impl Policy for Uniform {
    #[expect(clippy::cast_precision_loss, reason = "there are at most two tasks")]
    fn distribution(&self, _last: Option<TaskId>, enabled: &[TaskId]) -> Vec<(TaskId, f64)> {
        let p = 1.0 / enabled.len() as f64;
        enabled.iter().map(|&task| (task, p)).collect()
    }
}

/// The driver with probability `driver`, the device otherwise, when both are enabled. Models one
/// side running faster than the other. `driver = 0.5` is [`Uniform`].
#[derive(Debug, Clone, Copy)]
pub struct Biased {
    pub driver: f64,
}

impl Policy for Biased {
    fn distribution(&self, _last: Option<TaskId>, enabled: &[TaskId]) -> Vec<(TaskId, f64)> {
        match enabled {
            [only] => vec![(*only, 1.0)],
            _ => vec![
                (TaskId::Driver, self.driver),
                (TaskId::Device, 1.0 - self.driver),
            ],
        }
    }
}

/// Keeps running the last task with probability `stay` when both are enabled, else switches.
///
/// `1 - stay` is the chance of a context switch at each step, so runs between
/// switches are geometric with mean `1 / (1 - stay)`. `stay = 0.5` is [`Uniform`].
#[derive(Debug, Clone, Copy)]
pub struct Sticky {
    pub stay: f64,
}

impl Policy for Sticky {
    fn distribution(&self, last: Option<TaskId>, enabled: &[TaskId]) -> Vec<(TaskId, f64)> {
        match (enabled, last) {
            ([only], _) => vec![(*only, 1.0)],
            (_, Some(last)) => vec![(last, self.stay), (last.other(), 1.0 - self.stay)],
            (_, None) => Uniform.distribution(None, enabled),
        }
    }

    fn uses_last(&self) -> bool {
        true
    }
}
