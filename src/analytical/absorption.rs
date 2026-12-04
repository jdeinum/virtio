//! Solving the absorbing Markov chain for the probability of ending in a target state

use super::graph::predecessors;

/// NOTE: AI Use | Claude told me this is the best way to solve this problem given the constraints. My
/// understanding was that paths taken are disjoint, and thus their probabilities can be summed. The
/// problem is our graph may contain diamonds, which increases the number of paths exponentially,
/// or cycles, which make the sum infinite. This means we need a special approach to summing them.
/// Everything below this comment including the tests was made by claude.
///
/// The probability that a walk from state 0 ends in a state marked in `target`.
///
/// Write `h(s)` for the probability of ending in a target when starting from `s`. Whatever the walk
/// does first, it lands in some successor `t` with probability `P(s→t)`, and from there its chance
/// is `h(t)`, so
///
/// ```text
/// h(s) = 1                    if s is a target
/// h(s) = 0                    if s is any other terminal
/// h(s) = Σ P(s→t) · h(t)      otherwise
/// ```
///
/// Summing over successors instead of whole paths keeps this tractable. Distinct paths are disjoint
/// events, so `h(0)` is the sum of the probabilities of every path that ends in a target, and the
/// recurrence computes that sum while sharing `h(t)` between all paths through `t`.
pub(super) fn absorption_probability(transitions: &[Vec<(usize, f64)>], target: &[bool]) -> f64 {
    let predecessors = predecessors(transitions);

    // states that can't reach a target have h = 0. Settling them first does two things: it shrinks
    // the problem, and it removes the only thing that can make the linear system unsolvable. A set
    // of states that cycle forever without being absorbed (a livelock) gives `h = Q h` on those
    // rows, which any multiple of a solution also satisfies. Once they are removed, every remaining
    // state can reach a target, so the solution is unique.
    let relevant = can_reach_target(&predecessors, target);
    if !relevant[0] {
        return 0.0;
    }

    // try the cheap exact solve first, and only fall back to the general one if it finds a cycle
    solve_acyclic(transitions, &predecessors, target, &relevant)
        .unwrap_or_else(|| solve_linear(transitions, target, &relevant))
}

/// Which states have a path to a target, found by searching backwards from the targets.
///
/// Searching forwards would take one search per state. Walking the edges in reverse from all
/// targets at once answers it for every state in one pass.
///
/// NOTE: Made by Claude, see note above
fn can_reach_target(predecessors: &[Vec<usize>], target: &[bool]) -> Vec<bool> {
    let mut reached = target.to_vec();
    let mut stack: Vec<usize> = (0..target.len()).filter(|&s| target[s]).collect();
    while let Some(s) = stack.pop() {
        for &p in &predecessors[s] {
            if !reached[p] {
                reached[p] = true;
                stack.push(p);
            }
        }
    }
    reached
}

/// Solves the recurrence in one pass by visiting states in reverse topological order, or returns
/// `None` if the relevant states contain a cycle.
///
/// If the graph is a DAG, there is an order where every state comes after all of its successors. In
/// that order each `h(t)` on the right hand side is already final when `h(s)` is computed, so one
/// pass over the edges gives the exact answer. The model's progress counters only ever grow, so
/// this is the path we expect to take.
///
/// The order comes from Kahn's algorithm run backwards. A state is ready once all of its relevant
/// successors are done; targets have no successors, so they start ready. Finishing a state can make
/// its predecessors ready. If we run out of ready states before finishing them all, the rest wait
/// on each other in a cycle and no such order exists.
///
/// Only edges between relevant states count. An edge into an irrelevant state contributes `p · 0`,
/// so a livelock that can't reach a target does not force the slow path.
///
/// NOTE: Made by Claude, see note above
fn solve_acyclic(
    transitions: &[Vec<(usize, f64)>],
    predecessors: &[Vec<usize>],
    target: &[bool],
    relevant: &[bool],
) -> Option<f64> {
    let n = transitions.len();

    // how many relevant successors each state is still waiting on
    let mut waiting: Vec<usize> = transitions
        .iter()
        .map(|out| out.iter().filter(|&&(t, _)| relevant[t]).count())
        .collect();

    let mut h = vec![0.0; n];
    let mut ready: Vec<usize> = (0..n).filter(|&s| target[s]).collect();
    let mut finished = 0;
    let total = relevant.iter().filter(|&&r| r).count();

    while let Some(s) = ready.pop() {
        h[s] = if target[s] {
            1.0
        } else {
            transitions[s].iter().map(|&(t, p)| p * h[t]).sum()
        };
        finished += 1;

        for &p in &predecessors[s] {
            if relevant[p] {
                waiting[p] -= 1;
                if waiting[p] == 0 {
                    ready.push(p);
                }
            }
        }
    }

    (finished == total).then_some(h[0])
}

/// Solves the recurrence as a linear system, for when the relevant states contain a cycle.
///
/// With a cycle, `h(s)` eventually depends on itself, so no visiting order works, and there are
/// infinitely many paths to sum (once around the loop, twice, ...). Writing the recurrence for
/// every non-target relevant state at once gives `(I - Q) h = b`, where `Q` holds the transitions
/// between those states and `b[s]` is the probability of stepping straight into a target. Solving
/// it sums the infinite series exactly: `h = (I + Q + Q² + ...) b`.
///
/// This is dense Gaussian elimination: `O(m³)` time and `O(m²)` memory in the number of non-target
/// relevant states. That is fine up to a few thousand states; past that it needs a sparse solver.
///
/// NOTE: Made by Claude, see note above
fn solve_linear(transitions: &[Vec<(usize, f64)>], target: &[bool], relevant: &[bool]) -> f64 {
    // number the unknowns: relevant states that are not targets. State 0 is relevant (checked by the
    // caller), and if it were a target the acyclic solve would already have succeeded on it.
    let mut unknown = vec![usize::MAX; transitions.len()];
    let mut m = 0;
    for s in 0..transitions.len() {
        if relevant[s] && !target[s] {
            unknown[s] = m;
            m += 1;
        }
    }

    // build [I - Q | b] as one augmented matrix, row i being the equation for unknown i
    let mut a = vec![vec![0.0; m + 1]; m];
    for (s, out) in transitions.iter().enumerate() {
        let i = unknown[s];
        if i == usize::MAX {
            continue;
        }
        a[i][i] += 1.0;
        for &(t, p) in out {
            if target[t] {
                a[i][m] += p;
            } else if relevant[t] {
                a[i][unknown[t]] -= p;
            }
            // irrelevant successors have h = 0 and drop out
        }
    }

    // forward elimination with partial pivoting: moving the largest remaining entry onto the
    // diagonal avoids dividing by something tiny and blowing up rounding error
    for col in 0..m {
        let pivot = (col..m)
            .max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))
            .unwrap_or(col);
        a.swap(col, pivot);

        let (above, below) = a.split_at_mut(col + 1);
        let pivot_row = &above[col];
        for row in below {
            let factor = row[col] / pivot_row[col];
            if factor != 0.0 {
                for (x, &y) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                    *x = (-factor).mul_add(y, *x);
                }
            }
        }
    }

    // back substitution, from the last unknown up
    let mut h = vec![0.0; m];
    for i in (0..m).rev() {
        let rest: f64 = (i + 1..m).map(|j| a[i][j] * h[j]).sum();
        h[i] = (a[i][m] - rest) / a[i][i];
    }

    h[unknown[0]]
}

/// NOTE: Made by Claude, see note above
/// I have yet to validate these by hand
#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn diamond_counts_both_paths() {
        // 0 → {1, 2} → 3 (target), and 1 also → 4 (other terminal)
        let transitions = vec![
            vec![(1, 0.5), (2, 0.5)],
            vec![(3, 0.5), (4, 0.5)],
            vec![(3, 1.0)],
            vec![],
            vec![],
        ];
        let target = [false, false, false, true, false];
        assert!(close(absorption_probability(&transitions, &target), 0.75));
    }

    #[test]
    fn cycle_sums_the_geometric_series() {
        // a → {target, B}, B → {A, other}: h(A) = 1/2 + 1/4 h(A) = 2/3
        let transitions = vec![
            vec![(2, 0.5), (1, 0.5)],
            vec![(0, 0.5), (3, 0.5)],
            vec![],
            vec![],
        ];
        let target = [false, false, true, false];
        assert!(close(
            absorption_probability(&transitions, &target),
            2.0 / 3.0
        ));
    }

    #[test]
    fn unreachable_target_is_zero() {
        let transitions = vec![vec![(1, 1.0)], vec![], vec![]];
        let target = [false, false, true];
        assert!(close(absorption_probability(&transitions, &target), 0.0));
    }

    #[test]
    fn livelock_away_from_the_target_stays_acyclic() {
        // 0 → {target, 1}, and 1 ↔ 2 loop forever. The loop cannot reach the target, so the fast
        // path should still succeed.
        let transitions = vec![
            vec![(3, 0.5), (1, 0.5)],
            vec![(2, 1.0)],
            vec![(1, 1.0)],
            vec![],
        ];
        let target = [false, false, false, true];
        let predecessors = predecessors(&transitions);
        let relevant = can_reach_target(&predecessors, &target);
        let h = solve_acyclic(&transitions, &predecessors, &target, &relevant);
        assert!(h.is_some_and(|h| close(h, 0.5)));
    }

    #[test]
    fn both_solvers_agree_on_a_dag() {
        let transitions = vec![
            vec![(1, 0.5), (2, 0.5)],
            vec![(3, 0.25), (2, 0.75)],
            vec![(3, 0.5), (4, 0.5)],
            vec![],
            vec![],
        ];
        let target = [false, false, false, true, false];
        let predecessors = predecessors(&transitions);
        let relevant = can_reach_target(&predecessors, &target);
        let fast = solve_acyclic(&transitions, &predecessors, &target, &relevant).unwrap();
        let slow = solve_linear(&transitions, &target, &relevant);
        assert!(close(fast, slow));
    }
}
