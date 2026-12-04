//! The run loop: a [`Strategy`] picks each step and [`Simulation::run`] takes it, until the run
//! ends.

use crate::{Invariant, RunStatus, Simulation, Strategy, Task, TaskId};

/// The result of one run
#[derive(Debug, Clone)]
pub struct Outcome<Dr: Task, Dv: Task> {
    /// The status of the run
    pub status: RunStatus<Dr, Dv>,

    /// Every scheduling decision in order. Rerunning with the same seed reproduces it.
    pub trace: Vec<TaskId>,
}

impl<Dr: Task, Dv: Task> Simulation<Dr, Dv> {
    /// Runs one schedule chosen by `strategy`, until the run ends or `max_steps` steps are taken
    pub fn run(
        mut self,
        strategy: &mut (impl Strategy + ?Sized),
        invariants: &[&dyn Invariant<Dr, Dv>],
        max_steps: usize,
    ) -> Outcome<Dr, Dv> {
        // the scheduling decisions taken so far
        let mut trace = Vec::new();

        loop {
            // stop once the run is over
            let status = self.status(invariants);
            if status.is_terminal() {
                return Outcome { status, trace };
            }

            // out of steps, so end the run here
            if trace.len() == max_steps {
                return Outcome {
                    status: RunStatus::StepLimit,
                    trace,
                };
            }

            // pick the next task to run
            let task = strategy.choose(trace.len(), &self.enabled());

            // run the selected task
            self.step(task);

            // add the task to the trace
            trace.push(task);
        }
    }
}
