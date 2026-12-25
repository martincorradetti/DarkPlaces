//! Sizes for memory and buffers that are only used for one frame.
//!
//! Everything in them goes away at once when the next frame starts, so taking a part only moves a
//! number. If there isn't enough, a larger one is used from then on, and the old one stays until
//! the next frame, because parts of it are still in use.

/// All parts of memory start at a multiple of this.
pub const ALIGNMENT: usize = 16;

/// Some memory or a buffer, of which the first bytes are used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space {
    /// How many bytes there are.
    pub size: usize,
    /// How many of them are used.
    pub used: usize,
}

impl Space {
    /// Takes the next bytes and returns where they start, or `None` if there aren't enough.
    pub fn take(&mut self, size: usize) -> Option<usize> {
        let end = self.used.checked_add(size)?;
        (end <= self.size).then(|| core::mem::replace(&mut self.used, end))
    }
}

/// The next multiple of the alignment, which is a power of two. `None` if there is none.
pub fn aligned(size: usize, alignment: usize) -> Option<usize> {
    let rest = alignment.wrapping_sub(1);
    Some(size.checked_add(rest)? & !rest)
}

/// How many bytes to allocate for a frame if the user wants this many megabytes.
pub fn memory_size(megabytes: f32) -> usize {
    ((megabytes * 1024.0 * 1024.0) as usize).clamp(65536, 1000 << 20)
}

/// The megabytes to try if this wasn't enough. It can be more than [`memory_size`] allows.
pub fn more_memory(megabytes: f32) -> f32 {
    let most = if size_of::<usize>() >= 8 {
        (1_u64 << 42) as f32
    } else {
        1024.0
    };
    limited(megabytes * 2.0, most)
}

/// How many megabytes a buffer should have if the user wants this many. `needed` is how many bytes
/// it has to have at least, if that is possible. `grows` means that it was too small.
pub fn buffer_megabytes(megabytes: f32, grows: bool, needed: usize) -> f32 {
    let megabytes = if grows { megabytes * 2.0 } else { megabytes };
    let mut megabytes = limited(megabytes, 256.0);
    while megabytes * 1024.0 * 1024.0 < needed as f32 {
        megabytes *= 2.0;
    }
    limited(megabytes, 256.0)
}

/// The same in bytes.
pub fn buffer_size(megabytes: f32) -> usize {
    ((megabytes * 1024.0 * 1024.0) as usize).clamp(131_072, 256 << 20)
}

/// What isn't a number becomes the smallest one.
fn limited(megabytes: f32, most: f32) -> f32 {
    if megabytes >= 0.25 {
        megabytes.min(most)
    } else {
        0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_follow_each_other() {
        let mut space = Space { size: 100, used: 0 };
        assert_eq!(space.take(60), Some(0));
        assert_eq!(space.take(41), None);
        assert_eq!(space.take(usize::MAX), None);
        assert_eq!(space.take(40), Some(60));
        assert_eq!(space.take(0), Some(100));
        assert_eq!(space.take(1), None);
        space.used = 60;
        assert_eq!(space.take(1), Some(60));
    }

    #[test]
    fn sizes_are_aligned() {
        let sizes = [0, 1, 16, 17].map(|size| aligned(size, ALIGNMENT));
        assert_eq!(sizes, [0, 16, 16, 32].map(Some));
        assert_eq!(aligned(usize::MAX - 14, ALIGNMENT), None);
        assert_eq!(aligned(5, 1), Some(5));
        assert_eq!(aligned(257, 256), Some(512));
    }

    #[test]
    fn sizes_have_limits() {
        assert_eq!(memory_size(0.5), 1 << 19);
        assert_eq!(memory_size(0.0), 65536);
        assert_eq!(memory_size(-1.0), 65536);
        assert_eq!(memory_size(f32::NAN), 65536);
        assert_eq!(memory_size(1e30), 1000 << 20);
        assert_eq!(more_memory(3.0), 6.0);
        assert_eq!(more_memory(0.0), 0.25);
        assert_eq!(more_memory(f32::NAN), 0.25);
        assert_eq!(more_memory(f32::MAX), more_memory(1e20));
        assert_eq!(buffer_size(0.01), 131_072);
        assert_eq!(buffer_size(1e9), 256 << 20);
        assert_eq!(buffer_megabytes(4.0, false, 131_072), 4.0);
        assert_eq!(buffer_megabytes(4.0, true, 131_072), 8.0);
        assert_eq!(buffer_megabytes(1.0, false, 5 << 20), 8.0);
        assert_eq!(buffer_megabytes(1.0, false, 2 << 20), 2.0);
        assert_eq!(buffer_megabytes(1.0, false, usize::MAX), 256.0);
        assert_eq!(buffer_megabytes(f32::NAN, true, 0), 0.25);
    }
}
