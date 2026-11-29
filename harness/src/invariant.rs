use crate::Simulation;

/// An invariant over the simulation
pub trait Invariant<Dr, De> {
    fn holds(&self, simultation: &Simulation<Dr, De>) -> bool;

    /// A short, stable name for the invariant, reported when it fails. Part of the run's status,
    /// so keep it constant rather than formatting state into it.
    fn name(&self) -> &'static str;
}
