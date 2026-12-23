//! Mixing sounds for up to eight speakers.
//!
//! Each sound is added to a block of [`Frame`]s, at its own speed and volume. Effects
//! change the block, and in the end it is converted to what the sound card wants.

/// One sample for each speaker.
pub type Frame = [f32; 8];

/// The most frames that are mixed at once.
pub const BLOCK: usize = 2048;

/// The most samples per channel that are fetched at once.
const FETCH: i32 = 4096;

/// Space for samples that are being fetched, in mono or stereo.
pub type Fetched = [f32; FETCH as usize * 2];

/// A sound that is being played.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    /// Samples of the sound per frame.
    pub speed: f64,
    /// The volume for each speaker.
    pub volume: Frame,
    /// Whether it can be heard. Otherwise it only moves on.
    pub audible: bool,
    /// 1 or 2. Sounds with any other number can't be heard.
    pub channels: u16,
    /// The length, in samples per channel.
    pub length: i32,
    /// Where to go on after the end, if it is repeated. Less than `length`.
    pub loop_start: Option<i32>,
}

/// Whether a volume is high enough to have an effect, for samples of this many bytes.
pub fn audible(volume: &Frame, width: u16) -> bool {
    // Something that isn't a number doesn't count.
    let loudest = volume.iter().fold(0.0, |a, b| if *b > a { *b } else { a });
    let threshold = match width {
        1 => 1.0 / 256.0,
        2 => 1.0 / 65536.0,
        // 130 decibels, from the quietest sound that people can hear to a jackhammer.
        _ => 1.0e-13,
    };
    loudest >= threshold
}

/// Rounds down. Numbers that are too large become the largest there are.
fn whole(value: f64) -> i32 {
    value.floor() as i32
}

impl Voice {
    /// Adds this to the frames, from a position in the sound, which can be negative if it
    /// starts later. `fetch` writes the samples from the given one on.
    ///
    /// Returns the next position, and whether the sound is over. That is only noticed if
    /// the position doesn't jump over the end (see `KNOWN_BUGS.md`).
    pub fn play(
        &self,
        frames: &mut [Frame],
        speakers: u32,
        mut position: f64,
        fetched: &mut Fetched,
        mut fetch: impl FnMut(i32, &mut [f32]),
    ) -> (f64, bool) {
        let channels = usize::from(self.channels);
        // Sounds aren't played backwards. In C, that writes out of bounds.
        let audible = self.audible && (1..=2).contains(&channels) && self.speed >= 0.0;
        let mut wanted = i32::try_from(frames.len()).unwrap_or(i32::MAX);
        let mut painted = 0;
        let mut start = 0;
        while wanted > 0 {
            if position < 0.0 {
                let count = whole(-position / self.speed).wrapping_add(1);
                let count = count.clamp(1, wanted);
                // This doesn't skip any frames, so the sound starts too early (see
                // `KNOWN_BUGS.md`).
                position += f64::from(count) * self.speed;
                wanted -= count;
                continue;
            }

            // As many frames as there is space for their samples.
            let mut count = wanted;
            let needed = loop {
                start = whole(position);
                let end = whole(position + f64::from(count - 1) * self.speed);
                let needed = if count > 1 {
                    end.wrapping_sub(start).wrapping_add(2)
                } else {
                    2
                };
                if needed <= FETCH {
                    break needed;
                }
                count -= (count >> 2).max(1);
            };

            if audible {
                fetched[..length_of(needed) * channels].fill(0.0);
            }
            let mut done = 0;
            loop {
                let some = needed
                    .wrapping_sub(done)
                    .min(self.length.wrapping_sub(start));
                if some > 0 {
                    if audible {
                        let place = length_of(done) * channels;
                        fetch(start, &mut fetched[place..][..length_of(some) * channels]);
                    }
                    start += some;
                    done += some;
                }
                match self.loop_start {
                    Some(loop_start) if start == self.length && done < needed => {
                        position += f64::from(loop_start - self.length);
                        start = loop_start;
                    }
                    _ => break,
                }
            }

            if audible {
                let resampler = Resampler {
                    fraction: whole((position - position.floor()) * 65536.0),
                    step: whole(self.speed * 65536.0),
                    index: 0,
                };
                let frames = &mut frames[painted..][..length_of(count)];
                painted += length_of(count);
                match (channels, speakers > 2) {
                    (1, false) => {
                        resampler.mix::<1, 2>(frames, fetched, |[mono]| [mono; 2], &self.volume)
                    }
                    (1, true) => {
                        resampler.mix::<1, 8>(frames, fetched, |[mono]| [mono; 8], &self.volume)
                    }
                    (_, false) => {
                        resampler.mix::<2, 2>(frames, fetched, |stereo| stereo, &self.volume)
                    }
                    (_, true) => resampler.mix::<2, 8>(
                        frames,
                        fetched,
                        |[left, right]| {
                            let both = (left + right) * 0.5;
                            [left, right, left, right, both, both, left, right]
                        },
                        &self.volume,
                    ),
                }
            }
            position += f64::from(count) * self.speed;
            wanted -= count;
        }
        (position, self.loop_start.is_none() && start == self.length)
    }
}

/// A number of samples, with negative ones counting as zero.
fn length_of(count: i32) -> usize {
    usize::try_from(count).unwrap_or(0)
}

/// Where the next frame is between the fetched samples.
struct Resampler {
    /// The sample before it, for each channel.
    index: usize,
    /// How far it is from there, in 1/65536.
    fraction: i32,
    /// How far it is from one frame to the next.
    step: i32,
}

impl Resampler {
    /// Adds samples to the frames. `spread` tells which speaker gets what.
    #[inline(never)] // Leaves the compiler more registers.
    fn mix<const CHANNELS: usize, const SPEAKERS: usize>(
        self,
        frames: &mut [Frame],
        fetched: &Fetched,
        spread: impl Fn([f32; CHANNELS]) -> [f32; SPEAKERS],
        volume: &Frame,
    ) {
        let Self {
            mut index,
            mut fraction,
            step,
        } = self;
        // All samples that this needs are there. The remainder only avoids a check.
        let samples = |index: usize| -> [f32; CHANNELS] {
            let place = index % (fetched.len() / CHANNELS) * CHANNELS;
            core::array::from_fn(|i| fetched[place + i])
        };
        // A copy, so that the compiler knows that nothing changes it.
        let volume = *volume;
        for frame in frames {
            let part = fraction as f32 * (1.0 / 65536.0);
            let rest = 1.0 - part;
            let (this, next) = (samples(index), samples(index.wrapping_add(1)));
            let sample = spread(core::array::from_fn(|i| this[i] * rest + next[i] * part));
            for i in 0..SPEAKERS {
                frame[i] += sample[i] * volume[i];
            }
            fraction = fraction.wrapping_add(step);
            index = index.wrapping_add((fraction >> 16) as usize);
            fraction &= 0xffff;
        }
    }
}

/// Makes loud parts quieter, so that nothing is cut off.
#[derive(Debug)]
pub struct Limiter {
    /// The highest sample of the last time, or less if it was some time ago.
    loudest: f32,
}

impl Limiter {
    /// For the start.
    pub const fn new() -> Self {
        Self { loudest: 0.0 }
    }

    /// Changes the samples for the speakers that there are: 1, 2, 4, 6 or 8.
    pub fn apply(&mut self, frames: &mut [Frame], rate: u32, speakers: u16) {
        let quieter = self.loudest * (1.0 - frames.len() as f32 / (0.4 * rate as f32));
        // Not `max`, which is different for something that isn't a number.
        self.loudest = if 1.0 > quieter { 1.0 } else { quieter };
        match speakers {
            8 => self.limit::<8>(frames),
            6 => self.limit::<6>(frames),
            4 => self.limit::<4>(frames),
            2 => self.limit::<2>(frames),
            1 => self.limit::<1>(frames),
            _ => {}
        }
    }

    fn limit<const SPEAKERS: usize>(&mut self, frames: &mut [Frame]) {
        let mut loudest = self.loudest;
        for sample in frames.iter_mut().flat_map(|frame| &mut frame[..SPEAKERS]) {
            if sample.abs() > loudest {
                loudest = sample.abs();
            }
            *sample /= loudest;
        }
        self.loudest = loudest;
    }
}

impl Default for Limiter {
    fn default() -> Self {
        Self::new()
    }
}

/// How much sounds are muffled under water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// 0 for not at all, up to 2.
    pub intensity: f32,
    /// How much of each sample gets through at once. Belongs to `intensity`.
    pub alpha: f32,
}

impl Water {
    /// Not under water.
    pub const NONE: Self = Self {
        intensity: 0.0,
        alpha: 1.0,
    };

    /// For an intensity between 0 and 2.
    pub fn new(intensity: f32) -> Self {
        /// The logarithm of 12.
        const LN_12: f64 = 2.484_906_649_788_000_4;
        let alpha = if intensity == 0.0 {
            1.0
        } else {
            (f64::from(-intensity) * LN_12).exp() as f32
        };
        Self { intensity, alpha }
    }

    /// Gets closer to an intensity, by up to 4 per second.
    pub fn approach(self, target: f32, seconds: f64) -> Self {
        let Self { mut intensity, .. } = self;
        if intensity < target {
            intensity = (f64::from(intensity) + seconds * 4.0) as f32;
            intensity = if intensity < target {
                intensity
            } else {
                target
            };
        } else if intensity > target {
            intensity = (f64::from(intensity) - seconds * 4.0) as f32;
            intensity = if intensity > target {
                intensity
            } else {
                target
            };
        }
        Self::new(intensity)
    }
}

/// The filter for sounds under water.
#[derive(Debug)]
pub struct Muffler {
    /// The last frame that came out.
    last: Frame,
}

impl Muffler {
    /// For the start.
    pub const fn new() -> Self {
        Self { last: [0.0; 8] }
    }

    /// Changes the samples for all speakers.
    pub fn apply(&mut self, frames: &mut [Frame], water: Water) {
        if water.intensity == 0.0 {
            if let Some(last) = frames.last() {
                self.last = *last;
            }
            return;
        }
        let mut last = self.last;
        for frame in frames {
            for (last, sample) in last.iter_mut().zip(frame) {
                *last += water.alpha * (*sample - *last);
                *sample = *last;
            }
        }
        self.last = last;
    }
}

impl Default for Muffler {
    fn default() -> Self {
        Self::new()
    }
}

/// Space for samples in the way that the sound card wants them.
#[derive(Debug)]
pub enum Output<'a> {
    /// Numbers from -1 to 1.
    Float(&'a mut [f32]),
    /// 16 bits with a sign.
    Short(&'a mut [i16]),
    /// 8 bits without a sign, with silence in the middle.
    Byte(&'a mut [u8]),
}

/// Writes frames for 1, 2, 4, 6 or 8 speakers. For any other number, this writes nothing.
///
/// Samples that are too large become the largest there are. In C, that isn't so for those
/// that don't fit into 32 bits either.
pub fn convert(frames: &[Frame], speakers: u16, out: Output<'_>) {
    match (speakers, out) {
        (8, Output::Short(out)) => {
            // Faster than taking the frames apart.
            for (out, sample) in out.iter_mut().zip(frames.as_flattened()) {
                *out = short(*sample);
            }
        }
        (8, out) => convert_for::<8>(frames, out),
        (6, out) => convert_for::<6>(frames, out),
        (4, out) => convert_for::<4>(frames, out),
        (2, out) => convert_for::<2>(frames, out),
        // As numbers from -1 to 1, this is only the first speaker, and otherwise the average
        // of two, so it isn't equally loud (see `KNOWN_BUGS.md`).
        (1, Output::Float(out)) => write(frames, out, |frame| [frame[0]]),
        (1, Output::Short(out)) => write(frames, out, |frame| [short(average(frame))]),
        (1, Output::Byte(out)) => write(frames, out, |frame| [byte(average(frame))]),
        _ => {}
    }
}

fn convert_for<const SPEAKERS: usize>(frames: &[Frame], out: Output<'_>) {
    fn each<const SPEAKERS: usize, T>(
        convert: impl Fn(f32) -> T,
    ) -> impl Fn(&Frame) -> [T; SPEAKERS] {
        move |frame| core::array::from_fn(|i| convert(frame[i]))
    }
    match out {
        Output::Float(out) => write::<SPEAKERS, _>(frames, out, each(|sample| sample)),
        Output::Short(out) => write::<SPEAKERS, _>(frames, out, each(short)),
        Output::Byte(out) => write::<SPEAKERS, _>(frames, out, each(byte)),
    }
}

fn write<const SPEAKERS: usize, T: Copy>(
    frames: &[Frame],
    out: &mut [T],
    convert: impl Fn(&Frame) -> [T; SPEAKERS],
) {
    for (frame, out) in frames.iter().zip(out.chunks_exact_mut(SPEAKERS)) {
        out.copy_from_slice(&convert(frame));
    }
}

fn average(frame: &Frame) -> f32 {
    (frame[0] + frame[1]) * 0.5
}

/// Conversions cut off what is too large.
fn short(sample: f32) -> i16 {
    (sample * 32768.0) as i16
}

fn byte(sample: f32) -> u8 {
    (sample * 128.0) as i8 as u8 ^ 0x80
}

#[cfg(test)]
mod tests {
    use super::*;

    static SPACE: Fetched = [0.0; FETCH as usize * 2];

    fn voice() -> Voice {
        Voice {
            speed: 1.0,
            volume: [1.0; 8],
            audible: true,
            channels: 1,
            length: 10,
            loop_start: None,
        }
    }

    /// Plays a sound whose samples are their own numbers, starting with 1. Returns the
    /// first speaker's samples, the next position, and whether the sound is over.
    fn play(voice: Voice, position: f64) -> (Vec<f32>, f64, bool) {
        let mut frames = [[0.0; 8]; 16];
        let (position, over) = voice.play(
            &mut frames,
            2,
            position,
            &mut SPACE.clone(),
            |first, out| {
                assert!(first >= 0 && first as usize + out.len() <= 10);
                for (i, out) in out.iter_mut().enumerate() {
                    *out = (first as usize + i + 1) as f32;
                }
            },
        );
        (frames.map(|frame| frame[0]).to_vec(), position, over)
    }

    #[test]
    fn sounds_end_or_start_again() {
        let (samples, position, over) = play(voice(), 0.0);
        assert_eq!(samples[..11], [1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 0.]);
        assert_eq!((position, over), (16.0, true));

        let repeated = Voice {
            loop_start: Some(8),
            ..voice()
        };
        let (samples, position, over) = play(repeated, 5.0);
        assert_eq!(samples[..9], [6., 7., 8., 9., 10., 9., 10., 9., 10.]);
        assert_eq!((position, over), (9.0, false));
    }

    #[test]
    fn speed_is_between_samples() {
        let slow = Voice {
            speed: 0.5,
            ..voice()
        };
        assert_eq!(play(slow, 2.0).0[..4], [3.0, 3.5, 4.0, 4.5]);
    }

    /// Damaged sounds can have any speed. In C, some of these never return, and others
    /// write out of bounds.
    #[test]
    fn any_speed_returns() {
        for speed in [
            2500.0,
            1e5,
            1e300,
            f64::INFINITY,
            0.0,
            -1e-9,
            -1.0,
            -1e5,
            f64::NEG_INFINITY,
            f64::NAN,
        ] {
            for position in [0.0, 5.5, -3.0, 1e10, -1e300, f64::NAN] {
                for loop_start in [None, Some(0), Some(9)] {
                    let voice = Voice {
                        speed,
                        loop_start,
                        ..voice()
                    };
                    play(voice, position);
                }
            }
        }
    }

    #[test]
    fn loud_sounds_are_limited() {
        let mut limiter = Limiter::new();
        let mut frames = [[4.0; 8], [2.0; 8]];
        limiter.apply(&mut frames, 48000, 1);
        assert_eq!(
            frames.map(|frame| (frame[0], frame[1])),
            [(1.0, 4.0), (0.5, 2.0)]
        );
        // A while later, almost the same factor.
        let mut frames = [[1.0; 8]];
        limiter.apply(&mut frames, 48000, 2);
        assert!((0.25..0.26).contains(&frames[0][1]));
    }

    #[test]
    fn water_comes_slowly() {
        let water = Water::NONE.approach(2.0, 0.25);
        assert_eq!(water.intensity, 1.0);
        assert!((water.alpha - 1.0 / 12.0).abs() < 1e-6);
        assert_eq!(water.approach(0.0, 1.0), Water::NONE);

        let mut muffler = Muffler::new();
        let mut frames = [[1.0; 8]; 2];
        muffler.apply(
            &mut frames,
            Water {
                intensity: 1.0,
                alpha: 0.5,
            },
        );
        assert_eq!(frames, [[0.5; 8], [0.75; 8]]);
    }

    #[test]
    fn samples_are_cut_off() {
        let frames = [[0.5, -2.0, 1e30, f32::NAN, 1.0, 0.0, 0.0, 0.0]];
        let mut out = [1; 5];
        convert(&frames, 4, Output::Short(&mut out));
        assert_eq!(out, [16384, -32768, 32767, 0, 1]);
        let mut out = [1; 9];
        convert(&frames, 8, Output::Byte(&mut out));
        assert_eq!(out, [192, 0, 255, 128, 255, 128, 128, 128, 1]);
        convert(&frames, 1, Output::Byte(&mut out));
        assert_eq!(out[..2], [32, 0]);
        // Nothing for a number of speakers that no layout has.
        convert(&frames, 3, Output::Byte(&mut out));
        assert_eq!(out[..2], [32, 0]);
    }
}
