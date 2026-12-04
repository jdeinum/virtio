//! The system under test: one split virtqueue, its driver and device as [`Task`](crate::Task)s,
//! and the bugs planted in the device.
//!
//! Both sides negotiate `VIRTIO_F_EVENT_IDX` (spec 2.7.10). Instead of notifying on every publish,
//! each side writes the index it wants to be woken at (`avail_event` for the device, `used_event`
//! for the driver), and the other side only notifies once it publishes past that index. Real lost
//! wakeup bugs live here, because arming the event index and rechecking the ring must not be
//! reordered.

mod bug;
mod config;
mod device;
mod driver;
mod index;
mod invariants;
mod layout;

pub use bug::Bug;
#[cfg(test)]
pub use bug::Observed;
pub use config::Config;
pub use device::{Device, DeviceFault};
pub use driver::Driver;
pub use index::need_event;
pub use invariants::INVARIANTS;
pub use layout::Layout;

use index::read_u16;
