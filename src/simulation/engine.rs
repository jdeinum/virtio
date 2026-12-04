use super::{Effect, EffectResult, Invariant, SimMem, Task};
use crate::error::Result;
use std::fmt::{self, Display};

/// The two tasks in the system
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskId {
    Driver,
    Device,
}

impl TaskId {
    pub const ALL: [Self; 2] = [Self::Driver, Self::Device];
    pub const COUNT: usize = Self::ALL.len();

    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::Driver => Self::Device,
            Self::Device => Self::Driver,
        }
    }

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Driver => 0,
            Self::Device => 1,
        }
    }
}

/// What went wrong in a run that exposed a bug
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Violation<Dr: Task, Dv: Task> {
    /// A task accessed memory outside the simulated region
    OutOfBounds,

    /// The driver reported a fault
    Driver(Dr::Fault),

    /// The device reported a fault
    Device(Dv::Fault),

    /// The named invariant failed
    Invariant(&'static str),
}

impl<Dr: Task, Dv: Task> Display for Violation<Dr, Dv> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds => f.write_str("out of bounds memory access"),
            Self::Driver(fault) => write!(f, "driver: {fault}"),
            Self::Device(fault) => write!(f, "device: {fault}"),
            Self::Invariant(name) => write!(f, "invariant failed: {name}"),
        }
    }
}

/// The status of the simulation run
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RunStatus<Dr: Task, Dv: Task> {
    /// At least one task can run and nothing has gone wrong yet
    Running,

    /// Both tasks halted with every invariant holding
    Done,

    /// Neither task can run, but they have not both halted. A lost notification ends up here.
    Deadlock,

    /// A task faulted, reported a violation, or an invariant failed
    Violation(Violation<Dr, Dv>),

    /// The runner gave up after its step budget. Never returned by [`Simulation::status`].
    StepLimit,
}

impl<Dr: Task, Dv: Task> RunStatus<Dr, Dv> {
    /// Whether the run is over
    pub const fn is_terminal(&self) -> bool {
        !matches!(self, Self::Running)
    }
}

/// The whole global state: both tasks, shared memory, and pending notifications. Two equal worlds
/// behave the same from here on, which is what lets equal states be merged.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Simulation<Dr, Dv> {
    pub mem: SimMem,
    pub driver: Dr,
    pub device: Dv,

    /// Whether each task has a notification waiting, indexed by [`TaskId`]
    pending: [bool; TaskId::COUNT],

    /// Whether a task has made an out of bounds access. A bool instead of the error, since the
    /// error isn't hashable and the address doesn't change how this terminal state behaves.
    faulted: bool,
}

impl<Dr: Task, Dv: Task> Simulation<Dr, Dv> {
    pub const fn new(mem: SimMem, driver: Dr, device: Dv) -> Self {
        Self {
            mem,
            driver,
            device,
            pending: [false; TaskId::COUNT],
            faulted: false,
        }
    }

    /// Returns the next effect for the given task
    fn effect(&self, task: TaskId) -> Effect {
        match task {
            TaskId::Driver => self.driver.effect(),
            TaskId::Device => self.device.effect(),
        }
    }

    /// Whether there is a pending signal for the given task to handle
    pub const fn has_pending_notification(&self, task: TaskId) -> bool {
        self.pending[task.index()]
    }

    /// Whether `task` can take a step right now
    pub fn is_enabled(&self, task: TaskId) -> bool {
        match self.effect(task) {
            // a task about to halt can't step
            Effect::Halt => false,

            // a waiting task can step once its notification has arrived
            Effect::Wait => self.has_pending_notification(task),

            // any other effect can always run
            _ => true,
        }
    }

    /// The tasks that can take a step right now, in [`TaskId::ALL`] order
    pub fn enabled(&self) -> Vec<TaskId> {
        TaskId::ALL
            .into_iter()
            .filter(|&task| self.is_enabled(task))
            .collect()
    }

    /// Whether every task's next effect is `state`
    pub fn all_in_state(&self, state: Effect) -> bool {
        TaskId::ALL
            .into_iter()
            .all(|task| self.effect(task) == state)
    }

    /// Runs one effect of `task` against shared memory and hands the result back to the task.
    ///
    /// # Panics
    ///
    /// Panics if `task` is not enabled.
    pub fn step(&mut self, task: TaskId) {
        assert!(self.is_enabled(task), "{task:?} is not enabled");

        // what the task wants to do
        let effect = self.effect(task);

        // perform the effect on shared memory
        let Ok(result) = self.perform(task, effect) else {
            self.faulted = true;
            return;
        };

        // hand the result back so the task can advance its program counter
        match task {
            TaskId::Driver => self.driver.complete(result),
            TaskId::Device => self.device.complete(result),
        }
    }

    /// Performs an effect against the global state
    fn perform(&mut self, task: TaskId, effect: Effect) -> Result<EffectResult> {
        Ok(match effect {
            Effect::Read { addr, width } => EffectResult::Value(self.mem.read(addr, width)?),
            Effect::Write { addr, width, value } => {
                self.mem.write(addr, width, value)?;
                EffectResult::Ack
            }
            Effect::ReadDescriptor { addr } => {
                EffectResult::Descriptor(self.mem.read_descriptor(addr)?)
            }
            Effect::WriteDescriptor { addr, descriptor } => {
                self.mem.write_descriptor(addr, descriptor)?;
                EffectResult::Ack
            }
            Effect::Notify => {
                self.pending[task.other().index()] = true;
                EffectResult::Ack
            }
            Effect::Wait | Effect::Clear => {
                self.pending[task.index()] = false;
                EffectResult::Ack
            }
            Effect::Halt => unreachable!("a halted task is never enabled"),
        })
    }

    /// Classifies the current state. Violations are checked first, so a bug on the last step still
    /// counts.
    pub fn status(&self, invariants: &[&dyn Invariant<Dr, Dv>]) -> RunStatus<Dr, Dv> {
        if self.faulted {
            return RunStatus::Violation(Violation::OutOfBounds);
        }
        if let Some(fault) = self.driver.violation() {
            return RunStatus::Violation(Violation::Driver(fault));
        }
        if let Some(fault) = self.device.violation() {
            return RunStatus::Violation(Violation::Device(fault));
        }
        if let Some(bug) = invariants.iter().find(|x| !x.holds(self)) {
            return RunStatus::Violation(Violation::Invariant(bug.name()));
        }
        if self.all_in_state(Effect::Halt) {
            RunStatus::Done
        } else if self.enabled().is_empty() {
            RunStatus::Deadlock
        } else {
            RunStatus::Running
        }
    }
}
