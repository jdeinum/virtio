//! The device as a state machine. It consumes everything in the available ring, returning each
//! buffer through the used ring, and interrupts the driver at the end of a batch if `used_event`
//! asks for it. When the available ring is empty it arms `avail_event`, re-checks the ring, and
//! only then waits for a kick. It halts after `requests` buffers.
//!
//! A used element is written as one 8 byte access (`id` in the low half, `len` in the high half),
//! the same modelling choice as reading a descriptor in one access. `len` carries the request's tag
//! (see the driver docs) rather than a byte count, so the driver can spot a stale element.
//!
//! Bugs 1 to 4 of [`Bug`] are planted here, each as the smallest change that reproduces its fix.
//! With [`Bug::None`] none of the bug states can be reached, and the device runs the correct
//! protocol.

use super::{Bug, Layout, need_event, read_u16};
use crate::{Effect, EffectResult, RawDescriptor, Task, Width};
use std::fmt::Display;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// A bug the device noticed
pub enum DeviceFault {
    /// `avail.idx` moved further than the queue can hold
    AvailIdxAhead,

    /// The available ring named a descriptor outside the table
    BadHead,

    /// The descriptor carries the tag of a different request, so we read it before the driver
    /// wrote it
    StaleDescriptor,
}

impl Display for DeviceFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AvailIdxAhead => f.write_str("avail.idx ran more than a queue ahead"),
            Self::BadHead => f.write_str("available ring named a descriptor outside the table"),
            Self::StaleDescriptor => f.write_str("read a stale descriptor"),
        }
    }
}

/// Where the device is in its loop. Each state performs exactly one effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum DevicePc {
    /// Bug 4 only: discard any kick that arrived before activation finished, then wait
    Activate,

    /// Block until the driver kicks us
    Wait,

    /// Bug 3 only: read `avail.ring[last_avail % q]` before `avail.idx`, the reordering allowed
    /// when the acquire is missing
    PrefetchAvailRing,

    /// Bug 3 only: read `avail.idx` after the ring slot, and use `slot` if it shows a new entry
    ReadAvailIdxAfterPrefetch { slot: u16 },

    /// Read `avail.idx` to see how many buffers the driver has posted
    ReadAvailIdx,

    /// Read `avail.ring[last_avail % q]`, for every entry before `avail_idx`
    ReadAvailRing { avail_idx: u16 },

    /// Read the descriptor at `head`
    ReadDescriptor { head: u16, avail_idx: u16 },

    /// Write `head` and the request's tag into `used.ring[next_used % q]`
    WriteUsedElem { head: u16, tag: u32, avail_idx: u16 },

    /// Publish the used element by writing `used.idx`
    WriteUsedIdx { avail_idx: u16 },

    /// The batch is done: read `used_event` to decide whether the driver wants an interrupt
    ReadUsedEvent,

    /// Interrupt the driver
    Notify,

    /// Bug 2 only: read `avail.idx` again to arm `avail_event` from it, instead of `last_avail`
    ReadIdxToArm,

    /// Nothing new in the available ring: ask for a kick once the driver publishes past `event`,
    /// which is `last_avail` unless bug 2 is planted
    WriteAvailEvent { event: u16 },

    /// Read `avail.idx` again after arming `avail_event`, in case the driver published in between
    RecheckAvailIdx,

    /// Every request has been returned
    Halt,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Device {
    /// The layout of the virtqueue
    layout: Layout,

    /// The planted bug, if any. It never changes during a run, so it doesn't add states.
    bug: Bug,

    /// The current program counter for the device
    pc: DevicePc,

    /// Buffers left to return before halting
    remaining: u16,

    /// How far we have read into the available ring. Also the tag we expect on the next
    /// descriptor, since the driver posts in order.
    last_avail: u16,

    /// Our copy of `used.idx`
    next_used: u16,

    /// `used.idx` the last time we decided whether to interrupt (the `old` argument of
    /// [`need_event`])
    signalled_used: u16,

    /// The violation the device ran into
    violation: Option<DeviceFault>,
}

impl Device {
    /// The device starts out waiting. Memory starts zeroed, so `avail_event` is already armed at 0
    /// and the driver's first publish kicks it.
    pub const fn new(layout: Layout, requests: u16, bug: Bug) -> Self {
        let pc = if requests == 0 {
            DevicePc::Halt
        } else if matches!(bug, Bug::KickLostOnActivate) {
            DevicePc::Activate
        } else {
            DevicePc::Wait
        };
        Self {
            layout,
            bug,
            pc,
            remaining: requests,
            last_avail: 0,
            next_used: 0,
            signalled_used: 0,
            violation: None,
        }
    }

    /// Handles a read of `avail.idx`. `idle` is where to go if nothing new was published.
    fn on_avail_idx(&mut self, value: u64, idle: DevicePc) -> DevicePc {
        let avail_idx = read_u16(value);
        let new = avail_idx.wrapping_sub(self.last_avail);
        if new == 0 {
            // nothing new: spurious kick, or we already handled it
            idle
        } else if new > self.layout.queue_size() {
            self.fault(DeviceFault::AvailIdxAhead)
        } else {
            DevicePc::ReadAvailRing { avail_idx }
        }
    }

    /// Where to go after a batch: halt once everything is returned, otherwise poll for more
    /// before arming `avail_event`
    const fn after_batch(&self) -> DevicePc {
        if self.remaining == 0 {
            DevicePc::Halt
        } else {
            self.poll()
        }
    }

    /// Start checking the available ring for new entries
    const fn poll(&self) -> DevicePc {
        if self.has(Bug::LoadLoadRing) {
            DevicePc::PrefetchAvailRing
        } else {
            DevicePc::ReadAvailIdx
        }
    }

    /// The available ring looked empty: start arming `avail_event` before sleeping
    const fn on_empty(&self) -> DevicePc {
        if self.has(Bug::StoreLoadAvailEvent) {
            // bug 1: the re-read happens before the write that arms the event index
            DevicePc::RecheckAvailIdx
        } else if self.has(Bug::ArmFromFreshIdx) {
            DevicePc::ReadIdxToArm
        } else {
            DevicePc::WriteAvailEvent {
                event: self.last_avail,
            }
        }
    }

    /// Whether `bug` is the one planted in this device
    const fn has(&self, bug: Bug) -> bool {
        self.bug as u8 == bug as u8
    }

    /// Records a fault and stops. The harness ends the run at its next status check.
    const fn fault(&mut self, fault: DeviceFault) -> DevicePc {
        self.violation = Some(fault);
        DevicePc::Halt
    }
}

impl Task for Device {
    type Fault = DeviceFault;

    /// The next effect for the current state
    fn effect(&self) -> Effect {
        match self.pc {
            DevicePc::ReadAvailIdx
            | DevicePc::RecheckAvailIdx
            | DevicePc::ReadAvailIdxAfterPrefetch { .. }
            | DevicePc::ReadIdxToArm => Effect::Read {
                addr: self.layout.avail_idx(),
                width: Width::U16,
            },

            DevicePc::ReadAvailRing { .. } | DevicePc::PrefetchAvailRing => Effect::Read {
                addr: self.layout.avail_ring(self.last_avail),
                width: Width::U16,
            },

            DevicePc::ReadDescriptor { head, .. } => Effect::ReadDescriptor {
                addr: self.layout.descriptor(head),
            },

            DevicePc::WriteUsedElem { head, tag, .. } => Effect::Write {
                addr: self.layout.used_ring(self.next_used),
                width: Width::U64,
                value: u64::from(head) | u64::from(tag) << 32,
            },

            // publish one element at a time, as rust-vmm's add_used does
            DevicePc::WriteUsedIdx { .. } => Effect::Write {
                addr: self.layout.used_idx(),
                width: Width::U16,
                value: u64::from(self.next_used.wrapping_add(1)),
            },

            DevicePc::ReadUsedEvent => Effect::Read {
                addr: self.layout.used_event(),
                width: Width::U16,
            },

            DevicePc::WriteAvailEvent { event } => Effect::Write {
                addr: self.layout.avail_event(),
                width: Width::U16,
                value: u64::from(event),
            },

            DevicePc::Notify => Effect::Notify,
            DevicePc::Activate => Effect::Clear,
            DevicePc::Wait => Effect::Wait,
            DevicePc::Halt => Effect::Halt,
        }
    }

    /// Advances the program counter based on the effect's result
    fn complete(&mut self, result: EffectResult) {
        self.pc = match (self.pc, result) {
            (DevicePc::Activate, EffectResult::Ack) => DevicePc::Wait,

            (DevicePc::Wait, EffectResult::Ack) => self.poll(),

            (DevicePc::ReadAvailIdx, EffectResult::Value(value)) => {
                let idle = self.on_empty();
                self.on_avail_idx(value, idle)
            }

            (DevicePc::PrefetchAvailRing, EffectResult::Value(value)) => {
                DevicePc::ReadAvailIdxAfterPrefetch {
                    slot: read_u16(value),
                }
            }

            // the slot was read first, so it may predate the entry avail.idx now announces
            (DevicePc::ReadAvailIdxAfterPrefetch { slot }, EffectResult::Value(value)) => {
                let idle = self.on_empty();
                match self.on_avail_idx(value, idle) {
                    DevicePc::ReadAvailRing { avail_idx } if slot < self.layout.queue_size() => {
                        DevicePc::ReadDescriptor {
                            head: slot,
                            avail_idx,
                        }
                    }
                    DevicePc::ReadAvailRing { .. } => self.fault(DeviceFault::BadHead),
                    other => other,
                }
            }

            (DevicePc::ReadAvailRing { avail_idx }, EffectResult::Value(value)) => {
                match u16::try_from(value) {
                    Ok(head) if head < self.layout.queue_size() => {
                        DevicePc::ReadDescriptor { head, avail_idx }
                    }
                    _ => self.fault(DeviceFault::BadHead),
                }
            }

            (
                DevicePc::ReadDescriptor { head, avail_idx },
                EffectResult::Descriptor(RawDescriptor { addr, .. }),
            ) => {
                if addr == u64::from(self.last_avail) {
                    DevicePc::WriteUsedElem {
                        head,
                        tag: u32::from(self.last_avail),
                        avail_idx,
                    }
                } else {
                    self.fault(DeviceFault::StaleDescriptor)
                }
            }

            (DevicePc::WriteUsedElem { avail_idx, .. }, EffectResult::Ack) => {
                DevicePc::WriteUsedIdx { avail_idx }
            }

            // keep going until we have caught up with the avail.idx we read
            (DevicePc::WriteUsedIdx { avail_idx }, EffectResult::Ack) => {
                self.next_used = self.next_used.wrapping_add(1);
                self.last_avail = self.last_avail.wrapping_add(1);
                self.remaining -= 1;
                if self.last_avail == avail_idx {
                    DevicePc::ReadUsedEvent
                } else {
                    DevicePc::ReadAvailRing { avail_idx }
                }
            }

            // interrupt only if the driver asked to be woken somewhere in this batch
            (DevicePc::ReadUsedEvent, EffectResult::Value(value)) => {
                let used_event = read_u16(value);
                let old = self.signalled_used;
                self.signalled_used = self.next_used;
                if need_event(used_event, self.next_used, old) {
                    DevicePc::Notify
                } else {
                    self.after_batch()
                }
            }

            (DevicePc::Notify, EffectResult::Ack) => self.after_batch(),

            (DevicePc::ReadIdxToArm, EffectResult::Value(value)) => DevicePc::WriteAvailEvent {
                event: read_u16(value),
            },

            // bug 1 already re-read before arming, and bug 2 never re-reads
            (DevicePc::WriteAvailEvent { .. }, EffectResult::Ack) => {
                if self.has(Bug::StoreLoadAvailEvent) || self.has(Bug::ArmFromFreshIdx) {
                    DevicePc::Wait
                } else {
                    DevicePc::RecheckAvailIdx
                }
            }

            // still nothing after arming, so any later publish will kick us. Under bug 1 this read
            // happens before arming, so arm next.
            (DevicePc::RecheckAvailIdx, EffectResult::Value(value)) => {
                let idle = if self.has(Bug::StoreLoadAvailEvent) {
                    DevicePc::WriteAvailEvent {
                        event: self.last_avail,
                    }
                } else {
                    DevicePc::Wait
                };
                self.on_avail_idx(value, idle)
            }

            (pc, result) => unreachable!("device got {result:?} in {pc:?}"),
        };
    }

    fn violation(&self) -> Option<Self::Fault> {
        self.violation
    }
}
