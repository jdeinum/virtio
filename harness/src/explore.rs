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
    pub fn absorption_probability(&self, is_target: impl Fn(&RunStatus<Dr, Dv>) -> bool) -> f64 {
        let _ = is_target;
        todo!("absorbing chain solve")
    }
}
