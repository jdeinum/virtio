use super::Simulation;

/// An invariant over the simulation
pub trait Invariant<Dr, De> {
    fn holds(&self, simulation: &Simulation<Dr, De>) -> bool;

    /// A short name for the invariant, reported when it fails. It is part of the run's status, so
    /// keep it constant instead of formatting state into it.
    fn name(&self) -> &'static str;
}
