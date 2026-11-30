//! Builds the Markov chain that [`crate::RandomWalk`] induces over global states, for computing
//! `p_b` exactly.
//!
//! States are merged by equality, so the graph has one node per distinct [`Simulation`], not one per
//! schedule. It uses [`Simulation::step`], the same code a run uses, so the model cannot drift from
//! the harness.

use crate::model::Task;
use crate::{
    error::{ErrorRepr, Result},
    invariant::Invariant,
    simulation::{RunStatus, Simulation, TaskId},
};
use std::collections::{HashMap, VecDeque};

/// The reachable state graph under random walk
#[derive(Debug, Clone)]
pub struct StateGraph<Dr: Task, Dv: Task> {
    /// Every reachable state. Index 0 is the initial state.
    pub states: Vec<Simulation<Dr, Dv>>,

    /// The status of each state
    pub status: Vec<RunStatus<Dr, Dv>>,

    /// Outgoing transitions of each state as `(target, probability)`, with duplicate targets
    /// merged. Empty for terminal states.
    pub transitions: Vec<Vec<(usize, f64)>>,
}

/// Enumerates every state reachable from `initial`, breadth first.
///
/// # Errors
///
/// Returns an [`ErrorKind::TooManyStates`](crate::ErrorKind::TooManyStates) error if more than `max_states` distinct states are reachable.
pub fn enumerate_random_walk<Dr: Task, Dv: Task>(
    initial: Simulation<Dr, Dv>,
    invariants: &[&dyn Invariant<Dr, Dv>],
    max_states: usize,
) -> Result<StateGraph<Dr, Dv>> {
    let mut graph = StateGraph {
        states: Vec::new(),
        status: Vec::new(),
        transitions: Vec::new(),
    };
    let mut index: HashMap<Simulation<Dr, Dv>, usize> = HashMap::new();
    let mut queue = VecDeque::new();

    // returns the index of the state, or inserts a new entry into all lists if it does not exist
    let mut intern = |world: Simulation<Dr, Dv>,
                      graph: &mut StateGraph<Dr, Dv>,
                      queue: &mut VecDeque<usize>|
     -> Result<usize> {
        if let Some(&id) = index.get(&world) {
            return Ok(id);
        }
        if graph.states.len() == max_states {
            return Err(ErrorRepr::TooManyStates { limit: max_states }.into());
        }

        // always put the new state at the end
        let id = graph.states.len();
        graph.status.push(world.status(invariants));
        graph.transitions.push(Vec::new());
        graph.states.push(world.clone());
        index.insert(world, id);
        queue.push_back(id);
        Ok(id)
    };

    // add our initial state
    intern(initial, &mut graph, &mut queue)?;

    // now we use classic BFS to explore from this point forward
    while let Some(id) = queue.pop_front() {
        if graph.status[id].is_terminal() {
            continue;
        }

        // get the probability of moving to each state
        let enabled = graph.states[id].enabled();
        #[expect(clippy::cast_precision_loss, reason = "there are at most two tasks")]
        let probability = 1.0 / enabled.len() as f64;

        // for each enabled task, move to that state and push it to the back of the queue
        let mut out: Vec<(usize, f64)> = Vec::new();
        for task in enabled {
            // get the next state
            let target = intern(successor(&graph.states[id], task), &mut graph, &mut queue)?;

            // find the probability of moving to the next state
            match out.iter_mut().find(|(existing, _)| *existing == target) {
                Some((_, p)) => *p += probability,
                None => out.push((target, probability)),
            }
        }

        // now that we've explored all neighbors, we can safely set the transition vec
        graph.transitions[id] = out;
    }

    Ok(graph)
}

/// Returns the next state assuming `task` ran
fn successor<Dr: Task, Dv: Task>(world: &Simulation<Dr, Dv>, task: TaskId) -> Simulation<Dr, Dv> {
    let mut next = world.clone();
    next.step(task);
    next
}

impl<Dr: Task, Dv: Task> StateGraph<Dr, Dv> {
    /// Returns the probability that we end in a target terminal state given our starting state. In
    /// the case `is_target` outlines the bug we care about, the probability is equal to the `p_b` that
    /// we care about.
    ///
    /// Only terminal states can be targets; `is_target` is not consulted for running states.
    pub fn absorption_probability(
        &self,
        is_target: impl Fn(&Simulation<Dr, Dv>, &RunStatus<Dr, Dv>) -> bool,
    ) -> f64 {
        let target: Vec<bool> = self
            .states
            .iter()
            .zip(&self.status)
            .map(|(world, status)| status.is_terminal() && is_target(world, status))
            .collect();
        absorption_probability(&self.transitions, &target)
    }
}

/// NOTE: AI Use | Claude told me this is the best way to solve this problem given the constraints. My
/// understanding was that paths taken are disjoint, and thus their probabilities can be summed. The
/// problem is our graph may contain diamonds, which increases the number of paths exponentially,
/// or cycles, which make the sum infinite. This means we need a special approach to summing them.
/// Everything below this comment including the tests was made by claude.
///
/// The probability that a walk from state 0 ends in a state marked in `target`.
///
/// Write `h(s)` for the probability of ending in a target when starting from `s`. Whatever the walk
/// does first, it lands in some successor `t` with probability `P(s→t)` and its chances from there
/// are `h(t)`, so
///
/// ```text
/// h(s) = 1                    if s is a target
/// h(s) = 0                    if s is any other terminal
/// h(s) = Σ P(s→t) · h(t)      otherwise
/// ```
///
/// Summing over successors (rather than over whole paths) is what keeps this tractable: distinct
/// paths are disjoint events, so `h(0)` is just the sum of every target-ending path's probability,
/// and the recurrence computes that sum while sharing `h(t)` between every path through `t`.
fn absorption_probability(transitions: &[Vec<(usize, f64)>], target: &[bool]) -> f64 {
    let predecessors = predecessors(transitions);

    // States that cannot reach a target have h = 0, whatever else they do. Settling them up front
    // matters for two reasons. It shrinks the problem, and it removes the only thing that can make
    // the linear system unsolvable: a set of states that cycle forever without being absorbed
    // (a livelock) gives `h = Q h` on those rows, which every multiple of a solution satisfies. Once
    // they are gone, every remaining state can leak probability into a target, so the solution is
    // unique.
    let relevant = can_reach_target(&predecessors, target);
    if !relevant[0] {
        return 0.0;
    }

    // Try the cheap exact solve first, and only fall back to the general one if it finds a cycle
    solve_acyclic(transitions, &predecessors, target, &relevant)
        .unwrap_or_else(|| solve_linear(transitions, target, &relevant))
}

/// For each state, the states with a transition into it
/// NOTE: Made by Claude, see note above
fn predecessors(transitions: &[Vec<(usize, f64)>]) -> Vec<Vec<usize>> {
    let mut predecessors = vec![Vec::new(); transitions.len()];
    for (from, out) in transitions.iter().enumerate() {
        for &(to, _) in out {
            predecessors[to].push(from);
        }
    }
    predecessors
}

/// Which states have some path to a target, found by searching backwards from the targets.
///
/// Searching forwards from every state would cost a search per state. Walking the edges in reverse
/// from all targets at once answers the question for every state in a single pass.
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
/// If the graph is a DAG, there is an order in which every state comes after all of its successors.
/// Visiting in that order means each `h(t)` on the right hand side is already final when we compute
/// `h(s)`, so one pass over the edges gives the exact answer. Your model's progress counters only
/// ever grow, so this is the path we expect to take.
///
/// The order comes from Kahn's algorithm run backwards. A state is ready once all of its relevant
/// successors are finished; targets have no successors, so they start ready. Finishing a state may
/// make its predecessors ready. If we run out of ready states before finishing them all, the rest
/// wait on each other in a cycle, and no such order exists.
///
/// Only edges between relevant states count. An edge into an irrelevant state contributes
/// `p · 0`, so a livelock that cannot reach a target does not force the slow path.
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
/// With a cycle, `h(s)` depends (eventually) on itself, so no visiting order works, and there are
/// infinitely many paths to sum (once around the loop, twice, ...). Writing the recurrence for every
/// non-target relevant state at once gives `(I - Q) h = b`, where `Q` holds the transitions between
/// those states and `b[s]` is the probability of stepping straight into a target. Solving it sums
/// the infinite series exactly: `h = (I + Q + Q² + ...) b`.
///
/// This is dense Gaussian elimination, `O(m³)` time and `O(m²)` memory in the number of non-target
/// relevant states. That is fine up to a few thousand states; beyond that it wants a sparse solver.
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

    // forward elimination with partial pivoting: swapping the largest remaining entry onto the
    // diagonal keeps us from dividing by something tiny and amplifying rounding error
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
        // A → {target, B}, B → {A, other}: h(A) = 1/2 + 1/4 h(A) = 2/3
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
