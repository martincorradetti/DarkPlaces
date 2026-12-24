//! What an audio device plays.
//!
//! Derived from `snd_sdl.c`. A device asks for sound a block at a time. It is in a ring
//! that goes on at its start after its end, unless it is mixed when the device asks.

/// How many frames a device should ask for at once: a power of two that takes at least so
/// many milliseconds, but not less than 512 or more than 8192.
pub fn block_size(speed: u32, milliseconds: f32) -> u16 {
    let frames = (f64::from(speed) * f64::from(milliseconds) / 1000.0).ceil();
    // If the setting isn't a number, this is 0 before the last step.
    let frames = frames.clamp(512.0, 8192.0) as u16;
    frames.max(512).next_power_of_two()
}

/// The byte that silence consists of, for samples of this many bytes. Only single bytes
/// have no sign.
pub fn silence(width: u16) -> u8 {
    if width == 1 { 0x80 } else { 0 }
}

/// The frames in a ring that haven't been played. Frames are counted from the start of
/// the sound, and start again at 0 after the highest number.
#[derive(Clone, Copy, Debug)]
pub struct Pending {
    /// The first one.
    pub start: u32,
    /// Behind the last one.
    pub end: u32,
}

impl Pending {
    /// How many of `wanted` frames there are.
    pub fn available(self, wanted: u32) -> u32 {
        wanted.min(self.end.wrapping_sub(self.start))
    }

    /// Copies the first `count` frames, which should be [`available`](Self::available),
    /// from the ring to `out`, and fills the rest with `silence`. `frame` is the size of a
    /// frame, and `capacity` how many the ring has space for.
    pub fn copy(
        self,
        count: u32,
        ring: &[u8],
        capacity: u32,
        frame: usize,
        silence: u8,
        out: &mut [u8],
    ) {
        let Some(first) = self.start.checked_rem(capacity) else {
            out.fill(silence);
            return;
        };
        let length = out.len().min(count as usize * frame);
        let (before, behind) = ring.split_at(ring.len().min(first as usize * frame));
        let (out, rest) = out.split_at_mut(length);
        if let Some(behind) = behind.get(..length) {
            out.copy_from_slice(behind);
        } else {
            let (out, wrapped) = out.split_at_mut(behind.len());
            let (wrapped, missing) = wrapped.split_at_mut(wrapped.len().min(before.len()));
            out.copy_from_slice(behind);
            wrapped.copy_from_slice(&before[..wrapped.len()]);
            missing.fill(silence);
        }
        rest.fill(silence);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_have_a_good_size() {
        for (speed, milliseconds, size) in [
            (48000, 20.0, 1024),
            (48000, 10.0, 512),
            (1000, 1024.0, 1024),
            (1000, 1024.5, 2048),
            (48000, 1e9, 8192),
            (48000, -5.0, 512),
            (48000, f32::NAN, 512),
        ] {
            assert_eq!(block_size(speed, milliseconds), size);
        }
    }

    #[test]
    fn a_ring_goes_on_at_its_start() {
        let ring = [10, 11, 20, 21, 30, 31, 40, 41];
        let play = |start, end| {
            let mut out = [1; 6];
            let pending = Pending { start, end };
            pending.copy(pending.available(3), &ring, 4, 2, 0, &mut out);
            out
        };
        assert_eq!(play(5, 9), [20, 21, 30, 31, 40, 41]);
        assert_eq!(play(7, 11), [40, 41, 10, 11, 20, 21]);
        assert_eq!(play(3, 5), [40, 41, 10, 11, 0, 0]);
        assert_eq!(play(3, 4), [40, 41, 0, 0, 0, 0]);
        assert_eq!(play(3, 3), [0; 6]);
        assert_eq!(play(u32::MAX, 1), [40, 41, 10, 11, 0, 0]);
    }
}
