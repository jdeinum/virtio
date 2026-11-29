//! The device as a state machine. It waits for a kick, consumes everything in the available ring,
//! returns each buffer through the used ring, and interrupts the driver. It halts after `requests`
//! buffers.

use super::{Effect, EffectResult, Layout, RawDescriptor, Task, Width};
use std::fmt::Display;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// A bug the device noticed
pub enum DeviceFault {
    Unexpected,
}

impl Display for DeviceFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unexpected => f.write_str("Unexpected Fault"),
        }
    }
}

/// Where the device is in its loop. Each state performs exactly one effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DevicePc {
    /// Block until the driver kicks us
    Wait,

    /// Read `avail.idx` to see how many buffers the driver has posted
    ReadAvailIdx,

    /// Read `avail.ring[index % q]`, for every `index` before `avail_idx`
    ReadAvailRing { index: u16, avail_idx: u16 },

    /// Read the descriptor at `head`
    ReadDescriptor { head: u16, avail_idx: u16 },

    /// Write `head` and the written length into `used.ring[next_used % q]`
    WriteUsedElem { head: u16, len: u32, avail_idx: u16 },

    /// Publish the used element by writing `used.idx`
    WriteUsedIdx { avail_idx: u16 },

    /// Interrupt the driver
    Notify,

    /// Every request has been returned
    Halt,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    /// The layout of the virtqueue
    layout: Layout,

    /// The current program counter for the device
    pc: DevicePc,

    /// Buffers left to return before halting
    remaining: u16,

    /// How far we have read into the available ring
    last_avail: u16,

    /// Our copy of `used.idx`
    next_used: u16,

    /// The violation the device ran into
    violation: Option<DeviceFault>,
}

impl Device {
    pub const fn new(layout: Layout, requests: u16) -> Self {
        let pc = if requests == 0 {
            DevicePc::Halt
        } else {
            DevicePc::Wait
        };
        Self {
            layout,
            pc,
            remaining: requests,
            last_avail: 0,
            next_used: 0,
            violation: None,
        }
    }

    pub const fn pc(&self) -> DevicePc {
        self.pc
    }
}

impl Task for Device {
    type Fault = DeviceFault;

    /// Describe the next effect given our state
    fn effect(&self) -> Effect {
        match self.pc {
            DevicePc::ReadAvailIdx => Effect::Read {
                addr: self.layout.avail_idx(),
                width: Width::U16,
            },

            DevicePc::ReadAvailRing { index, .. } => todo!("read avail ring entry {index}"),
            DevicePc::ReadDescriptor { head, .. } => todo!("read descriptor {head}"),
            DevicePc::WriteUsedElem { head, .. } => todo!("write {head} to the used ring"),
            DevicePc::WriteUsedIdx { .. } => todo!("write used.idx"),
            DevicePc::Notify => Effect::Notify,
            DevicePc::Wait => Effect::Wait,
            DevicePc::Halt => Effect::Halt,
        }
    }

    /// Completing a task updates our program counter depending on the result
    fn complete(&mut self, result: EffectResult) {
        self.pc = match (self.pc, result) {
            (DevicePc::Wait, EffectResult::Ack) => DevicePc::ReadAvailIdx,
            (DevicePc::ReadAvailIdx, EffectResult::Value(value)) => {
                let Ok(avail_idx) = u16::try_from(value) else {
                    unreachable!("a u16 read returned {value}")
                };
                if avail_idx == self.last_avail {
                    // Nothing new: spurious kick, or we already handled it
                    DevicePc::Wait
                } else {
                    DevicePc::ReadAvailRing {
                        index: self.last_avail,
                        avail_idx,
                    }
                }
            }

            (DevicePc::ReadAvailRing { .. }, EffectResult::Value(_head)) => todo!(),
            (DevicePc::ReadDescriptor { .. }, EffectResult::Descriptor(RawDescriptor { .. })) => {
                todo!()
            }
            (DevicePc::WriteUsedElem { .. }, EffectResult::Ack) => todo!(),
            (DevicePc::WriteUsedIdx { .. }, EffectResult::Ack) => todo!(),
            (DevicePc::Notify, EffectResult::Ack) => todo!("more work, wait, or halt?"),

            (pc, result) => unreachable!("device got {result:?} in {pc:?}"),
        };
    }

    fn violation(&self) -> Option<Self::Fault> {
        self.violation
    }
}
