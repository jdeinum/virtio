//! The driver as a state machine. It posts `requests` single-descriptor buffers, kicks the device,
//! and reclaims them from the used ring.

use super::{Effect, EffectResult, Layout, Task, Width};
use std::fmt::Display;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// A bug the driver noticed
pub enum DriverFault {
    Unexpected,
}

impl Display for DriverFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unexpected => f.write_str("Unexpected Fault"),
        }
    }
}

/// Where the driver is in its loop. Each state performs exactly one effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriverPc {
    /// Fill in the descriptor for the next request
    WriteDescriptor { head: u16 },

    /// Put `head` into `avail.ring[next_avail % q]`
    WriteAvailRing { head: u16 },

    /// Publish the new entry by writing `avail.idx`
    WriteAvailIdx,

    /// Kick the device
    Notify,

    /// Block until the device interrupts us
    Wait,

    /// Read `used.idx` to see how many requests the device has finished
    ReadUsedIdx,

    /// Read the used element at free-running index `index`, up to (not including) `used_idx`
    ReadUsedElem { index: u16, used_idx: u16 },

    /// Every request has been sent and reclaimed
    Halt,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Driver {
    /// The layout of the virtqueue
    layout: Layout,

    /// The current program counter for the driver
    pc: DriverPc,

    /// Requests not yet posted
    to_send: u16,

    /// Requests posted but not yet seen in the used ring
    in_flight: u16,

    /// Our copy of `avail.idx`, the next free-running index we will post at
    next_avail: u16,

    /// How far we have read into the used ring
    last_used: u16,

    /// The violation we have run into
    violation: Option<DriverFault>,
}

impl Driver {
    pub const fn new(layout: Layout, requests: u16) -> Self {
        let pc = if requests == 0 {
            DriverPc::Halt
        } else {
            DriverPc::WriteDescriptor { head: 0 }
        };
        Self {
            layout,
            pc,
            to_send: requests,
            in_flight: 0,
            next_avail: 0,
            last_used: 0,
            violation: None,
        }
    }

    pub const fn pc(&self) -> DriverPc {
        self.pc
    }
}

impl Task for Driver {
    type Fault = DriverFault;

    fn effect(&self) -> Effect {
        match self.pc {
            DriverPc::WriteDescriptor { head } => todo!("write descriptor {head}"),
            DriverPc::WriteAvailRing { head } => todo!("write {head} to the available ring"),

            // Worked example: one shared access, built from the layout
            DriverPc::WriteAvailIdx => Effect::Write {
                addr: self.layout.avail_idx(),
                width: Width::U16,
                value: u64::from(self.next_avail.wrapping_add(1)),
            },

            DriverPc::ReadUsedIdx => todo!("read used.idx"),
            DriverPc::ReadUsedElem { index, .. } => todo!("read used element {index}"),
            DriverPc::Notify => Effect::Notify,
            DriverPc::Wait => Effect::Wait,
            DriverPc::Halt => Effect::Halt,
        }
    }

    /// Completing a task updates our program counter depending on the result
    fn complete(&mut self, result: EffectResult) {
        self.pc = match (self.pc, result) {
            // Worked example: update private state, then pick the next state
            (DriverPc::WriteAvailIdx, EffectResult::Ack) => {
                self.next_avail = self.next_avail.wrapping_add(1);
                self.to_send -= 1;
                self.in_flight += 1;
                DriverPc::Notify
            }

            (DriverPc::WriteDescriptor { .. }, EffectResult::Ack) => todo!(),
            (DriverPc::WriteAvailRing { .. }, EffectResult::Ack) => todo!(),
            (DriverPc::Notify, EffectResult::Ack) => todo!("send more, or wait?"),
            (DriverPc::Wait, EffectResult::Ack) => todo!(),
            (DriverPc::ReadUsedIdx, EffectResult::Value(_used_idx)) => todo!(),
            (DriverPc::ReadUsedElem { .. }, EffectResult::Value(_id)) => todo!(),

            (pc, result) => unreachable!("driver got {result:?} in {pc:?}"),
        };
    }

    fn violation(&self) -> Option<Self::Fault> {
        self.violation
    }
}
