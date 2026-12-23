//! Reading WAV files.
//!
//! These often come from servers, so nothing in them can be trusted. Whatever a file
//! refers to beyond its end counts as zero.

/// A file that can be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wave<'a> {
    /// Samples per second, for each channel.
    pub rate: u32,
    /// Bytes per sample. Only 1 and 2 give a useful result.
    pub width: u16,
    /// 1 or 2.
    pub channels: u16,
    /// Where to go on after the end, in samples per channel. The same as `length` if the
    /// sound isn't repeated.
    pub loop_start: u32,
    /// The length, in samples per channel.
    pub length: u32,
    /// The samples, as they are in the file.
    data: &'a [u8],
}

/// Something that is wrong with a file. It may still be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// It doesn't start with a complete `RIFF` chunk.
    NoRiff,
    /// There is no `fmt ` chunk.
    NoFormat,
    /// The samples are compressed, or not whole numbers.
    NotPcm,
    /// There is no `data` chunk.
    NoData,
    /// The part to repeat ends after the sound does.
    LoopTooLong,
}

/// Why a file can't be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Neither mono nor stereo, but this many channels.
    Channels(i32),
    /// The size of the samples is impossible, or there are fewer than there should be.
    Damaged,
}

/// Whether the start of a file says that it is a WAV file.
pub fn is_wave(file: &[u8]) -> bool {
    file.starts_with(b"RIFF") && file.get(8..12) == Some(b"WAVE")
}

/// Reads a file for which [`is_wave`] is true.
pub fn read(file: &[u8]) -> (Result<Wave<'_>, Refusal>, Option<Problem>) {
    let (header, problem) = Header::read(file);
    (header.wave(file), problem)
}

/// The numbers in a file. Those that weren't found are 0.
#[derive(Default)]
struct Header {
    rate: i32,
    /// Bytes per sample.
    width: i32,
    channels: i32,
    /// Negative if there is none.
    loop_start: i32,
    /// The length, or `None` if it can't be calculated.
    samples: Option<i32>,
    /// Where the samples are in the file.
    offset: usize,
}

impl Header {
    fn read(file: &[u8]) -> (Self, Option<Problem>) {
        let mut header = Self {
            samples: Some(0),
            ..Self::default()
        };
        let problem = header.fill(file).err();
        (header, problem)
    }

    fn fill(&mut self, file: &[u8]) -> Result<(), Problem> {
        if Chunks::new(file, 0)
            .find(|chunk| &chunk.name == b"RIFF")
            .is_none()
        {
            return Err(Problem::NoRiff);
        }
        // What the first chunk says about its length doesn't matter, only that it fits.
        let find = |name| Chunks::new(file, 12).find(|chunk| &chunk.name == name);

        let format = find(b"fmt ").ok_or(Problem::NoFormat)?.start;
        if short(file, format) != 1 {
            return Err(Problem::NotPcm);
        }
        self.channels = short(file, format + 2).into();
        self.rate = long(file, format + 4);
        self.width = i32::from(short(file, format + 14)) / 8;

        // The end of the part to repeat, if there is a mark for it.
        let mut marked = Some(0);
        let mut chunks = Chunks::new(file, 12);
        self.loop_start = match chunks.find(|chunk| &chunk.name == b"cue ") {
            None => -1,
            Some(cue) => {
                let start = long(file, cue.start + 24);
                // Not a proper way to read this, but it works with what Cool Edit writes.
                if let Some(list) = chunks.find(|chunk| &chunk.name == b"LIST") {
                    if bytes(file, list.start + 20) == *b"mark" {
                        marked = start.checked_add(long(file, list.start + 16));
                    }
                }
                start
            }
        };
        // Only used if there is no data. The file is refused if this is too long for it.
        self.samples = marked;

        let data = find(b"data").ok_or(Problem::NoData)?;
        self.offset = data.start;
        self.samples = data
            .length
            .checked_div(self.width)
            .and_then(|samples| samples.checked_div(self.channels));
        if marked != Some(0) {
            // A mark that is too far away for 32 bits makes this `None`.
            if self
                .samples
                .zip(marked)
                .is_some_and(|(all, marked)| all < marked)
            {
                return Err(Problem::LoopTooLong);
            }
            self.samples = self.samples.and(marked);
        }
        Ok(())
    }

    fn wave(self, file: &[u8]) -> Result<Wave<'_>, Refusal> {
        let samples = self.samples.ok_or(Refusal::Damaged)?;
        if !(1..=2).contains(&self.channels) {
            return Err(Refusal::Channels(self.channels));
        }
        let (width, channels) = (self.width as u16, self.channels as u16);
        // The mixer reads at least one byte for each sample.
        if width == 0 && samples != 0 {
            return Err(Refusal::Damaged);
        }
        // The first factor can be negative, and the product more than 32 bits.
        let size = i64::from(samples) * i64::from(width) * i64::from(channels);
        let data = usize::try_from(size)
            .ok()
            .and_then(|size| file.get(self.offset..)?.get(..size))
            .ok_or(Refusal::Damaged)?;
        // Also if the samples have no size.
        let length = u32::try_from(samples).map_err(|_| Refusal::Damaged)?;
        Ok(Wave {
            rate: self.rate as u32,
            width,
            channels,
            loop_start: u32::try_from(self.loop_start).map_or(length, |start| start.min(length)),
            length,
            data,
        })
    }
}

impl Wave<'_> {
    /// How much space [`Self::convert`] needs, in bytes.
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// Writes the samples in the way that the mixer reads them: numbers of 2 bytes in the
    /// order of this machine, and otherwise each byte with a sign.
    ///
    /// That is wrong for samples of 3 or 4 bytes, which become noise (see
    /// `KNOWN_BUGS.md`).
    pub fn convert(&self, out: &mut [u8]) {
        if self.width == 2 {
            for (out, sample) in out.chunks_exact_mut(2).zip(self.data.chunks_exact(2)) {
                out.copy_from_slice(&i16::from_le_bytes([sample[0], sample[1]]).to_ne_bytes());
            }
        } else {
            for (out, byte) in out.iter_mut().zip(self.data) {
                *out = byte ^ 0x80;
            }
        }
    }
}

/// A part of a file.
struct Chunk {
    name: [u8; 4],
    /// Where its contents start.
    start: usize,
    /// The length of the contents, never negative.
    length: i32,
}

/// The chunks of a file, one after the other. Ends at the first one that isn't complete.
struct Chunks<'a> {
    file: &'a [u8],
    next: usize,
}

impl<'a> Chunks<'a> {
    fn new(file: &'a [u8], next: usize) -> Self {
        Self { file, next }
    }
}

impl Iterator for Chunks<'_> {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        let header = self.file.get(self.next..)?.first_chunk::<8>()?;
        let start = self.next + 8;
        let length = long(header, 4);
        let size = usize::try_from(length).ok()?;
        if size > self.file.len() - start {
            return None;
        }
        // They begin at even places.
        self.next = start + size.next_multiple_of(2);
        Some(Chunk {
            name: bytes(header, 0),
            start,
            length,
        })
    }
}

/// The bytes at a place in a file, with zeros after its end.
fn bytes<const N: usize>(file: &[u8], place: usize) -> [u8; N] {
    let mut found = [0; N];
    let rest = file.get(place..).unwrap_or_default();
    for (to, from) in found.iter_mut().zip(rest) {
        *to = *from;
    }
    found
}

fn short(file: &[u8], place: usize) -> i16 {
    i16::from_le_bytes(bytes(file, place))
}

fn long(file: &[u8], place: usize) -> i32 {
    i32::from_le_bytes(bytes(file, place))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(name: &[u8; 4], contents: &[u8]) -> Vec<u8> {
        let length = contents.len() as u32;
        let mut chunk = [name, &length.to_le_bytes(), contents].concat();
        chunk.resize(chunk.len().next_multiple_of(2), 0);
        chunk
    }

    fn format(channels: u16, bits: u16) -> Vec<u8> {
        let mut contents = vec![1, 0];
        contents.extend(channels.to_le_bytes());
        contents.extend(11025_u32.to_le_bytes());
        contents.extend([0; 6]);
        contents.extend(bits.to_le_bytes());
        chunk(b"fmt ", &contents)
    }

    fn file(chunks: &[Vec<u8>]) -> Vec<u8> {
        let contents = [&b"WAVE"[..], &chunks.concat()].concat();
        chunk(b"RIFF", &contents)
    }

    fn cue(start: u32) -> Vec<u8> {
        chunk(b"cue ", &[&[0; 24][..], &start.to_le_bytes()].concat())
    }

    fn mark(length: u32) -> Vec<u8> {
        chunk(
            b"LIST",
            &[&[0; 16][..], &length.to_le_bytes(), b"mark"].concat(),
        )
    }

    #[test]
    fn samples_are_converted() {
        let file = file(&[format(1, 8), chunk(b"data", &[0x80, 0xff, 0x00])]);
        let (wave, problem) = read(&file);
        let wave = wave.unwrap();
        assert_eq!((wave.rate, wave.width, wave.channels), (11025, 1, 1));
        assert_eq!((wave.length, wave.loop_start, problem), (3, 3, None));
        let mut out = [1; 3];
        wave.convert(&mut out);
        assert_eq!(out, [0, 127, 128]);
    }

    #[test]
    fn marks_give_the_part_to_repeat() {
        let data = chunk(b"data", &[0; 40]);
        let marked = |start, length| {
            let file = file(&[format(1, 16), cue(start), mark(length), data.clone()]);
            let (wave, problem) = read(&file);
            wave.map(|wave| (wave.loop_start, wave.length, problem))
        };
        assert_eq!(marked(5, 10), Ok((5, 15, None)));
        assert_eq!(marked(5, 16), Ok((5, 20, Some(Problem::LoopTooLong))));
        assert_eq!(marked(5, u32::MAX - 8), Err(Refusal::Damaged));
    }

    #[test]
    fn damaged_files_are_refused() {
        let data = chunk(b"data", &[0; 40]);
        // Samples without a size or with a negative one, and no channels.
        for (channels, bits, refusal) in [
            (1, 0, Refusal::Damaged),
            (1, 0xff00, Refusal::Damaged),
            (0, 16, Refusal::Damaged),
            (3, 16, Refusal::Channels(3)),
        ] {
            let file = file(&[format(channels, bits), data.clone()]);
            assert_eq!(read(&file), (Err(refusal), None));
        }
        // More samples than there is file, because of a mark and no data.
        let file = file(&[format(1, 16), cue(0), mark(1000)]);
        assert_eq!(read(&file), (Err(Refusal::Damaged), Some(Problem::NoData)));
        let file = self::file(&[format(1, 0), cue(0), mark(1000)]);
        assert_eq!(read(&file), (Err(Refusal::Damaged), Some(Problem::NoData)));
    }

    #[test]
    fn cut_off_files_end_early() {
        let whole = file(&[format(2, 16), cue(1), mark(3), chunk(b"data", &[0; 40])]);
        for length in 0..whole.len() {
            // The first chunk isn't complete either.
            let (wave, problem) = read(&whole[..length]);
            assert_eq!(
                (wave, problem),
                (Err(Refusal::Channels(0)), Some(Problem::NoRiff))
            );
            // Or it is, and the ones in it aren't.
            let mut part = whole[..length].to_vec();
            if let Some(size) = part.get_mut(4..8) {
                size.fill(0);
                assert!(read(&part).1.is_some());
            }
        }
    }
}
