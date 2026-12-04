//! PCT, sampled: one random priority order and set of change points per run.
//! [`crate::analytical::pct_probability`] enumerates every such choice instead.

use crate::Strategy;
use crate::TaskId;
use rand::seq::SliceRandom;
use rand::{RngExt, SeedableRng, rngs::ChaCha8Rng};

/// PCT, exactly as `RandS` in Figure 7 of Burckhardt et al. (ASPLOS 2010):
///
/// ```text
/// for all t: p[t] <- d + pi(t) - 1
/// while en(S) != {} do
///     t <- element of en(S) such that p[t] maximal
///     S <- S t
///     for all i in {1, ..., d - 1} do
///         if length(S) = k_i then p[t] = d - i
/// ```
///
/// Three details here differ from simpler descriptions of PCT:
///
/// - the change points `k_1, ..., k_{d-1}` are independent and uniform over `1..=k`, so two may be
///   equal;
/// - change point `k_i` sets priority `d - i` based on its *label* `i`, not its position in time,
///   so a later change point can leave a thread at a higher priority than an earlier one did;
/// - the thread demoted is the one that *just ran* step `k_i`, after it runs, even if it is now
///   blocked.
///
/// Every initial priority (`d..d + n`) is above every demoted one (`1..d`). This is the algorithm
/// the bound `1 / (n k^(d-1))` is proven for.
pub struct Pct {
    /// The priority of each task, indexed by [`TaskId::index`]. Higher runs first. Initial
    /// priorities are distinct. Demoted priorities can only tie when a change point repeats on the
    /// same task, which never matters since that task is then alone at that level.
    priorities: [usize; TaskId::COUNT],

    /// `k_1, ..., k_{d-1}` in label order: `change_points[i - 1]` is `k_i`
    change_points: Vec<usize>,

    /// The bug depth being targeted
    depth: usize,

    /// The task that executed the last step, which a change point at this length demotes
    last: Option<TaskId>,
}

impl Pct {
    /// A PCT run with its random choices already made: `priorities` must be a permutation of
    /// `depth..depth + n`, and `change_points` holds `k_1, ..., k_{depth-1}` in label order, each at
    /// least 1. [`crate::analytical::pct_probability`] enumerates every such choice.
    ///
    /// # Panics
    ///
    /// Panics if there are not exactly `depth - 1` change points, or one is 0.
    pub fn new(
        priorities: [usize; TaskId::COUNT],
        change_points: Vec<usize>,
        depth: usize,
    ) -> Self {
        assert_eq!(
            change_points.len(),
            depth.saturating_sub(1),
            "exactly depth - 1 change points"
        );
        assert!(
            change_points.iter().all(|&k| k >= 1),
            "change points count steps from 1"
        );
        Self {
            priorities,
            change_points,
            depth,
            last: None,
        }
    }

    /// One PCT run with its random choices drawn from `seed`.
    ///
    /// `steps` is PCT's `k`, the length of a run, and each change point is drawn from `1..=steps`.
    /// It should be close to the real run length: if it is too large, most change points land after
    /// the run ends, which silently turns PCT into a fixed priority scheduler. Use
    /// `StateGraph::longest_run` when the graph is small enough to enumerate.
    pub fn sample(seed: u64, depth: usize, steps: usize) -> Self {
        // `ChaCha8Rng` so a seed replays the same schedule on every platform and rand version
        let mut rng = ChaCha8Rng::seed_from_u64(seed);

        // a random permutation of `depth..depth + n`, so every initial priority sits above every
        // priority a demotion can assign
        let mut priorities = std::array::from_fn(|i| depth + i);
        priorities.shuffle(&mut rng);

        // a depth d bug needs d - 1 ordering constraints, so d - 1 change points, each drawn on
        // its own
        let change_points = (1..depth)
            .map(|_| rng.random_range(1..=steps.max(1)))
            .collect();

        Self::new(priorities, change_points, depth)
    }
}

impl Pct {
    /// PCT's guarantee: a bug of depth `depth` is found with probability at least
    /// `1 / (n k^(depth - 1))` on runs of at most `k` steps
    #[expect(clippy::cast_precision_loss, reason = "small numbers")]
    pub fn bound(k: usize, depth: usize) -> f64 {
        let exponent = i32::try_from(depth.saturating_sub(1)).unwrap_or(i32::MAX);
        1.0 / (TaskId::COUNT as f64 * (k as f64).powi(exponent))
    }
}

impl Strategy for Pct {
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId {
        // `step` steps have been taken, so this is the check after step `step`, on the task that
        // took it. Labels go in order, so if a change point repeats, the last label's priority
        // wins, as in the paper's loop.
        if let Some(last) = self.last {
            for (i, &k) in self.change_points.iter().enumerate() {
                if k == step {
                    self.priorities[last.index()] = self.depth - (i + 1);
                }
            }
        }

        let task = *enabled
            .iter()
            .max_by_key(|t| self.priorities[t.index()])
            .expect("choose called with no enabled tasks");
        self.last = Some(task);
        task
    }
}

/// Each test checks one sentence of the paper's definition by feeding [`Pct::choose`] made up
/// enabled sets, without a simulation
#[cfg(test)]
mod tests {
    use super::*;
    use TaskId::{Device, Driver};

    const BOTH: &[TaskId] = &[Driver, Device];

    /// Priorities with the driver on top, at depth `d`
    fn driver_first(change_points: Vec<usize>, d: usize) -> Pct {
        Pct::new([d + 1, d], change_points, d)
    }

    /// The choices for steps `0..` given each step's enabled set
    fn schedule(pct: &mut Pct, enabled: &[&[TaskId]]) -> Vec<TaskId> {
        enabled
            .iter()
            .enumerate()
            .map(|(step, enabled)| pct.choose(step, enabled))
            .collect()
    }

    #[test]
    fn without_change_points_the_highest_enabled_task_runs() {
        let mut pct = driver_first(vec![], 1);
        let got = schedule(&mut pct, &[BOTH, BOTH, &[Device], BOTH]);
        assert_eq!(got, [Driver, Driver, Device, Driver]);
    }

    #[test]
    fn a_change_point_demotes_the_task_that_just_ran_after_its_step() {
        // k_1 = 2: the driver takes steps 0 and 1 (lengths 1 and 2), and is demoted after the
        // second, so the device runs from step 2 on
        let mut pct = driver_first(vec![2], 2);
        let got = schedule(&mut pct, &[BOTH, BOTH, BOTH, BOTH]);
        assert_eq!(got, [Driver, Driver, Device, Device]);
    }

    #[test]
    fn a_change_point_at_one_demotes_after_the_first_step() {
        let mut pct = driver_first(vec![1], 2);
        let got = schedule(&mut pct, &[BOTH, BOTH]);
        assert_eq!(got, [Driver, Device]);
    }

    #[test]
    fn the_demoted_task_is_the_one_that_ran_even_if_it_is_now_blocked() {
        // the driver takes step 0 and then blocks; k_1 = 1 demotes it, not the device that runs
        // next. Once the driver is enabled again, the device keeps the processor.
        let mut pct = driver_first(vec![1], 2);
        let got = schedule(&mut pct, &[BOTH, &[Device], BOTH]);
        assert_eq!(got, [Driver, Device, Device]);
    }

    #[test]
    fn a_demotion_happens_even_when_only_one_task_is_enabled() {
        // the device is the only enabled task at step 0 and is demoted after it, so the driver
        // runs from step 1 even though it started below the device
        let mut pct = Pct::new([2, 3], vec![1], 2);
        let got = schedule(&mut pct, &[&[Device], BOTH, BOTH]);
        assert_eq!(got, [Device, Driver, Driver]);
    }

    #[test]
    fn the_label_sets_the_priority_not_the_order_in_time() {
        // d = 3, priorities driver 4, device 3. k_1 = 5 (sets priority 2), k_2 = 2 (sets 1).
        // The driver runs steps 0 and 1, then k_2 demotes it to 1. The device runs steps 2 to 4,
        // then k_1 demotes it to 2, which is still above the driver's 1, so the device keeps
        // running. Had priorities followed time order, the device would drop below the driver.
        let mut pct = driver_first(vec![5, 2], 3);
        let got = schedule(&mut pct, &[BOTH; 7]);
        assert_eq!(
            got,
            [Driver, Driver, Device, Device, Device, Device, Device]
        );
    }

    #[test]
    fn later_labels_go_lower() {
        // the same, with labels in time order: k_1 = 2 (sets 2), k_2 = 5 (sets 1). The device's
        // demotion to 1 puts it below the driver's 2, so the driver runs again from step 5.
        let mut pct = driver_first(vec![2, 5], 3);
        let got = schedule(&mut pct, &[BOTH; 7]);
        assert_eq!(
            got,
            [Driver, Driver, Device, Device, Device, Driver, Driver]
        );
    }

    #[test]
    fn a_repeated_change_point_applies_every_label_in_order() {
        // k_1 = k_2 = 1: the driver gets 2 and then 1, so it ends at 1, below the device either
        // way
        let mut pct = driver_first(vec![1, 1], 3);
        assert_eq!(schedule(&mut pct, &[BOTH, BOTH]), [Driver, Device]);
        assert_eq!(pct.priorities, [1, 3]);
    }

    #[test]
    fn every_initial_priority_is_above_every_demoted_one() {
        for d in 1..6 {
            let pct = Pct::sample(7, d, 20);
            let lowest_initial = *pct.priorities.iter().min().unwrap();
            assert_eq!(lowest_initial, d, "initial priorities start at d");
            // demotions assign d - i for i in 1..d, all below d
            assert!((1..d).all(|i| d - i < lowest_initial));
        }
    }

    #[test]
    fn sampled_choices_are_in_range_and_reach_both_ends() {
        let k = 5;
        let mut seen = [false; 6];
        let mut orders = std::collections::HashSet::new();
        for seed in 0..2_000 {
            let pct = Pct::sample(seed, 3, k);
            assert_eq!(pct.change_points.len(), 2);
            for &c in &pct.change_points {
                assert!((1..=k).contains(&c), "change point {c} outside 1..={k}");
                seen[c] = true;
            }
            let mut sorted = pct.priorities;
            sorted.sort_unstable();
            assert_eq!(sorted, [3, 4], "a permutation of d..d+n");
            orders.insert(pct.priorities);
        }
        assert!(seen[1..].iter().all(|&s| s), "every step in 1..=k drawn");
        assert_eq!(orders.len(), 2, "both priority orders drawn");
    }
}
