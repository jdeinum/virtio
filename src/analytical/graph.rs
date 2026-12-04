//! The reachable state graph under a [`Policy`], with equal states merged into one node

use super::absorption::absorption_probability;
use crate::{
    Invariant, Policy, RunStatus, Simulation, Task, TaskId,
    error::{ErrorRepr, Result},
};
use std::collections::{HashMap, VecDeque};

/// The reachable state graph under a [`Policy`]
#[derive(Debug, Clone)]
pub struct StateGraph<Dr: Task, Dv: Task> {
    /// Every reachable state. Index 0 is the initial state. If the policy remembers the last task,
    /// the same [`Simulation`] can appear once per value of `last`.
    pub states: Vec<Simulation<Dr, Dv>>,

    /// The task that took the step into each state, if the policy depends on it
    pub last: Vec<Option<TaskId>>,

    /// The status of each state
    pub status: Vec<RunStatus<Dr, Dv>>,

    /// Outgoing transitions of each state as `(target, probability)`, with duplicate targets
    /// merged. Empty for terminal states.
    pub transitions: Vec<Vec<(usize, f64)>>,
}

/// Enumerates every state reachable from `initial` under `policy`, breadth first.
///
/// # Errors
///
/// Returns a too many states error if more than `max_states` distinct states are reachable.
pub fn enumerate<Dr: Task, Dv: Task>(
    initial: Simulation<Dr, Dv>,
    invariants: &[&dyn Invariant<Dr, Dv>],
    policy: &(impl Policy + ?Sized),
    max_states: usize,
) -> Result<StateGraph<Dr, Dv>> {
    let mut graph = StateGraph {
        states: Vec::new(),
        last: Vec::new(),
        status: Vec::new(),
        transitions: Vec::new(),
    };
    let mut index: HashMap<(Simulation<Dr, Dv>, Option<TaskId>), usize> = HashMap::new();
    let mut queue = VecDeque::new();

    // returns the index of the state, inserting it into every list if it is new
    let mut intern = |world: Simulation<Dr, Dv>,
                      last: Option<TaskId>,
                      graph: &mut StateGraph<Dr, Dv>,
                      queue: &mut VecDeque<usize>|
     -> Result<usize> {
        let key = (world, last);
        if let Some(&id) = index.get(&key) {
            return Ok(id);
        }
        if graph.states.len() == max_states {
            return Err(ErrorRepr::TooManyStates { limit: max_states }.into());
        }

        // new states go at the end
        let id = graph.states.len();
        graph.status.push(key.0.status(invariants));
        graph.transitions.push(Vec::new());
        graph.states.push(key.0.clone());
        graph.last.push(last);
        index.insert(key, id);
        queue.push_back(id);
        Ok(id)
    };

    // add our initial state
    intern(initial, None, &mut graph, &mut queue)?;

    // breadth first search from the initial state
    while let Some(id) = queue.pop_front() {
        if graph.status[id].is_terminal() {
            continue;
        }

        let enabled = graph.states[id].enabled();
        let distribution = policy.distribution(graph.last[id], &enabled);

        // for each enabled task, move to that state and push it to the back of the queue
        let mut out: Vec<(usize, f64)> = Vec::new();
        for (task, probability) in distribution {
            if probability == 0.0 {
                continue;
            }

            // only remember the last task if the policy can tell the difference
            let last = policy.uses_last().then_some(task);
            let next = successor(&graph.states[id], task);
            let target = intern(next, last, &mut graph, &mut queue)?;

            // the probability of moving to the next state
            match out.iter_mut().find(|(existing, _)| *existing == target) {
                Some((_, p)) => *p += probability,
                None => out.push((target, probability)),
            }
        }

        // all successors are known, so the transitions can be set
        graph.transitions[id] = out;
    }

    Ok(graph)
}

/// The next state if `task` runs
fn successor<Dr: Task, Dv: Task>(world: &Simulation<Dr, Dv>, task: TaskId) -> Simulation<Dr, Dv> {
    let mut next = world.clone();
    next.step(task);
    next
}

impl<Dr: Task, Dv: Task> StateGraph<Dr, Dv> {
    /// The probability of ending in a terminal state where `is_target` holds, starting from the
    /// initial state. With `is_target` set to a bug's check, this is that bug's `p_b`.
    ///
    /// Only terminal states can be targets; `is_target` is not called on running states.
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

    /// The most steps any run can take, which is the `k` PCT needs. `None` if the graph has a
    /// cycle, since then runs can be arbitrarily long.
    pub fn longest_run(&self) -> Option<usize> {
        let mut longest = vec![0; self.states.len()];
        for s in reverse_topological_order(&self.transitions)? {
            longest[s] = self.transitions[s]
                .iter()
                .map(|&(t, _)| longest[t] + 1)
                .max()
                .unwrap_or(0);
        }
        Some(longest[0])
    }

    /// The expected number of steps in a run, by first-step analysis: `T(s) = 0` for a terminal
    /// state, otherwise `T(s) = 1 + Σ P(s→t) · T(t)`. Divided by `p_b`, it is the expected number of
    /// steps spent before the first failure. `None` if the graph has a cycle.
    pub fn expected_steps(&self) -> Option<f64> {
        let mut expected = vec![0.0; self.states.len()];
        for s in reverse_topological_order(&self.transitions)? {
            if !self.transitions[s].is_empty() {
                expected[s] = 1.0
                    + self.transitions[s]
                        .iter()
                        .map(|&(t, p)| p * expected[t])
                        .sum::<f64>();
            }
        }
        Some(expected[0])
    }
}

/// Every state, ordered so each comes after all of its successors, or `None` if there is a cycle.
/// Kahn's algorithm run backwards from the terminal states.
fn reverse_topological_order(transitions: &[Vec<(usize, f64)>]) -> Option<Vec<usize>> {
    let predecessors = predecessors(transitions);
    let mut waiting: Vec<usize> = transitions.iter().map(Vec::len).collect();
    let mut ready: Vec<usize> = (0..transitions.len())
        .filter(|&s| waiting[s] == 0)
        .collect();
    let mut order = Vec::with_capacity(transitions.len());

    while let Some(s) = ready.pop() {
        order.push(s);
        for &p in &predecessors[s] {
            waiting[p] -= 1;
            if waiting[p] == 0 {
                ready.push(p);
            }
        }
    }

    (order.len() == transitions.len()).then_some(order)
}

/// For each state, the states with a transition into it
/// NOTE: Made by Claude, see the note in `absorption.rs`
pub(super) fn predecessors(transitions: &[Vec<(usize, f64)>]) -> Vec<Vec<usize>> {
    let mut predecessors = vec![Vec::new(); transitions.len()];
    for (from, out) in transitions.iter().enumerate() {
        for &(to, _) in out {
            predecessors[to].push(from);
        }
    }
    predecessors
}
