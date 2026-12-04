//! PCT, exactly: run every random choice PCT can make and count the ones that hit the target

use crate::Pct;
use crate::{Invariant, RunStatus, Simulation, Task, TaskId};

/// The exact probability that one PCT run ends in a state where `is_target` holds.
///
/// PCT's randomness is a uniformly random priority order and `depth - 1` labelled change points
/// `k_1, ..., k_{depth-1}`, each independently uniform over `1..=steps`, the same way
/// [`Pct::sample`] draws them. Each combination fixes the whole schedule, so `p_b` is the fraction
/// of the `n! * steps^(depth - 1)` combinations whose run hits the target. `steps` should be the
/// real run length (`StateGraph::longest_run`); runs are cut off there, and a cut off run ends as
/// [`RunStatus::StepLimit`].
///
/// The cost is one run per combination, so this is meant for small depths: at `depth = 3` and
/// `steps = 300` it is about 180,000 runs.
pub fn pct_probability<Dr: Task, Dv: Task>(
    initial: &Simulation<Dr, Dv>,
    invariants: &[&dyn Invariant<Dr, Dv>],
    depth: usize,
    steps: usize,
    is_target: impl Fn(&RunStatus<Dr, Dv>) -> bool,
) -> f64 {
    let points = depth.saturating_sub(1);
    let max = steps.max(1);

    let mut hits: u64 = 0;
    let mut total: u64 = 0;
    for priorities in permutations(depth) {
        let mut change_points = vec![1; points];
        loop {
            let mut pct = Pct::new(priorities, change_points.clone(), depth);
            let outcome = initial.clone().run(&mut pct, invariants, steps);
            hits += u64::from(is_target(&outcome.status));
            total += 1;

            if !next_tuple(&mut change_points, max) {
                break;
            }
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
    let p = hits as f64 / total as f64;
    p
}

/// Every ordering of the initial priorities `depth..depth + n`, by Heap's algorithm
fn permutations(depth: usize) -> Vec<[usize; TaskId::COUNT]> {
    fn heap(k: usize, a: &mut [usize; TaskId::COUNT], out: &mut Vec<[usize; TaskId::COUNT]>) {
        if k <= 1 {
            out.push(*a);
            return;
        }
        for i in 0..k {
            heap(k - 1, a, out);
            if k.is_multiple_of(2) {
                a.swap(i, k - 1);
            } else {
                a.swap(0, k - 1);
            }
        }
    }

    let mut a = std::array::from_fn(|i| depth + i);
    let mut out = Vec::new();
    heap(TaskId::COUNT, &mut a, &mut out);
    out
}

/// Advances `c`, a tuple in `{1, ..., max}^len`, to the next one like an odometer. Returns `false`
/// after the last tuple.
fn next_tuple(c: &mut [usize], max: usize) -> bool {
    let Some(i) = c.iter().rposition(|&x| x < max) else {
        return false;
    };
    c[i] += 1;
    for x in &mut c[i + 1..] {
        *x = 1;
    }
    true
}

/// NOTE: Made by Claude, see the note in `absorption.rs`
/// I have yet to validate these by hand
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuples_cover_every_labelled_choice() {
        let mut c = vec![1, 1];
        let mut seen = vec![c.clone()];
        while next_tuple(&mut c, 3) {
            seen.push(c.clone());
        }
        // repeats and both orders are separate choices
        assert_eq!(
            seen,
            [
                [1, 1],
                [1, 2],
                [1, 3],
                [2, 1],
                [2, 2],
                [2, 3],
                [3, 1],
                [3, 2],
                [3, 3]
            ]
            .map(Vec::from)
        );

        // no change points is a single, empty choice
        assert!(!next_tuple(&mut [], 3));
    }

    #[test]
    fn permutations_are_distinct_and_complete() {
        let mut all = permutations(3);
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), (1..=TaskId::COUNT).product::<usize>());
    }
}
