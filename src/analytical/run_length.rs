//! PCT's `k`: the length of the longest possible run

use super::enumerate;
use crate::{
    Invariant, Simulation, Task, Uniform,
    error::{ErrorRepr, Result},
};

/// The length of the longest run from `initial`, found by enumerating its state graph. This is the
/// `k` PCT draws its change points from, and a step limit no run can reach.
///
/// # Errors
///
/// Returns a too many states error if more than `max_states` states are reachable, or an
/// unbounded error if the graph has a cycle.
pub fn run_length<Dr: Task, Dv: Task>(
    initial: &Simulation<Dr, Dv>,
    invariants: &[&dyn Invariant<Dr, Dv>],
    max_states: usize,
) -> Result<usize> {
    // the policy only weights the edges; any policy that can take every step gives the same graph
    enumerate(initial.clone(), invariants, &Uniform, max_states)?
        .longest_run()
        .ok_or_else(|| ErrorRepr::Unbounded.into())
}
