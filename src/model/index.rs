//! Helpers for the free-running ring indices both sides read and compare

/// Whether publishing `new` after `old` passes `event` (`vring_need_event` in the spec).
///
/// If it does, the other side asked to be notified. All three are free-running indices, so the
/// comparison uses wrapping arithmetic.
pub const fn need_event(event: u16, new: u16, old: u16) -> bool {
    new.wrapping_sub(event).wrapping_sub(1) < new.wrapping_sub(old)
}

/// The value of a `u16` read. [`SimMem`](crate::SimMem) zero extends reads, so it always fits.
pub(super) fn read_u16(value: u64) -> u16 {
    let Ok(value) = u16::try_from(value) else {
        unreachable!("a u16 read returned {value}")
    };
    value
}

#[cfg(test)]
mod tests {
    use super::need_event;

    #[test]
    fn need_event_matches_the_spec() {
        // asked to be woken once index 3 is published
        assert!(need_event(3, 4, 3));
        assert!(need_event(3, 5, 2));
        assert!(!need_event(3, 3, 2));
        assert!(!need_event(5, 4, 2));

        // the zeroed initial event index asks for the very first publish
        assert!(need_event(0, 1, 0));

        // free-running indices wrap
        assert!(need_event(u16::MAX, 0, u16::MAX));
        assert!(!need_event(1, 0, u16::MAX));
    }
}
