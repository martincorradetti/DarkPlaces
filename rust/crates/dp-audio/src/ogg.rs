//! Ogg Vorbis sounds: how a decoder reads the file, what the tags say, and the part of a
//! long sound that is decompressed while it is played.

use core::ffi::CStr;
use core::ops::Range;

/// Bytes per sample. All sounds are decompressed to 16 bits.
pub const WIDTH: u16 = 2;

/// The size of [`Window`]'s buffer in bytes.
const BUFFER: usize = 65536;

/// Where a decoder is in a file that is completely in memory.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    position: i64,
    size: i64,
}

/// What an offset counts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The start of the file.
    Start,
    /// Where the decoder is.
    Current,
    /// The end of the file.
    End,
}

impl Place {
    /// The start of a file of this size.
    pub fn start(size: i64) -> Self {
        Self { position: 0, size }
    }

    /// Reads up to `count` items of `size` bytes, as `fread` does, but no part of an item.
    /// Returns which bytes of the file they are, and how many items.
    pub fn read(&mut self, size: usize, count: usize) -> (Range<usize>, usize) {
        let start = usize::try_from(self.position).unwrap_or(0);
        let rest = usize::try_from(self.size - self.position).unwrap_or(0);
        let count = rest.checked_div(size).unwrap_or(0).min(count);
        let length = size * count;
        self.position += length as i64;
        (start..start + length, count)
    }

    /// Goes to another place, which can be the end. Returns whether it exists.
    pub fn seek(&mut self, offset: i64, origin: Origin) -> bool {
        let start = match origin {
            Origin::Start => 0,
            Origin::Current => self.position,
            Origin::End => self.size,
        };
        let place = start.checked_add(offset);
        let place = place.filter(|place| (0..=self.size).contains(place));
        self.position = place.unwrap_or(self.position);
        place.is_some()
    }

    /// The number of bytes before this place.
    pub fn position(&self) -> i64 {
        self.position
    }
}

/// What the tags of a file say about how to play it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tags {
    /// Where to go on after the end, in samples per channel. The same as the length of the
    /// file if the sound isn't repeated.
    pub loop_start: u32,
    /// Where the sound ends.
    pub length: u32,
    /// The highest sample, or 0 if that isn't known.
    pub peak: f64,
    /// How much louder it should be, in decibels.
    pub gain: f64,
}

/// How loud to play a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// A factor for the samples.
    pub factor: f32,
    /// The highest sample.
    pub peak: f32,
    /// Whether the file says what the highest sample is. Otherwise it is assumed to be 1.
    pub has_peak: bool,
}

impl Tags {
    /// For a file of this length without tags.
    pub fn none(length: u32) -> Self {
        Self {
            loop_start: length,
            length,
            peak: 0.0,
            gain: 0.0,
        }
    }

    /// For a file of this length. `find` returns the number in the first tag with a name.
    pub fn read(length: u32, mut find: impl FnMut(&CStr) -> Option<f64>) -> Self {
        enum End {
            At(f64),
            After(f64),
        }

        let mut tags = Self::none(length);
        tags.peak = find(c"REPLAYGAIN_TRACK_PEAK").unwrap_or(0.0);
        tags.gain = find(c"REPLAYGAIN_TRACK_GAIN").unwrap_or(0.0);

        let (start, end) = if let Some(start) = find(c"LOOP_START") {
            // DarkPlaces, and some Japanese program.
            let end = find(c"LOOP_END").map(End::At);
            (start, end.or_else(|| find(c"LOOP_LENGTH").map(End::After)))
        } else if let Some(start) = find(c"LOOPSTART") {
            // RPG Maker VX
            let end = find(c"LOOPLENGTH").map(End::After);
            (start, end.or_else(|| find(c"LOOPEND").map(End::At)))
        } else if let Some(start) = find(c"LOOPPOINT") {
            // Sonic Robo Blast 2
            (start, None)
        } else {
            return tags;
        };
        // The conversion rounds down. What isn't a number is 0.
        let limit = |place: f64| (place as u32).min(length);
        tags.loop_start = limit(start);
        match end {
            None => {}
            Some(End::At(end)) => tags.length = limit(end),
            Some(End::After(count)) => {
                tags.length = limit(f64::from(tags.loop_start) + count);
            }
        }
        tags
    }

    /// How loud to play the sound, if the tags say something about that. It never gets so
    /// loud that the highest sample is cut off.
    pub fn volume(&self) -> Option<Volume> {
        if self.peak == 0.0 && self.gain == 0.0 {
            return None;
        }
        // This is infinite without a peak.
        let most = 1.0 / self.peak;
        let wanted = (self.gain * f64::from(0.05_f32) * core::f64::consts::LN_10).exp();
        // Not `min`, which would treat what isn't a number in another way.
        let factor = if most < wanted { most } else { wanted };
        let has_peak = self.peak != 0.0;
        Some(Volume {
            factor: factor as f32,
            peak: if has_peak { self.peak as f32 } else { 1.0 },
            has_peak,
        })
    }
}

/// Whether to decompress a sound while it is played, if the user wants that for sounds of
/// this many seconds. That needs `overhead` bytes of memory, so it isn't worth it for
/// sounds with fewer samples. `length` is in samples per channel.
pub fn is_long(length: u32, rate: u32, seconds: f32, overhead: usize) -> bool {
    let (overhead, limit) = (overhead as f32, seconds * rate as f32);
    length as f32 > if overhead > limit { overhead } else { limit }
}

/// How much memory a decompressed sound needs, in bytes. `None` if that doesn't fit into 32
/// bits. `length` is in samples per channel.
pub fn size(length: u32, channels: u16) -> Option<u32> {
    length
        .checked_mul(channels.into())?
        .checked_mul(WIDTH.into())
}

/// Something that decompresses a sound.
pub trait Decoder {
    /// Goes to a frame, which has a sample for each channel. Returns whether that worked.
    fn seek(&mut self, frame: i32) -> bool;
    /// Writes the next samples, as numbers of 2 bytes in the order of this machine. Returns
    /// how many bytes there were, or 0 at the end or if something is wrong.
    fn read(&mut self, out: &mut [u8]) -> usize;
}

/// The part of a long sound that is decompressed. All zeros is a valid state, in which it is
/// empty.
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
    /// Writes the frames from `first` on, as numbers from -1 to 1, and moves on as needed.
    /// What the decoder can't deliver is left as it is or becomes 0. `channels` must not be
    /// 0, nor change.
    pub fn fetch(
        &mut self,
        decoder: &mut impl Decoder,
        channels: u16,
        first: i32,
        out: &mut [f32],
    ) {
        let channels = usize::from(channels);
        let most = BUFFER / (channels * usize::from(WIDTH));
        let mut place = first;
        let mut rest = out;
        // At least once, because even without samples to write this may move.
        loop {
            let count = rest.len().min(most * channels);
            let (part, others) = rest.split_at_mut(count);
            self.fetch_part(decoder, channels, place, part);
            if others.is_empty() {
                break;
            }
            place = place.saturating_add(most as i32);
            rest = others;
        }
    }

    /// The same for samples that fit into the buffer.
    fn fetch_part(
        &mut self,
        decoder: &mut impl Decoder,
        channels: usize,
        first: i32,
        out: &mut [f32],
    ) {
        let size = channels * usize::from(WIDTH);
        let end = |first: i32, frames: i64| i64::from(first) + frames;

        // The first one can be directly behind the buffer, but no further, as after a time
        // in which the sound couldn't be heard.
        if self.first > first || end(self.first, self.frames.into()) < first.into() {
            self.first = first;
            self.frames = 0;
            if !decoder.seek(first) {
                return;
            }
        }

        let wanted = end(first, (out.len() / channels) as i64);
        if wanted > end(self.first, self.frames.into()) {
            // Keep what is still needed, and fill the rest of the buffer.
            let passed = (first - self.first) as usize;
            let known = self.frames as usize;
            self.buffer.copy_within(passed * size..known * size, 0);
            self.first = first;
            let kept = (known - passed) * size;
            let new = &mut self.buffer[kept..];
            let mut done = 0;
            while done < new.len() {
                let left = &mut new[done..];
                let most = left.len();
                match decoder.read(left) {
                    0 => break,
                    count => done += count.min(most),
                }
            }
            let space = new.len();
            if done < space {
                // This should be the end of the buffer, but starts too early (see
                // `KNOWN_BUGS.md`).
                self.buffer[done..space].fill(0);
            }
            self.frames = ((kept + done) / size) as i32;
        }

        let samples = &self.buffer[(first - self.first) as usize * size..];
        for (out, sample) in out.iter_mut().zip(samples.chunks_exact(2)) {
            *out = f32::from(i16::from_ne_bytes([sample[0], sample[1]])) * (1.0 / 32768.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_in_items() {
        let mut place = Place::start(10);
        assert_eq!(place.read(1, 4), (0..4, 4));
        // The last item isn't complete.
        assert_eq!(place.read(4, 5), (4..8, 1));
        assert_eq!(place.read(4, 5), (8..8, 0));
        assert_eq!(place.read(0, 5), (8..8, 0));
        assert_eq!(place.read(1, usize::MAX), (8..10, 2));
        assert_eq!(place.position(), 10);
    }

    #[test]
    fn places_outside_of_the_file_are_refused() {
        let mut place = Place::start(10);
        assert!(place.seek(-3, Origin::End));
        assert!(place.seek(2, Origin::Current));
        assert_eq!(place.position(), 9);
        assert!(!place.seek(2, Origin::Current));
        assert!(!place.seek(-1, Origin::Start));
        assert!(!place.seek(i64::MAX, Origin::End));
        assert_eq!(place.position(), 9);
        assert!(place.seek(10, Origin::Start));
    }

    fn read(tags: &[(&CStr, f64)]) -> Tags {
        Tags::read(1000, |name| {
            tags.iter().find(|tag| tag.0 == name).map(|tag| tag.1)
        })
    }

    #[test]
    fn loops_have_an_end_or_a_length() {
        let range = |tags: &[_]| {
            let tags = read(tags);
            (tags.loop_start, tags.length)
        };
        assert_eq!(range(&[]), (1000, 1000));
        assert_eq!(range(&[(c"LOOP_END", 500.0)]), (1000, 1000));
        let start = (c"LOOP_START", 200.9);
        let length = (c"LOOP_LENGTH", 300.5);
        assert_eq!(range(&[start]), (200, 1000));
        assert_eq!(range(&[start, length]), (200, 500));
        assert_eq!(range(&[start, length, (c"LOOP_END", 400.0)]), (200, 400));
        let start = (c"LOOPSTART", -5.0);
        let end = (c"LOOPEND", 1e30);
        assert_eq!(range(&[start, end]), (0, 1000));
        assert_eq!(range(&[start, end, (c"LOOPLENGTH", 7.0)]), (0, 7));
        assert_eq!(range(&[(c"LOOPPOINT", f64::NAN)]), (0, 1000));
    }

    #[test]
    fn the_peak_limits_the_volume() {
        let volume = |peak, gain| {
            let tags = [
                (c"REPLAYGAIN_TRACK_PEAK", peak),
                (c"REPLAYGAIN_TRACK_GAIN", gain),
            ];
            let volume = read(&tags).volume();
            volume.map(|v| ((v.factor * 100.0).round(), v.peak, v.has_peak))
        };
        assert_eq!(volume(0.0, 0.0), None);
        assert_eq!(volume(0.5, 20.0), Some((200.0, 0.5, true)));
        assert_eq!(volume(0.5, -20.0), Some((10.0, 0.5, true)));
        assert_eq!(volume(0.0, 20.0), Some((1000.0, 1.0, false)));
    }

    #[test]
    fn sizes_are_limited() {
        assert_eq!(size(1000, 2), Some(4000));
        assert_eq!(size(1 << 30, 1), Some(1 << 31));
        assert_eq!(size(1 << 30, 2), None);
        assert!(is_long(2001, 1000, 2.0, 500) && !is_long(2000, 1000, 2.0, 500));
        assert!(!is_long(2001, 1000, 2.0, 5000));
        assert!(!is_long(2001, 1000, f32::NAN, 5000));
    }

    /// Each sample is its place in the sound, which has this many.
    struct Counter {
        next: i32,
        length: i32,
        seeks: usize,
    }

    impl Decoder for Counter {
        fn seek(&mut self, frame: i32) -> bool {
            self.seeks += 1;
            self.next = frame;
            frame <= self.length
        }

        fn read(&mut self, out: &mut [u8]) -> usize {
            let left = (self.length - self.next) as usize;
            let count = left.min(out.len() / 2).min(1000);
            for out in out.chunks_exact_mut(2).take(count) {
                out.copy_from_slice(&(self.next as i16).to_ne_bytes());
                self.next += 1;
            }
            count * 2
        }
    }

    #[test]
    fn the_window_moves_forwards_without_seeking() {
        let mut window = Box::new(Window {
            first: 0,
            frames: 0,
            buffer: [0; BUFFER],
        });
        let mut counter = Counter {
            next: 0,
            length: 50_000,
            seeks: 0,
        };
        let sample = |place: i32| f32::from(place as i16) / 32768.0;
        for (first, count, seeks) in [
            (0, 1000, 0),
            (999, 4000, 0),
            (32_000, 3000, 0),
            (100, 40_000, 1),
            (49_990, 5, 1),
        ] {
            let mut out = vec![9.0; count];
            window.fetch(&mut counter, 1, first, &mut out);
            for (place, out) in (first..).zip(out) {
                assert_eq!(out, sample(place));
            }
            assert_eq!(counter.seeks, seeks);
        }
        // Nothing is written if the decoder can't go there.
        let mut out = [9.0; 2];
        window.fetch(&mut counter, 1, 50_001, &mut out);
        assert_eq!(out, [9.0; 2]);
    }
}
