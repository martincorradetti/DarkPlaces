//! Writes videos to AVI files, with pictures and sound that aren't compressed.
//!
//! Derived from `cap_avi.c`. A file consists of chunks: a name of four letters, the size,
//! and the contents, which can be other chunks. A `RIFF` chunk has at most 1 GiB, and longer
//! videos have several of them. Each one ends with a list of the places of its pictures and
//! sounds, and the header says where these lists are (OpenDML). The first one also has the
//! index of older players.
//!
//! The sizes of chunks are only known at their end. If the file is something that can't go
//! back, such as a pipe, all sizes are written in advance, and there are no lists.

use std::io::SeekFrom;

/// How many `RIFF` chunks the header has space for.
const PARTS: usize = 640;
/// How large such a chunk can be.
const PART_SIZE: i64 = 1 << 30;
/// How many chunks can be open: `RIFF`, the header, a stream, and its description.
const DEPTH: usize = 4;
/// Numbers are collected before they are written.
const BUFFER: usize = 128;
/// The size of a chunk that isn't known yet.
const UNKNOWN: i64 = -1;
/// In the index: the picture doesn't depend on another one.
const KEY_FRAME: u32 = 0x10;

type Name = [u8; 4];

/// A line in the index: the name of a chunk, [`KEY_FRAME`], its place and its size.
pub type Entry = [u8; 16];

/// Where the video is written to.
pub trait Output {
    /// Writes to the current place. Returns false if nothing was written.
    fn write(&mut self, data: &[u8]) -> bool;
    /// Goes to another place. Returns whether that is possible.
    fn seek(&mut self, place: SeekFrom) -> bool;
    /// The current place.
    fn place(&mut self) -> i64;
    /// Something that the user may want to know.
    fn report(&mut self, report: Report<'_>);
}

/// See [`Output::report`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report<'a> {
    /// A chunk has another size than what was written in advance.
    WrongSize {
        /// What was written.
        written: i32,
        /// What it should be.
        actual: i32,
        /// The names of this chunk and of those that it is in, which come first.
        chunks: &'a [Name],
    },
    /// A `RIFF` chunk is complete.
    Part {
        /// Whether it is the first one.
        first: bool,
        /// How many frames there are so far.
        frames: i32,
    },
}

/// Memory for the index of one `RIFF` chunk.
pub trait Index {
    /// Adds a line at the end.
    fn push(&mut self, entry: Entry);
    /// All lines.
    fn entries(&self) -> &[Entry];
    /// Removes all lines.
    fn clear(&mut self);
}

/// What is known when the video starts.
#[derive(Clone, Copy, Debug)]
pub struct Header<'a> {
    /// Of the pictures.
    pub width: i32,
    /// Of the pictures.
    pub height: i32,
    /// Frames per second.
    pub rate: f64,
    /// The same as a fraction.
    pub rate_fraction: [i32; 2],
    /// The width of the picture divided by its height, as a fraction.
    pub aspect: [i32; 2],
    /// Samples per second, or 0 if there is no sound.
    pub sound_rate: i32,
    /// The program that writes the video.
    pub software: &'a [u8],
}

/// A chunk that isn't complete.
#[derive(Clone, Copy, Debug, Default)]
struct Chunk {
    /// Where its contents start.
    start: i64,
    /// The size that was written.
    size: i64,
}

/// One of the two kinds of data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// A picture, as [`convert_picture`] makes it.
    Pictures,
    /// Sound, as [`convert_sound`] makes it.
    Sound,
}

impl Stream {
    /// The name of its chunks.
    fn name(self) -> Name {
        match self {
            Self::Pictures => *b"00dc",
            Self::Sound => *b"01wb",
        }
    }
}

/// The part of the header that says where the lists of a stream are.
#[derive(Clone, Copy, Debug, Default)]
struct Lists {
    /// Where their number is, or 0 if there are none.
    count_place: i64,
    /// Where the places start.
    start: i64,
    count: usize,
}

/// A video that is being written.
#[derive(Debug)]
pub struct Recorder<O, I> {
    output: O,
    index: I,
    /// What isn't written yet, and how much that is.
    buffer: [u8; BUFFER],
    buffered: usize,
    /// How much was written, even if some of it failed.
    position: i64,
    /// Whether something couldn't be written.
    failed: bool,
    /// Whether it is possible to go back in the file.
    seekable: bool,
    chunks: [Chunk; DEPTH],
    names: [Name; DEPTH],
    /// How many chunks are open.
    depth: usize,
    pictures: Lists,
    sound: Lists,
    /// Where the number of frames of the first `RIFF` chunk is, until that is known.
    first_frames: i64,
    /// Where the number of all frames is, twice.
    all_frames: [i64; 2],
    /// Where the number of samples is, or 0 if there is no sound.
    samples: i64,
}

impl<O: Output, I: Index> Recorder<O, I> {
    /// Writes the start of a file, which has to be empty, as the index.
    pub fn start(mut output: O, index: I, header: &Header<'_>) -> Self {
        let seekable = output.seek(SeekFrom::Start(0));
        let mut video = Self {
            output,
            index,
            buffer: [0; BUFFER],
            buffered: 0,
            position: 0,
            failed: false,
            seekable,
            chunks: [Chunk::default(); DEPTH],
            names: [Name::default(); DEPTH],
            depth: 0,
            pictures: Lists::default(),
            sound: Lists::default(),
            first_frames: 0,
            all_frames: [0; 2],
            samples: 0,
        };
        video.write_header(header);
        video
    }

    /// Whether something couldn't be written so far.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Adds a picture, or a part of the sound. `frames` is how many frames there are so far.
    pub fn add(&mut self, stream: Stream, data: &[u8], frames: i32) {
        let size = data.len() as i64;
        if self.seekable {
            self.make_space(8 + size, frames);
            self.flush();
            let place = self.output.place().wrapping_sub(self.chunks[1].start);
            let mut entry = Entry::default();
            entry[..4].copy_from_slice(&stream.name());
            entry[4..8].copy_from_slice(&KEY_FRAME.to_le_bytes());
            entry[8..12].copy_from_slice(&(place as i32).to_le_bytes());
            entry[12..].copy_from_slice(&(size as i32).to_le_bytes());
            self.index.push(entry);
        } else {
            self.open(b"RIFF", Some(b"AVIX"), 12 + 8 + size);
            self.open(b"LIST", Some(b"movi"), 8 + size);
        }
        self.open(&stream.name(), None, size);
        self.put_all(data);
        self.close();
        if !self.seekable {
            self.close();
            self.close();
        }
    }

    /// Completes the file. `samples` is how long the sound is. Returns the output and the
    /// index, and whether something couldn't be written.
    pub fn finish(mut self, frames: i32, samples: i32) -> (O, I, bool) {
        if self.seekable {
            self.finish_part(true, frames);
            for place in self.all_frames {
                self.change(place, &frames.to_le_bytes());
            }
            if self.samples != 0 {
                self.change(self.samples, &samples.to_le_bytes());
            }
        }
        (self.output, self.index, self.failed)
    }

    fn write_header(&mut self, header: &Header<'_>) {
        let &Header { width, height, .. } = header;
        let software = header.software.len() as i64 + 1;
        let has_sound = header.sound_rate != 0;
        // Sizes include the names and sizes of the chunks inside.
        let info = 8 + software + (software & 1);
        let pictures = 12 + 52 + 8 + 40 + 8 + 68;
        let sound = 12 + 52 + 8 + 18;
        let streams = 12 + pictures + if has_sound { 12 + sound } else { 0 };
        let description = 8 + 56 + streams + 12 + (8 + 4);
        let size = |known| if self.seekable { UNKNOWN } else { known };
        let (all, description, pictures, sound) = (
            size(12 + description + 12 + info + 12),
            size(description),
            size(pictures),
            size(sound),
        );
        let picture_size = picture_size(width, height) as i32;

        self.open(b"RIFF", Some(b"AVI "), all);
        self.open(b"LIST", Some(b"hdrl"), description);
        self.open(b"avih", None, 56);
        // Microseconds for each frame, bytes per second, and the alignment.
        self.put_numbers(&[(1_000_000.0 / header.rate) as i32, 0, 0]);
        // There is an index, both streams alternate, and the kinds of chunks are right.
        self.put_number(0x910);
        self.first_frames = self.current();
        self.put_numbers(&[0, 0, 1 + i32::from(has_sound), 0, width, height]);
        self.put_numbers(&[0; 4]);
        self.close();

        self.open(b"LIST", Some(b"strl"), pictures);
        self.open(b"strh", Some(b"vids"), 52);
        self.put(b"I420");
        self.put_numbers(&[0, 0, 0]);
        let [frames, seconds] = header.rate_fraction;
        self.put_numbers(&[seconds, frames, 0]);
        self.all_frames[0] = self.current();
        self.put_numbers(&[-1, picture_size, 0, 0]);
        self.put_shorts(&[0, 0, width, height]);
        self.close();
        // As a bitmap for Windows.
        self.open(b"strf", None, 40);
        self.put_numbers(&[40, width, height]);
        self.put_shorts(&[3, 12]); // planes, and bits for each pixel
        self.put(b"I420");
        self.put_numbers(&[picture_size, 0, 0, 0, 0]);
        self.close();
        if self.seekable {
            self.pictures = self.put_lists(Stream::Pictures);
        }
        self.open(b"vprp", None, 68);
        self.put_numbers(&[0, 0, header.rate as i32, width, height]);
        let [horizontal, vertical] = header.aspect;
        self.put_number(horizontal.wrapping_shl(16) | vertical);
        self.put_numbers(&[width, height, 1]);
        // The whole picture is compressed, and valid.
        self.put_numbers(&[width, height, width, height, 0, 0, 0, 0]);
        self.close();
        self.close();

        if has_sound {
            let rate = header.sound_rate;
            self.open(b"LIST", Some(b"strl"), sound);
            self.open(b"strh", Some(b"auds"), 52);
            self.put_numbers(&[1, 0, 0, 0]);
            self.put_numbers(&[1, rate, 0]);
            self.samples = self.current();
            // Half a second fits in the suggested buffer.
            self.put_numbers(&[-1, rate.wrapping_mul(2), 0, 4]);
            self.put_numbers(&[0, 0]);
            self.close();
            // 16 bits, stereo.
            self.open(b"strf", None, 18);
            self.put_shorts(&[1, 2]);
            self.put_numbers(&[rate, rate.wrapping_mul(4)]);
            self.put_shorts(&[4, 16, 0]);
            self.close();
            if self.seekable {
                self.sound = self.put_lists(Stream::Sound);
            }
            self.close();
        }

        self.open(b"LIST", Some(b"odml"), 8 + 4);
        self.open(b"dmlh", None, 4);
        self.all_frames[1] = self.current();
        self.put_number(-1);
        self.close();
        self.close();
        self.close();

        self.open(b"LIST", Some(b"INFO"), info);
        self.open(b"ISFT", None, software);
        self.put(header.software);
        self.put(&[0]);
        self.close();
        self.close();

        self.open(
            b"LIST",
            Some(b"movi"),
            if self.seekable { UNKNOWN } else { 0 },
        );
        self.flush();
        if !self.seekable {
            // Everything else has chunks of its own.
            self.close();
            self.close();
        }
    }

    /// Writes the space for the places of a stream's lists.
    fn put_lists(&mut self, stream: Stream) -> Lists {
        self.open(b"indx", None, UNKNOWN);
        self.put_shorts(&[4, 0]);
        let count_place = self.current();
        self.put_number(0);
        self.put(&stream.name());
        self.put_numbers(&[0; 3]);
        let start = self.current();
        for _ in 0..PARTS {
            self.put(&[0; 16]);
        }
        self.close();
        Lists {
            count_place,
            start,
            count: 0,
        }
    }

    /// Starts another `RIFF` chunk if this one would become too large.
    fn make_space(&mut self, size: i64, frames: i32) {
        let used = self.current() - self.chunks[0].start;
        // This is more than the lists need.
        let index = self.index.entries().as_flattened().len() as i64;
        if 8 + used + size + index + 8 + index + 64 > PART_SIZE {
            self.finish_part(false, frames);
            self.open(b"RIFF", Some(b"AVIX"), UNKNOWN);
            self.open(b"LIST", Some(b"movi"), UNKNOWN);
        }
    }

    /// Completes a `RIFF` chunk.
    fn finish_part(&mut self, last: bool, frames: i32) {
        let start = self.chunks[1].start;
        self.close();
        self.pictures = self.put_list(b"ix00", Stream::Pictures, self.pictures, start);
        self.sound = self.put_list(b"ix01", Stream::Sound, self.sound, start);
        let is_first = self.first_frames != 0;
        if last && is_first {
            let size = self.index.entries().as_flattened().len() as i64;
            self.open(b"idx1", None, size);
            self.flush();
            let index = self.index.entries().as_flattened();
            self.failed |= !self.output.write(index);
            self.position += size;
            self.close();
        }
        self.index.clear();
        while self.depth > 0 {
            self.close();
        }
        self.flush();
        self.output.report(Report::Part {
            first: is_first,
            frames,
        });
        if is_first {
            self.change(self.first_frames, &frames.to_le_bytes());
            self.output.seek(SeekFrom::End(0));
            self.first_frames = 0;
        }
    }

    /// Writes the list of a stream's chunks in this part, and where it is to the header.
    /// `start` is what their places are relative to.
    fn put_list(&mut self, name: &Name, stream: Stream, mut lists: Lists, start: i64) -> Lists {
        if lists.count_place == 0 || lists.count >= PARTS {
            return lists;
        }
        let place = self.current();
        let is_wanted = |entry: &&Entry| entry[..4] == stream.name();
        let count = self.index.entries().iter().filter(is_wanted).count();
        self.open(name, None, 24 + 8 * count as i64);
        self.put_shorts(&[2, 0x100]);
        self.put_number(count as i32);
        self.put(&stream.name());
        self.put(&start.to_le_bytes());
        self.put_number(0);
        for i in 0..self.index.entries().len() {
            let entry = self.index.entries()[i];
            if !is_wanted(&&entry) {
                continue;
            }
            let [.., a, b, c, d, e, f, g, h] = entry;
            // Without the name and size of the chunk.
            self.put_number(i32::from_le_bytes([a, b, c, d]).wrapping_add(8));
            // The highest bit is for pictures that depend on others.
            self.put_number(i32::from_le_bytes([e, f, g, h]) & i32::MAX);
        }
        self.flush();
        self.close();

        let size = self.current() - place;
        let mut entry = Entry::default();
        entry[..8].copy_from_slice(&place.to_le_bytes());
        entry[8..12].copy_from_slice(&(size as i32).to_le_bytes());
        entry[12..].copy_from_slice(&(count as i32).to_le_bytes());
        self.change(lists.start + 16 * lists.count as i64, &entry);
        let count = lists.count as i32 + 1;
        if self.change(lists.count_place, &count.to_le_bytes()) {
            lists.count += 1;
        }
        self.output.seek(SeekFrom::End(0));
        lists
    }

    /// Starts a chunk. If it consists of others, `kind` is what they are for. `size` doesn't
    /// include that.
    fn open(&mut self, name: &Name, kind: Option<&Name>, size: i64) {
        let size = if kind.is_some() && size >= 0 {
            size + 4
        } else {
            size
        };
        self.put(name);
        self.put_number(size as i32);
        let start = self.current();
        self.chunks[self.depth] = Chunk { start, size };
        self.names[self.depth] = *name;
        self.depth += 1;
        if let Some(kind) = kind {
            self.put(kind);
        }
    }

    /// Ends the last chunk that was opened.
    fn close(&mut self) {
        let end = self.current();
        self.depth -= 1;
        let Chunk { start, size } = self.chunks[self.depth];
        let actual = (end - start) as i32;
        if i64::from(actual) != size {
            if size != UNKNOWN {
                self.output.report(Report::WrongSize {
                    written: size as i32,
                    actual,
                    chunks: &self.names[..=self.depth],
                });
            }
            let back = actual.wrapping_add(4).wrapping_neg();
            if self.output.seek(SeekFrom::End(back.into())) {
                self.output.write(&actual.to_le_bytes());
            }
            self.output.seek(SeekFrom::End(0));
        }
        if end & 1 != 0 {
            self.put_all(&[0]);
        }
    }

    /// Changes something that was written before. Then the place in the file is behind it.
    /// Returns whether there is such a place.
    fn change(&mut self, place: i64, data: &[u8]) -> bool {
        let found = self.output.seek(SeekFrom::Start(place as u64));
        if found {
            self.failed |= !self.output.write(data);
        }
        found
    }

    /// The current place, if everything could be written.
    fn current(&mut self) -> i64 {
        self.flush();
        self.position
    }

    fn put_number(&mut self, number: i32) {
        self.put(&number.to_le_bytes());
    }

    fn put_numbers(&mut self, numbers: &[i32]) {
        for &number in numbers {
            self.put_number(number);
        }
    }

    /// The same with 16 bits.
    fn put_shorts(&mut self, numbers: &[i32]) {
        for &number in numbers {
            self.put(&(number as u16).to_le_bytes());
        }
    }

    /// Writes something small.
    fn put(&mut self, data: &[u8]) {
        for part in data.chunks(BUFFER) {
            if self.buffered + part.len() > BUFFER {
                self.flush();
            }
            self.buffer[self.buffered..][..part.len()].copy_from_slice(part);
            self.buffered += part.len();
        }
    }

    /// Writes something large.
    fn put_all(&mut self, data: &[u8]) {
        self.flush();
        self.failed |= !self.output.write(data);
        self.position += data.len() as i64;
    }

    /// Writes what is in the buffer.
    fn flush(&mut self) {
        if self.buffered > 0 {
            self.failed |= !self.output.write(&self.buffer[..self.buffered]);
            self.position += self.buffered as i64;
            self.buffered = 0;
        }
    }
}

/// How many bytes a picture has in the file.
pub fn picture_size(width: i32, height: i32) -> usize {
    let [width, height] = [width, height].map(|size| usize::try_from(size).unwrap_or(0));
    width * height + (width / 2) * (height / 2) * 2
}

/// How colors become brightness (Y) and two differences of colors (U and V).
#[derive(Clone, Copy, Debug)]
pub struct Conversion<'a> {
    /// What red, green and blue add to each of the three.
    pub scale: &'a [[[i16; 256]; 3]; 3],
    /// The values in the file for the sums, which are at most 255.
    pub range: &'a [[u8; 256]; 3],
}

impl Conversion<'_> {
    /// One of the three values for a color. `middle` is the sum for gray.
    fn value(&self, which: usize, [blue, green, red]: [u8; 3], middle: i16) -> u8 {
        let [reds, greens, blues] = &self.scale[which];
        let sum = reds[usize::from(red)]
            .wrapping_add(greens[usize::from(green)])
            .wrapping_add(blues[usize::from(blue)])
            .wrapping_add(middle);
        self.range[which][usize::from(sum as u8)]
    }
}

/// Space for one of the three parts of a picture, which can be larger than the picture.
#[derive(Debug)]
pub struct Plane<'a> {
    /// The values, one row after the other.
    pub data: &'a mut [u8],
    /// How many there are in a row.
    pub row: usize,
}

/// Converts a picture from BGRA, with the lowest row first, to I420: the brightness of all
/// pixels, and then each difference of colors with half the width and height. An odd row or
/// column has none. `out` needs the space of [`picture_size`].
pub fn convert_picture(conversion: Conversion<'_>, width: usize, picture: &[u8], out: &mut [u8]) {
    if width == 0 {
        return;
    }
    let height = picture.len() / (4 * width);
    let half = width / 2;
    let (brightness, colors) = out.split_at_mut(width * height);
    let (u, v) = colors.split_at_mut(half * (height / 2));
    let planes = [(brightness, width), (u, half), (v, half)];
    let planes = planes.map(|(data, row)| Plane { data, row });
    convert_planes(conversion, width, picture, planes);
}

/// As [`convert_picture`], but stores the three parts separately.
pub fn convert_planes(
    conversion: Conversion<'_>,
    width: usize,
    picture: &[u8],
    [brightness, u, v]: [Plane<'_>; 3],
) {
    if width == 0 {
        return;
    }
    let row_size = 4 * width;
    let rows = picture.rchunks_exact(row_size);
    for (row, out) in rows.zip(brightness.data.chunks_exact_mut(brightness.row)) {
        for (pixel, out) in row.chunks_exact(4).zip(out) {
            *out = conversion.value(0, [pixel[0], pixel[1], pixel[2]], 0);
        }
    }

    if width == 1 {
        return;
    }
    let rows = picture.rchunks_exact(2 * row_size);
    let colors = (u.data.chunks_exact_mut(u.row)).zip(v.data.chunks_exact_mut(v.row));
    for (rows, (u, v)) in rows.zip(colors) {
        let (a, b) = rows.split_at(row_size);
        // Two pixels of each row.
        let blocks = a.chunks_exact(8).zip(b.chunks_exact(8));
        for (((a, b), u), v) in blocks.zip(u).zip(v) {
            let average = [0, 1, 2].map(|i| {
                let sum =
                    u16::from(a[i]) + u16::from(a[i + 4]) + u16::from(b[i]) + u16::from(b[i + 4]);
                (sum >> 2) as u8
            });
            *u = conversion.value(1, average, 128);
            *v = conversion.value(2, average, 128);
        }
    }
}

/// Converts the first two channels of the sound to 16 bits. Returns the part of `out` that is
/// used. What doesn't fit is left out.
pub fn convert_sound<'a>(frames: &[[f32; 8]], out: &'a mut [[[u8; 2]; 2]]) -> &'a [u8] {
    let count = frames.len().min(out.len());
    let out = &mut out[..count];
    for (frame, out) in frames.iter().zip(&mut *out) {
        for (sample, out) in frame.iter().zip(out) {
            // The conversion keeps it from -32768 to 32767.
            *out = ((sample * 32768.0) as i16).to_le_bytes();
        }
    }
    out.as_flattened().as_flattened()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file in memory. A pipe can't go back.
    #[derive(Default)]
    struct File {
        data: Vec<u8>,
        place: usize,
        is_pipe: bool,
        reports: usize,
    }

    impl Output for File {
        fn write(&mut self, data: &[u8]) -> bool {
            let end = self.place + data.len();
            self.data.resize(self.data.len().max(end), 0);
            self.data[self.place..end].copy_from_slice(data);
            self.place = end;
            !data.is_empty()
        }

        fn seek(&mut self, place: SeekFrom) -> bool {
            if self.is_pipe {
                return false;
            }
            self.place = match place {
                SeekFrom::Start(place) => place as usize,
                SeekFrom::End(place) => (self.data.len() as i64 + place) as usize,
                SeekFrom::Current(_) => unreachable!(),
            };
            true
        }

        fn place(&mut self) -> i64 {
            self.place as i64
        }

        fn report(&mut self, report: Report<'_>) {
            self.reports += usize::from(matches!(report, Report::WrongSize { .. }));
        }
    }

    impl Index for Vec<Entry> {
        fn push(&mut self, entry: Entry) {
            self.push(entry);
        }

        fn entries(&self) -> &[Entry] {
            self
        }

        fn clear(&mut self) {
            self.clear();
        }
    }

    fn header(sound_rate: i32) -> Header<'static> {
        Header {
            width: 4,
            height: 2,
            rate: 25.0,
            rate_fraction: [25, 1],
            aspect: [4, 3],
            sound_rate,
            software: b"test",
        }
    }

    fn number(data: &[u8], place: usize) -> usize {
        u32::from_le_bytes(data[place..place + 4].try_into().unwrap()) as usize
    }

    /// The names of all chunks, and those inside of others in brackets.
    fn chunks(mut data: &[u8]) -> String {
        let mut text = String::new();
        while !data.is_empty() {
            let (name, size) = (&data[..4], number(data, 4));
            let contents = &data[8..8 + size];
            text += str::from_utf8(name).unwrap();
            if matches!(name, b"RIFF" | b"LIST") {
                let kind = str::from_utf8(&contents[..4]).unwrap();
                text += &format!(" {kind} ({})", chunks(&contents[4..]));
            }
            data = &data[8 + size + size % 2..];
            text += if data.is_empty() { "" } else { ", " };
        }
        text
    }

    #[test]
    fn a_file_has_an_index() {
        let mut video = Recorder::start(File::default(), Vec::new(), &header(8000));
        video.add(Stream::Sound, &[1, 2, 3, 4], 0);
        video.add(Stream::Pictures, &[5; 12], 1);
        let (file, index, failed) = video.finish(2, 1);
        assert!(!failed && index.is_empty() && file.reports == 0);
        assert_eq!(
            chunks(&file.data),
            "RIFF AVI  (LIST hdrl (avih, LIST strl (strh, strf, indx, vprp), \
             LIST strl (strh, strf, indx), LIST odml (dmlh)), LIST INFO (ISFT), \
             LIST movi (01wb, 00dc), ix00, ix01, idx1)"
        );
        assert_eq!(number(&file.data, 48), 2);
        let movie = file.data.windows(4).position(|name| name == b"movi");
        let list = file.data.windows(4).rposition(|name| name == b"ix00");
        let (movie, list) = (movie.unwrap(), list.unwrap());
        // The second chunk is behind the kind of the list and 12 bytes.
        let place = movie + number(&file.data, list + 32);
        assert_eq!(file.data[place - 8..][..4], *b"00dc");
        assert_eq!(file.data[place..][..12], [5; 12]);
    }

    #[test]
    fn a_pipe_has_the_right_sizes_at_once() {
        for sound_rate in [0, 44100] {
            let pipe = File {
                is_pipe: true,
                ..File::default()
            };
            let mut video = Recorder::start(pipe, Vec::new(), &header(sound_rate));
            video.add(Stream::Pictures, &[5; 12], 1);
            let (file, _, failed) = video.finish(1, 0);
            assert!(!failed && file.reports == 0);
            let text = chunks(&file.data);
            assert!(text.ends_with("LIST movi ()), RIFF AVIX (LIST movi (00dc))"));
            assert_eq!(text.matches("strh").count(), 1 + (sound_rate != 0) as usize);
        }
    }

    #[test]
    fn pictures_are_turned_and_reduced() {
        let mut scale = [[[0; 256]; 3]; 3];
        for i in 0..256 {
            scale[0][0][i] = i as i16;
            scale[1][1][i] = i as i16 / 2;
            scale[2][2][i] = -(i as i16) / 2;
        }
        let range = [[0; 256]; 3].map(|_| core::array::from_fn(|i| i as u8));
        let conversion = Conversion {
            scale: &scale,
            range: &range,
        };
        // The lowest row has no color, and the column on the right isn't used for it.
        let picture: Vec<u8> = (0..9).flat_map(|i| [i * 8, i * 16, i, 0]).collect();
        let mut out = [0; 11];
        assert_eq!(picture_size(3, 3), out.len());
        convert_picture(conversion, 3, &picture, &mut out);
        assert_eq!(out, [6, 7, 8, 3, 4, 5, 0, 1, 2, 128 + 40, 128 - 20]);
        convert_picture(conversion, 0, &[], &mut []);
        convert_picture(conversion, 1, &picture[..8], &mut out);
    }

    #[test]
    fn sound_has_limits() {
        let mut out = [[[0; 2]; 2]; 3];
        let mut frames = [[0.5; 8]; 2];
        frames.as_flattened_mut()[..2].copy_from_slice(&[1.0, -2.0]);
        frames[1][..2].copy_from_slice(&[0.25, -0.00001]);
        assert_eq!(
            convert_sound(&frames, &mut out),
            [0xff, 0x7f, 0, 0x80, 0, 0x20, 0, 0]
        );
        assert_eq!(convert_sound(&[[0.0; 8]; 9], &mut out).len(), 12);
    }
}
