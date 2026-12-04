//! The planted bugs, each taken from a real fix in a rust-vmm based virtqueue (see the report's
//! table of bugs for the commits).
//!
//! At most one bug is active per run, so every failure is caused by that bug. [`Bug::None`] is the
//! correct protocol, which must never fail under any schedule.
//!
//! Every bug lives in the device, so only [`super::Device`] carries one. Each is planted as the
//! smallest change that reproduces the original: the reordering a missing barrier allows, or a
//! missing recheck.

use super::{Device, DeviceFault, Driver};
use crate::{RunStatus, Violation};
use std::fmt::{self, Display};

/// Which bug, if any, is active in the device
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum Bug {
    /// The correct protocol
    #[default]
    None,

    /// Bug 1 (Cloud Hypervisor `72b73615`): the device re-reads `avail.idx` before writing
    /// `avail_event`, a store to load reordering that a release fence alone still allows
    StoreLoadAvailEvent,

    /// Bug 2 (rust-vmm `vm-virtio` `6be66cd`): the device arms `avail_event` from a fresh read of
    /// `avail.idx` instead of `last_avail`, and does not re-check the ring afterwards
    ArmFromFreshIdx,

    /// Bug 3 (Firecracker `1782e9ce`): the device reads the ring slot before `avail.idx`, the load
    /// to load reordering allowed when the acquire is missing
    LoadLoadRing,

    /// Bug 4 (Firecracker `0899ee51`, rust-vmm `vhost` `8c00b88`): the device discards a kick that
    /// arrived while it was activating, then waits instead of polling the ring
    KickLostOnActivate,

    /// Bug 5 (rust-vmm `vhost-device` `842abb0`): the drain loop never advances `last_avail`, so
    /// the re-check after arming always finds work and the device never sleeps
    ///
    /// Currently unused because our graph cannot handle cycles
    DrainNoAdvance,
}

/// How a bug shows itself when a schedule exposes it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Observed {
    /// Both sides wait for a notification that never comes
    Deadlock,

    /// The device reads a stale head or descriptor
    StaleRead,

    /// The device spins forever without making progress
    Livelock,
}

impl Bug {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::StoreLoadAvailEvent,
        Self::ArmFromFreshIdx,
        Self::LoadLoadRing,
        Self::KickLostOnActivate,
        Self::DrainNoAdvance,
    ];

    /// Whether the device implements this bug yet. An unplanted bug would silently run the correct
    /// protocol and report `p_b = 0`, so the CLI refuses it. Flip each arm once its bug is planted.
    pub const fn is_planted(self) -> bool {
        match self {
            Self::None
            | Self::StoreLoadAvailEvent
            | Self::ArmFromFreshIdx
            | Self::LoadLoadRing
            | Self::KickLostOnActivate => true,
            Self::DrainNoAdvance => false,
        }
    }

    /// Every bug planted so far, without the correct protocol ([`Bug::None`])
    pub fn planted() -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(|&bug| bug != Self::None && bug.is_planted())
    }

    /// The bug's command line name, e.g. `arm-from-fresh-idx`. It never changes, so CSVs use it as
    /// a key.
    pub fn name(self) -> String {
        use clap::ValueEnum;
        self.to_possible_value()
            .map_or_else(String::new, |v| v.get_name().to_owned())
    }

    /// The bug's number in the report, `None` for the correct protocol
    pub const fn number(self) -> Option<u8> {
        match self {
            Self::None => None,
            Self::StoreLoadAvailEvent => Some(1),
            Self::ArmFromFreshIdx => Some(2),
            Self::LoadLoadRing => Some(3),
            Self::KickLostOnActivate => Some(4),
            Self::DrainNoAdvance => Some(5),
        }
    }

    /// How the bug is expected to show itself
    pub const fn observed(self) -> Option<Observed> {
        match self {
            Self::None => None,
            Self::StoreLoadAvailEvent | Self::ArmFromFreshIdx | Self::KickLostOnActivate => {
                Some(Observed::Deadlock)
            }
            Self::LoadLoadRing => Some(Observed::StaleRead),
            Self::DrainNoAdvance => Some(Observed::Livelock),
        }
    }

    /// The depth estimated by hand from the fix, to compare against the smallest PCT depth with a
    /// non-zero exact `p_b`
    pub const fn estimated_depth(self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::StoreLoadAvailEvent | Self::ArmFromFreshIdx | Self::LoadLoadRing => Some(2),
            Self::KickLostOnActivate | Self::DrainNoAdvance => Some(1),
        }
    }

    /// Whether a run that ended in `status` exposed this bug. This is the target of `p_b`.
    ///
    /// A livelock never reaches a terminal state, so a sampled run only sees it as
    /// [`RunStatus::StepLimit`], and an exact analysis has to treat the cycle itself as absorbing.
    pub fn exposed_by(self, status: &RunStatus<Driver, Device>) -> bool {
        match self.observed() {
            None => false,
            Some(Observed::Deadlock) => *status == RunStatus::Deadlock,
            Some(Observed::StaleRead) => matches!(
                status,
                RunStatus::Violation(Violation::Device(
                    DeviceFault::BadHead | DeviceFault::StaleDescriptor
                ))
            ),
            Some(Observed::Livelock) => *status == RunStatus::StepLimit,
        }
    }
}

impl Display for Bug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.name();
        match self.number() {
            Some(n) => write!(f, "{n} ({name})"),
            None => f.write_str(&name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bug;

    #[test]
    fn every_bug_but_none_has_metadata() {
        for bug in Bug::ALL {
            let real = bug != Bug::None;
            assert_eq!(bug.number().is_some(), real, "{bug:?}");
            assert_eq!(bug.observed().is_some(), real, "{bug:?}");
            assert_eq!(bug.estimated_depth().is_some(), real, "{bug:?}");
        }
    }

    #[test]
    fn the_correct_protocol_is_never_exposed() {
        use crate::RunStatus;
        for status in [RunStatus::Done, RunStatus::Deadlock, RunStatus::StepLimit] {
            assert!(!Bug::None.exposed_by(&status));
        }
    }
}
