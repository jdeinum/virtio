/// How many bytes a read or write covers. The split ring only needs these widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Width {
    U16,
    U32,
    U64,
}

impl Width {
    /// The number of bytes this width covers
    pub const fn bytes(self) -> usize {
        match self {
            Self::U16 => 2,
            Self::U32 => 4,
            Self::U64 => 8,
        }
    }
}

/// A descriptor as laid out in guest memory (`struct virtq_desc` in the spec)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RawDescriptor {
    pub addr: u64,
    pub len: u32,
    pub flags: u16,
    pub next: u16,
}

/// The one thing a task wants to do next. Each variant is a single scheduling point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    /// Read `width` bytes at `addr`. Completes with [`EffectResult::Value`].
    Read { addr: u64, width: Width },

    /// Write the low `width` bytes of `value` at `addr`. Completes with [`EffectResult::Ack`].
    Write { addr: u64, width: Width, value: u64 },

    /// Read a whole descriptor as one access. Completes with [`EffectResult::Descriptor`].
    ///
    /// Real hardware does not read 16 bytes atomically, so this is a modelling choice. Use four
    /// field reads instead if the descriptor fields need to interleave separately.
    ReadDescriptor { addr: u64 },

    /// Write a whole descriptor as one access. Completes with [`EffectResult::Ack`].
    WriteDescriptor {
        addr: u64,
        descriptor: RawDescriptor,
    },

    /// Notify the other side: a kick (driver to device) or an interrupt (device to driver).
    /// Notifications coalesce, like an ioeventfd that is read and cleared. Completes with
    /// [`EffectResult::Ack`].
    Notify,

    /// Discard any notification waiting for us without blocking, like draining an ioeventfd.
    /// Completes with [`EffectResult::Ack`].
    Clear,

    /// Block until the other side notifies us. The task is not runnable until then, so a lost
    /// notification shows up as a deadlock. Completes with [`EffectResult::Ack`].
    Wait,

    /// The task has finished and will never run again.
    Halt,
}

/// The outcome of an [`Effect`], passed to [`super::Task::complete`]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectResult {
    /// The value a [`Effect::Read`] returned, zero extended
    Value(u64),

    /// The descriptor a [`Effect::ReadDescriptor`] returned
    Descriptor(RawDescriptor),

    /// The effect happened and has nothing to report
    Ack,
}
