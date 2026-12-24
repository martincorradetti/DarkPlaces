//! Music modules: the part of one that is rendered while it is played.
//!
//! Derived from `snd_xmp.c`.

/// The size of [`Window`]'s buffer in bytes.
const BUFFER: usize = 65536;

/// Something that renders a module.
pub trait Player {
    /// Fills this with the next samples. Returns false at the end or if something is wrong.
    fn render(&mut self, out: &mut [u8]) -> bool;
}

/// Which sampling rate to use if the engine mixes with this one.
pub fn rate(mixer: u32) -> u32 {
    match mixer {
        // What libxmp supports.
        0..4000 => 8000,
        49171.. => 48000,
        _ => mixer,
    }
}

/// The part of a module that is rendered. All zeros is a valid state, in which it is empty.
#[repr(C)]
#[derive(Debug)]
pub struct Window {
    /// The first frame in the buffer.
    first: i32,
    /// How many there are.
    frames: i32,
    buffer: [u8; BUFFER],
}

impl Window {
    /// Writes the frames from `first` on, as numbers from -1 to 1, and moves on as needed. A
    /// frame has a sample for each channel. The module just goes on after a jump. After its
    /// end, there are zeros.
    ///
    /// `width` is how many bytes the engine takes for a sample. As in C, the samples are
    /// always read as numbers of 2 bytes.
    pub fn fetch(
        &mut self,
        player: &mut impl Player,
        width: u16,
        channels: u16,
        first: i32,
        out: &mut [f32],
    ) {
        let channels = usize::from(channels);
        let size = usize::from(width) * channels;
        if size == 0 {
            return;
        }
        let most = BUFFER / size;
        let mut place = first;
        let mut rest = out;
        // At least once, because even without samples to write this may move.
        loop {
            let count = rest.len().min(most * channels);
            let (part, others) = rest.split_at_mut(count);
            self.fetch_part(player, size, place, count / channels, part);
            if others.is_empty() {
                break;
            }
            place = place.saturating_add(most as i32);
            rest = others;
        }
    }

    /// The same for `count` frames of `size` bytes, which fit into the buffer.
    fn fetch_part(
        &mut self,
        player: &mut impl Player,
        size: usize,
        first: i32,
        count: usize,
        out: &mut [f32],
    ) {
        let end = |first: i32, frames: i64| i64::from(first) + frames;

        // The first one can be directly behind the buffer, but no further, as after a time
        // in which the sound couldn't be heard.
        if self.first > first || end(self.first, self.frames.into()) < first.into() {
            self.first = first;
            self.frames = 0;
        }

        if end(first, count as i64) > end(self.first, self.frames.into()) {
            // Keep what is still needed, and render as much as fits behind it.
            let passed = (first - self.first) as usize;
            let known = self.frames as usize;
            self.buffer.copy_within(passed * size..known * size, 0);
            self.first = first;
            let mut frames = known - passed;
            // This should be behind what was kept, but is at the start (see `KNOWN_BUGS.md`).
            let length = BUFFER - frames * size;
            let new = &mut self.buffer[..length];
            if player.render(new) {
                frames += length / size;
            } else {
                new.fill(0);
            }
            self.frames = frames as i32;
        }

        let samples = &self.buffer[(first - self.first) as usize * size..];
        let samples = samples.chunks_exact(2);
        let (out, silent) = out.split_at_mut(out.len().min(samples.len()));
        for (out, sample) in out.iter_mut().zip(samples) {
            *out = f32::from(i16::from_ne_bytes([sample[0], sample[1]])) * (1.0 / 32768.0);
        }
        silent.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts up, with a number of 2 bytes for each sample.
    struct Counter {
        next: i16,
        left: usize,
    }

    impl Player for Counter {
        fn render(&mut self, out: &mut [u8]) -> bool {
            if self.left == 0 {
                return false;
            }
            self.left -= 1;
            for out in out.chunks_exact_mut(2) {
                out.copy_from_slice(&self.next.to_ne_bytes());
                self.next = self.next.wrapping_add(1);
            }
            true
        }
    }

    fn window() -> Box<Window> {
        Box::new(Window {
            first: 0,
            frames: 0,
            buffer: [7; BUFFER],
        })
    }

    fn numbers(window: &mut Window, player: &mut Counter, first: i32, count: usize) -> Vec<i32> {
        let mut out = vec![9.0; count * 2];
        window.fetch(player, 2, 2, first, &mut out);
        out.into_iter().map(|out| (out * 32768.0) as i32).collect()
    }

    #[test]
    fn parts_are_continued() {
        let mut player = Counter { next: 0, left: 9 };
        let mut window = window();
        assert_eq!(numbers(&mut window, &mut player, 0, 3), [0, 1, 2, 3, 4, 5]);
        assert_eq!(numbers(&mut window, &mut player, 2, 2), [4, 5, 6, 7]);
        // Directly behind the buffer, or much further, the module goes on where it was.
        for place in [BUFFER as i32 / 4, 90_000] {
            let next = i32::from(player.next);
            assert_eq!(
                numbers(&mut window, &mut player, place, 1),
                [next, next + 1]
            );
        }
    }

    #[test]
    fn large_parts_are_split() {
        let mut player = Counter { next: 0, left: 9 };
        let all = numbers(&mut window(), &mut player, 0, 40_000);
        assert!((all.windows(2)).all(|pair| pair[1] as i16 == (pair[0] as i16).wrapping_add(1)));
    }

    #[test]
    fn the_end_is_silent() {
        let mut player = Counter { next: 5, left: 1 };
        let mut window = window();
        assert_eq!(numbers(&mut window, &mut player, 0, 1), [5, 6]);
        assert_eq!(
            numbers(&mut window, &mut player, BUFFER as i32 / 4, 2),
            [0; 4]
        );
    }

    #[test]
    fn small_samples_are_read_in_pairs() {
        let mut player = Counter { next: 1, left: 1 };
        let mut out = vec![9.0; BUFFER];
        window().fetch(&mut player, 1, 1, 0, &mut out);
        assert_eq!(out[0], 1.0 / 32768.0);
        assert_eq!(out[BUFFER / 2..], vec![0.0; BUFFER / 2]);
    }

    #[test]
    fn rates_are_limited() {
        assert_eq!(
            [0, 3999, 4000, 49170, 49171].map(rate),
            [8000, 8000, 4000, 49170, 48000]
        );
    }
}
