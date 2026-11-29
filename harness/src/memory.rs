use crate::{
    error::{ErrorRepr, Result},
    model::{RawDescriptor, Width},
};

/// Simulated guest memory
/// A flat, little endian, sequentially consistent byte array
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SimMem {
    bytes: Vec<u8>,
}

impl SimMem {
    /// Zeroed memory of `len` bytes
    ///
    /// # Panics
    ///
    /// Panics if `len` does not fit in `usize`
    pub fn new(len: u64) -> Self {
        let len = usize::try_from(len).expect("simulated memory fits in usize");
        Self {
            bytes: vec![0; len],
        }
    }

    fn range(&self, addr: u64, len: usize) -> Result<std::ops::Range<usize>> {
        let fault = || ErrorRepr::OutOfBounds { addr };
        let start = usize::try_from(addr).map_err(|_| fault())?;
        let end = start.checked_add(len).ok_or_else(fault)?;
        if end > self.bytes.len() {
            return Err(fault().into());
        }
        Ok(start..end)
    }

    /// Reads `width` bytes at `addr`, zero extended
    ///
    /// # Errors
    ///
    /// Returns an [`ErrorKind::OutOfBounds`](crate::ErrorKind::OutOfBounds) error if the access is out
    /// of bounds
    pub fn read(&self, addr: u64, width: Width) -> Result<u64> {
        let range = self.range(addr, width.bytes())?;
        let mut buf = [0; 8];
        buf[..width.bytes()].copy_from_slice(&self.bytes[range]);
        Ok(u64::from_le_bytes(buf))
    }

    /// Writes the low `width` bytes of `value` at `addr`
    ///
    /// # Errors
    ///
    /// Returns an [`ErrorKind::OutOfBounds`](crate::ErrorKind::OutOfBounds) error if the access is out
    /// of bounds
    pub fn write(&mut self, addr: u64, width: Width, value: u64) -> Result<()> {
        let range = self.range(addr, width.bytes())?;
        self.bytes[range].copy_from_slice(&value.to_le_bytes()[..width.bytes()]);
        Ok(())
    }

    /// Reads a whole descriptor at `addr`
    ///
    /// # Errors
    ///
    /// Returns an [`ErrorKind::OutOfBounds`](crate::ErrorKind::OutOfBounds) error if the access is out
    /// of bounds
    pub fn read_descriptor(&self, addr: u64) -> Result<RawDescriptor> {
        let range = self.range(addr, 16)?;
        let bytes = &self.bytes[range];
        Ok(RawDescriptor {
            addr: u64::from_le_bytes(le(bytes, 0)),
            len: u32::from_le_bytes(le(bytes, 8)),
            flags: u16::from_le_bytes(le(bytes, 12)),
            next: u16::from_le_bytes(le(bytes, 14)),
        })
    }

    /// Writes a whole descriptor at `addr`
    ///
    /// # Errors
    ///
    /// Returns an [`ErrorKind::OutOfBounds`](crate::ErrorKind::OutOfBounds) error if the access is out
    /// of bounds
    pub fn write_descriptor(&mut self, addr: u64, descriptor: RawDescriptor) -> Result<()> {
        self.range(addr, 16)?;
        self.write(addr, Width::U64, descriptor.addr)?;
        self.write(addr + 8, Width::U32, u64::from(descriptor.len))?;
        self.write(addr + 12, Width::U16, u64::from(descriptor.flags))?;
        self.write(addr + 14, Width::U16, u64::from(descriptor.next))
    }
}

/// Copies `N` bytes starting at `at`
fn le<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut out = [0; N];
    out.copy_from_slice(&bytes[at..at + N]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;

    #[test]
    fn round_trips_little_endian() {
        let mut mem = SimMem::new(32);
        mem.write(2, Width::U16, 0xBEEF).unwrap();
        assert_eq!(mem.read(2, Width::U16).unwrap(), 0xBEEF);
        assert_eq!(mem.read(2, Width::U32).unwrap(), 0xBEEF);

        let descriptor = RawDescriptor {
            addr: 0x1122_3344_5566_7788,
            len: 64,
            flags: 2,
            next: 3,
        };
        mem.write_descriptor(16, descriptor).unwrap();
        assert_eq!(mem.read_descriptor(16).unwrap(), descriptor);
    }

    #[test]
    fn out_of_bounds_faults() {
        let mut mem = SimMem::new(4);
        let out_of_bounds = ErrorKind::OutOfBounds;
        assert_eq!(mem.read(3, Width::U16).unwrap_err().kind(), out_of_bounds);
        assert_eq!(
            mem.write(4, Width::U16, 0).unwrap_err().kind(),
            out_of_bounds
        );
        assert_eq!(mem.read_descriptor(0).unwrap_err().kind(), out_of_bounds);
    }
}
