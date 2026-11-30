//! Scheduling strategies, and the loop that runs one seeded schedule.
//!
//! Every strategy only ever picks among the enabled tasks. A notification never forces a switch:
//! it makes the waiting task enabled, and the strategy decides when it runs.

use crate::model::Task;
use crate::simulation::{RunStatus, TaskId};
use rand::seq::{IteratorRandom, SliceRandom};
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

/// Probabilistic concurrency testing
#[derive(Debug)]
pub struct PctBuilder {
    rng: ChaCha8Rng,
    depth: usize,
    max_steps: usize,
}

impl PctBuilder {
    pub fn new(seed: u64, depth: usize, max_steps: usize) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
            depth,
            max_steps,
        }
    }
}

/// PCT, as in Burckhardt et al. (ASPLOS 2010).
///
/// Each task starts with a distinct random priority in `depth..depth + n`, and the highest priority
/// enabled task always runs. At the `j`-th of the `depth - 1` change points the task about to run
/// is demoted to `depth - j`, below every initial priority, which gives each depth `depth` bug at
/// least a `1 / (n * k^(depth - 1))` chance of being hit on a run of `k` steps.
pub struct Pct {
    /// The priority of each task, indexed by [`TaskId::index`]. Higher runs first, and no two
    /// tasks ever share a priority.
    priorities: [usize; TaskId::COUNT],

    /// The steps at which the task about to run gets demoted, in ascending order
    change_points: Vec<usize>,

    /// The bug depth being targeted
    depth: usize,
}

/// A random permutation of `depth..depth + n`, so every initial priority sits above every
/// priority a demotion can assign
fn initial_priorities(rng: &mut ChaCha8Rng, depth: usize) -> [usize; TaskId::COUNT] {
    let mut priorities = std::array::from_fn(|i| depth + i);
    priorities.shuffle(rng);
    priorities
}

impl From<PctBuilder> for Pct {
    fn from(mut value: PctBuilder) -> Self {
        let priorities = initial_priorities(&mut value.rng, value.depth);

        // a depth d bug needs d - 1 ordering constraints, so d - 1 change points. Step 0 is left
        // out since demoting before anything has run only reshuffles the initial priorities.
        let mut change_points =
            (1..value.max_steps).sample(&mut value.rng, value.depth.saturating_sub(1));
        change_points.sort_unstable();

        Self {
            priorities,
            change_points,
            depth: value.depth,
        }
    }
}

impl Pct {
    fn highest_priority(&self, enabled: &[TaskId]) -> TaskId {
        *enabled
            .iter()
            .max_by_key(|t| self.priorities[t.index()])
            .expect("choose called with no enabled tasks")
    }
}

impl Strategy for Pct {
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId {
        let task = self.highest_priority(enabled);

        // at the j-th change point (1 indexed), demote the task that would have run to depth - j
        // and let whichever task now has the highest priority run instead
        if let Ok(j) = self.change_points.binary_search(&step) {
            self.priorities[task.index()] = self.depth - (j + 1);
            return self.highest_priority(enabled);
        }

        task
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
