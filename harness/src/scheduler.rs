//! Scheduling strategies, and the loop that runs one seeded schedule.
//!
//! Every strategy only ever picks among the enabled tasks. A notification never forces a switch:
//! it makes the waiting task enabled, and the strategy decides when it runs.

use crate::model::Task;
use crate::simulation::{RunStatus, TaskId};
use rand::{RngExt, SeedableRng, rngs::ChaCha8Rng};

/// Picks the next task to run
pub trait Strategy {
    /// `enabled` is never empty. `step` counts the steps taken so far in this run.
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId;
}

#[derive(Debug)]
pub struct RandomWalk {
    /// `ChaCha8Rng` rather than `SmallRng`: its output is fixed across platforms and rand versions,
    /// so a seed replays the same schedule forever
    rng: ChaCha8Rng,
}

impl RandomWalk {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
        }
    }
}

impl Strategy for RandomWalk {
    fn choose(&mut self, _step: usize, enabled: &[TaskId]) -> TaskId {
        enabled[self.rng.random_range(0..enabled.len())]
    }
}

/// Replays a recorded schedule, such as [`Outcome::trace`] from a failing run
#[derive(Debug, Clone)]
pub struct Replay {
    trace: Vec<TaskId>,
}

impl Replay {
    pub const fn new(trace: Vec<TaskId>) -> Self {
        Self { trace }
    }
}

impl Strategy for Replay {
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId {
        let task = *self
            .trace
            .get(step)
            .unwrap_or_else(|| panic!("trace ended after {step} steps"));
        assert!(
            enabled.contains(&task),
            "replay diverged at step {step}: {task:?} is not enabled"
        );
        task
    }
}

/// Probabilistic concurreny testing
#[derive(Debug)]
pub struct Pct {
    rng: ChaCha8Rng,
    depth: usize,
    max_steps: usize,
}

impl Pct {
    pub fn new(seed: u64, depth: usize, max_steps: usize) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
            depth,
            max_steps,
        }
    }
}

impl Strategy for Pct {
    fn choose(&mut self, _step: usize, _enabled: &[TaskId]) -> TaskId {
        let _ = (&mut self.rng, self.depth, self.max_steps);
        todo!("PCT")
    }
}

/// The result of one run
#[derive(Debug, Clone)]
pub struct Outcome<Dr: Task, Dv: Task> {
    /// The seed generated for the run
    pub seed: u64,

    /// The status of the run
    pub status: RunStatus<Dr, Dv>,

    /// Every scheduling decision in order. Feed it to [`Replay`] to reproduce the run.
    pub trace: Vec<TaskId>,
}
