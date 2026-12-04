//! The driver as a state machine. It posts `requests` single-descriptor buffers, kicking the device
//! when the device's `avail_event` asks for it, and reclaims them from the used ring. When it has
//! nothing left to post it arms `used_event`, re-checks the used ring, and only then waits.
//!
//! Each buffer is tagged with its request number: the descriptor's `addr` holds it, and the device
//! echoes it back in the used element's `len`. Buffers are used in order, so both sides know which
//! tag to expect and can tell a fresh entry from a stale one left over from an earlier lap of the
//! ring.

use super::{Layout, need_event, read_u16};
use crate::{Effect, EffectResult, RawDescriptor, Task, Width};
use std::fmt::Display;

/// `VIRTQ_DESC_F_WRITE`: the device writes into this buffer
const DESC_F_WRITE: u16 = 2;

/// The length the driver gives every buffer. Never checked, so any non-zero value works.
const BUFFER_LEN: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// A bug the driver noticed
pub enum DriverFault {
    /// `used.idx` moved further than the number of buffers we have in flight
    UsedIdxAhead,

    /// The device returned a descriptor id we never posted, or already reclaimed
    UnknownId,

    /// The used element carries the tag of a different request, so we read it before the device
    /// wrote it
    StaleUsedElem,
}

impl Display for DriverFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UsedIdxAhead => f.write_str("used.idx ran ahead of the buffers in flight"),
            Self::UnknownId => f.write_str("used ring returned an id that is not in flight"),
            Self::StaleUsedElem => f.write_str("read a stale used element"),
        }
    }
}

/// Where the driver is in its loop. Each state performs exactly one effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DriverPc {
    /// Fill in the descriptor for the next request
    WriteDescriptor { head: u16 },

    /// Put `head` into `avail.ring[next_avail % q]`
    WriteAvailRing { head: u16 },

    /// Publish the new entry by writing `avail.idx`
    WriteAvailIdx,

    /// Read `avail_event` to decide whether the device wants a kick for the entry just published
    ReadAvailEvent,

    /// Kick the device
    Notify,

    /// Read `used.idx` to see how many requests the device has finished
    ReadUsedIdx,

    /// Read the used element at free-running index `index`, up to (not including) `used_idx`
    ReadUsedElem { index: u16, used_idx: u16 },

    /// Nothing new in the used ring: ask for an interrupt once the device publishes past
    /// `last_used`
    WriteUsedEvent,

    /// Read `used.idx` again after arming `used_event`, in case the device published in between
    RecheckUsedIdx,

    /// Block until the device interrupts us
    Wait,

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

    /// Which descriptors are posted and not yet reclaimed, one bit per descriptor
    in_use: u64,

    /// Our copy of `avail.idx`, the next free-running index we will post at. Also the tag of the
    /// next request, since requests are posted in order.
    next_avail: u16,

    /// How far we have read into the used ring. Also the tag we expect in the next used element,
    /// since the device returns buffers in order.
    last_used: u16,

    /// The violation we have run into
    violation: Option<DriverFault>,
}

impl Driver {
    /// # Panics
    ///
    /// Panics if the queue has more than 64 descriptors, since `in_use` is a 64 bit mask.
    pub const fn new(layout: Layout, requests: u16) -> Self {
        assert!(layout.queue_size() <= 64, "at most 64 descriptors");
        let mut driver = Self {
            layout,
            pc: DriverPc::Halt,
            to_send: requests,
            in_flight: 0,
            in_use: 0,
            next_avail: 0,
            last_used: 0,
            violation: None,
        };
        driver.pc = driver.next();
        driver
    }

    /// The lowest free descriptor, if any
    const fn free_descriptor(&self) -> Option<u16> {
        let free = !self.in_use;
        let lowest = free.trailing_zeros();
        if lowest < self.layout.queue_size() as u32 {
            #[expect(clippy::cast_possible_truncation, reason = "below the queue size")]
            Some(lowest as u16)
        } else {
            None
        }
    }

    /// What to do once the current step is finished: post while we have requests and room for
    /// them, otherwise reclaim, and halt once everything has come back
    const fn next(&self) -> DriverPc {
        if self.to_send > 0
            && let Some(head) = self.free_descriptor()
        {
            DriverPc::WriteDescriptor { head }
        } else if self.in_flight > 0 {
            DriverPc::ReadUsedIdx
        } else {
            DriverPc::Halt
        }
    }

    /// Handles a read of `used.idx`. `idle` is where to go if nothing new was published.
    fn on_used_idx(&mut self, value: u64, idle: DriverPc) -> DriverPc {
        let used_idx = read_u16(value);
        let new = used_idx.wrapping_sub(self.last_used);
        if new == 0 {
            idle
        } else if new > self.in_flight {
            self.fault(DriverFault::UsedIdxAhead)
        } else {
            DriverPc::ReadUsedElem {
                index: self.last_used,
                used_idx,
            }
        }
    }

    /// Records a fault and stops. The harness ends the run at its next status check.
    const fn fault(&mut self, fault: DriverFault) -> DriverPc {
        self.violation = Some(fault);
        DriverPc::Halt
    }
}

impl Task for Driver {
    type Fault = DriverFault;

    fn effect(&self) -> Effect {
        match self.pc {
            // the tag goes in addr so the device can tell a fresh descriptor from a stale one
            DriverPc::WriteDescriptor { head } => Effect::WriteDescriptor {
                addr: self.layout.descriptor(head),
                descriptor: RawDescriptor {
                    addr: u64::from(self.next_avail),
                    len: BUFFER_LEN,
                    flags: DESC_F_WRITE,
                    next: 0,
                },
            },

            DriverPc::WriteAvailRing { head } => Effect::Write {
                addr: self.layout.avail_ring(self.next_avail),
                width: Width::U16,
                value: u64::from(head),
            },

            DriverPc::WriteAvailIdx => Effect::Write {
                addr: self.layout.avail_idx(),
                width: Width::U16,
                value: u64::from(self.next_avail.wrapping_add(1)),
            },

            DriverPc::ReadAvailEvent => Effect::Read {
                addr: self.layout.avail_event(),
                width: Width::U16,
            },

            DriverPc::ReadUsedIdx | DriverPc::RecheckUsedIdx => Effect::Read {
                addr: self.layout.used_idx(),
                width: Width::U16,
            },

            // id and len are read in one access; see the device module docs
            DriverPc::ReadUsedElem { index, .. } => Effect::Read {
                addr: self.layout.used_ring(index),
                width: Width::U64,
            },

            DriverPc::WriteUsedEvent => Effect::Write {
                addr: self.layout.used_event(),
                width: Width::U16,
                value: u64::from(self.last_used),
            },

            DriverPc::Notify => Effect::Notify,
            DriverPc::Wait => Effect::Wait,
            DriverPc::Halt => Effect::Halt,
        }
    }

    /// Advances the program counter based on the effect's result
    fn complete(&mut self, result: EffectResult) {
        self.pc = match (self.pc, result) {
            (DriverPc::WriteDescriptor { head }, EffectResult::Ack) => {
                DriverPc::WriteAvailRing { head }
            }

            // the descriptor now belongs to the device, even before it is published
            (DriverPc::WriteAvailRing { head }, EffectResult::Ack) => {
                self.in_use |= 1 << head;
                DriverPc::WriteAvailIdx
            }

            (DriverPc::WriteAvailIdx, EffectResult::Ack) => {
                self.next_avail = self.next_avail.wrapping_add(1);
                self.to_send -= 1;
                self.in_flight += 1;
                DriverPc::ReadAvailEvent
            }

            // kick only if the device asked to be woken at the entry we just published
            (DriverPc::ReadAvailEvent, EffectResult::Value(value)) => {
                let avail_event = read_u16(value);
                let old = self.next_avail.wrapping_sub(1);
                if need_event(avail_event, self.next_avail, old) {
                    DriverPc::Notify
                } else {
                    self.next()
                }
            }

            (DriverPc::Notify, EffectResult::Ack) => self.next(),

            (DriverPc::ReadUsedIdx, EffectResult::Value(value)) => {
                self.on_used_idx(value, DriverPc::WriteUsedEvent)
            }

            (DriverPc::ReadUsedElem { index, used_idx }, EffectResult::Value(value)) => {
                #[expect(clippy::cast_possible_truncation, reason = "splitting the two halves")]
                let (id, tag) = (value as u32, (value >> 32) as u32);
                if id >= u32::from(self.layout.queue_size()) || self.in_use & (1 << id) == 0 {
                    self.fault(DriverFault::UnknownId)
                } else if tag != u32::from(self.last_used) {
                    self.fault(DriverFault::StaleUsedElem)
                } else {
                    self.in_use &= !(1 << id);
                    self.in_flight -= 1;
                    self.last_used = self.last_used.wrapping_add(1);

                    let index = index.wrapping_add(1);
                    if index == used_idx {
                        self.next()
                    } else {
                        DriverPc::ReadUsedElem { index, used_idx }
                    }
                }
            }

            (DriverPc::WriteUsedEvent, EffectResult::Ack) => DriverPc::RecheckUsedIdx,

            // still nothing after arming, so any later publish will interrupt us
            (DriverPc::RecheckUsedIdx, EffectResult::Value(value)) => {
                self.on_used_idx(value, DriverPc::Wait)
            }

            (DriverPc::Wait, EffectResult::Ack) => DriverPc::ReadUsedIdx,

            (pc, result) => unreachable!("driver got {result:?} in {pc:?}"),
        };
    }

    fn violation(&self) -> Option<Self::Fault> {
        self.violation
    }
}
