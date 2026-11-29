//! Where each part of a split virtqueue lives in guest memory (spec 2.7).
//!
//! ```text
//! descriptor table  16 * q bytes        align 16
//! available ring    flags, idx, ring[q] (u16 each), used_event (u16)          align 2
//! used ring         flags, idx (u16), ring[q] (u32 id, u32 len), avail_event   align 4
//! ```
//!
//! All fields are little endian. Ring accessors take the free-running index and wrap it
//! themselves, so callers can pass `avail_idx` straight through.

/// Size of one `struct virtq_desc`
pub const DESCRIPTOR_SIZE: u64 = 16;

/// Offsets of the fields inside a descriptor
pub mod descriptor_field {
    pub const ADDR: u64 = 0;
    pub const LEN: u64 = 8;
    pub const FLAGS: u64 = 12;
    pub const NEXT: u64 = 14;
}

/// Size of one `struct virtq_used_elem`
const USED_ELEM_SIZE: u64 = 8;

/// The addresses of one split virtqueue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layout {
    queue_size: u16,
    descriptor_table: u64,
    available: u64,
    used: u64,
    end: u64,
}

/// Rounds value up to the nearest multiple of align
const fn align_up(value: u64, align: u64) -> u64 {
    value.div_ceil(align) * align
}

impl Layout {
    /// Lays out a queue of `queue_size` entries starting at address `base`.
    ///
    /// # Panics
    ///
    /// Panics if `queue_size` is not a power of two, which the spec requires for split rings.
    pub const fn new(base: u64, queue_size: u16) -> Self {
        assert!(
            queue_size.is_power_of_two(),
            "queue size must be a power of two"
        );
        let q = queue_size as u64;

        // as mentioned above, descriptor table needs to be aligned to 16 bytes
        let descriptor_table = align_up(base, 16);

        // the available ring starts right after the descriptor table, already 16 byte aligned so no
        // alignment is needed
        let available = descriptor_table + DESCRIPTOR_SIZE * q;

        // the used chain needs to be 4 byte aligned
        let used = align_up(available + 6 + 2 * q, 4);

        // the end of the virtqueue
        let end = used + 6 + USED_ELEM_SIZE * q;

        Self {
            queue_size,
            descriptor_table,
            available,
            used,
            end,
        }
    }

    pub const fn queue_size(&self) -> u16 {
        self.queue_size
    }

    /// The first address past this queue, which is where a second queue could start
    pub const fn end(&self) -> u64 {
        self.end
    }

    const fn slot(&self, index: u16) -> u64 {
        (index % self.queue_size) as u64
    }

    /// Start of descriptor `index`. Add a [`descriptor_field`] offset for a single field.
    pub const fn descriptor(&self, index: u16) -> u64 {
        self.descriptor_table + DESCRIPTOR_SIZE * self.slot(index)
    }

    pub const fn avail_flags(&self) -> u64 {
        self.available
    }

    pub const fn avail_idx(&self) -> u64 {
        self.available + 2
    }

    /// The available ring entry for free-running index `index`
    pub const fn avail_ring(&self, index: u16) -> u64 {
        self.available + 4 + 2 * self.slot(index)
    }

    pub const fn used_event(&self) -> u64 {
        self.available + 4 + 2 * self.queue_size as u64
    }

    pub const fn used_flags(&self) -> u64 {
        self.used
    }

    pub const fn used_idx(&self) -> u64 {
        self.used + 2
    }

    /// The `id` field of the used ring entry for free-running index `index`. The `len` field is
    /// 4 bytes after it.
    pub const fn used_ring(&self, index: u16) -> u64 {
        self.used + 4 + USED_ELEM_SIZE * self.slot(index)
    }

    /// Used for notification supression, which means we probably won't use it but the spec defines
    /// it
    pub const fn avail_event(&self) -> u64 {
        self.used + 4 + USED_ELEM_SIZE * self.queue_size as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_match_the_spec_for_q8() {
        let layout = Layout::new(0, 8);
        assert_eq!(layout.descriptor(0), 0);
        assert_eq!(layout.descriptor(9), 16);
        assert_eq!(layout.avail_idx(), 130);
        assert_eq!(layout.avail_ring(0), 132);
        assert_eq!(layout.used_event(), 148);
        assert_eq!(layout.used_idx(), 154);
        assert_eq!(layout.used_ring(1), 164);
        assert_eq!(layout.avail_event(), 220);
        assert_eq!(layout.end(), 222);
    }
}
