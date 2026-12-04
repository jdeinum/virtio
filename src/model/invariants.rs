//! The invariants of the virtqueue, checked by the harness after every step

use super::{Device, Driver};
use crate::Invariant;

/// Every invariant the harness checks on the virtqueue. There are none yet: every planted bug is
/// caught by a task's own checks or as a deadlock. Anything added here is checked by every command,
/// experiment and test.
pub const INVARIANTS: &[&dyn Invariant<Driver, Device>] = &[];
