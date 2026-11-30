//! The scheduler is responsible for choosing which thread can make progress, and progressing until
//! the next synchronization point.
//!
//! For the first iteration of the scheduler, I'll only be considering a single virtqueue in which
//! both the device and the driver can make send messages. Both sides can initiate communication,
//! notifying each other through our atomic U64s which act as ioeventfds.
//!
//! 2026-11-26
//!
//! One thing I am not super confident about just yet is how many threads are typically used by a
//! device. For example, if the driver notifies the device through the ioeventfd, is there a separate
//! thread that handles the asynchronous notification? Or is there a single epoll style loop that
//! handles both the driver -> device notifications
//!
//! 2026-11-27
//!
//! Went with sans-IO state machines (`model`) over coroutines. Exact `p_b` needs global
//! states that can be cloned, hashed and merged, and a coroutine's program counter is hidden in its
//! stack.

mod error;
pub mod explore;
pub mod invariant;
mod memory;
pub mod model;
mod scheduler;
mod simulation;

pub use error::{Error, ErrorKind, Result};
pub use memory::SimMem;
pub use scheduler::{Outcome, Pct, PctBuilder, RandomWalk, Replay, Strategy};
pub use simulation::{RunStatus, Simulation, TaskId, Violation};
