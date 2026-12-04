//! Which virtqueue to simulate, and building the simulation for it

use super::{Bug, Device, Driver, Layout};
use crate::{SimMem, Simulation};

/// One virtqueue configuration: its size and how many buffers the driver sends. Also the command
/// line's `--queue-size` and `--requests`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::Args)]
pub struct Config {
    /// Number of descriptors in the virtqueue
    #[arg(long, default_value_t = 2)]
    pub queue_size: u16,

    /// Buffers the driver sends before halting
    #[arg(long, default_value_t = 3)]
    pub requests: u16,
}

impl Config {
    /// The simulation of this configuration with `bug` active in the device
    pub fn simulation(self, bug: Bug) -> Simulation<Driver, Device> {
        Simulation::virtqueue(self.queue_size, self.requests, bug)
    }
}

impl Simulation<Driver, Device> {
    /// One split virtqueue of `queue_size` descriptors at address 0 in zeroed memory. The driver
    /// sends `requests` buffers before both sides halt, and `bug` is active in the device.
    pub fn virtqueue(queue_size: u16, requests: u16, bug: Bug) -> Self {
        let layout = Layout::new(0, queue_size);
        Self::new(
            SimMem::new(layout.end()),
            Driver::new(layout, requests),
            Device::new(layout, requests, bug),
        )
    }
}
