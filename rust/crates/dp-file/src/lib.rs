//! Files as the engine sees them: with a buffer, as parts of an archive, compressed, or already in
//! memory. What the operating system and zlib do is behind the traits [`Device`] and [`Inflater`].

#![no_std]
#![forbid(unsafe_code)]

pub mod zip;

/// How much is read at once if less is needed, and how much compressed data.
pub const BUFFER: usize = 2048;
/// From this size on, compressed data is put directly where it is needed. Data that isn't
/// compressed, only if it is larger.
const DIRECT: usize = BUFFER / 2;
/// The most that is written at once.
const WRITTEN_AT_ONCE: usize = 1 << 30;

/// Where a position counts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The start of the file.
    Start,
    /// Where it is now.
    Current,
    /// The end of the file.
    End,
}

/// What can go wrong without a result that tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The position before writing can't be set.
    SeekBeforeWriting,
    /// The compressed data can't be read again from its start.
    SeekToStart,
    /// The compressed data ends too early.
    End,
    /// The compressed data is damaged.
    Damaged,
}

/// An open file of the operating system.
pub trait Device {
    /// Goes to a position and returns it, counted from the start, or -1 if that isn't possible.
    fn seek(&mut self, offset: i64, from: From) -> i64;
    /// Fills a buffer. Returns less if the file ends, or -1 after an error.
    fn read(&mut self, out: &mut [u8]) -> i64;
    /// Writes everything, or returns -1.
    fn write(&mut self, data: &[u8]) -> i64;
    /// Tells the user.
    fn report(&mut self, problem: Problem);
}

/// How far [`Inflater::inflate`] came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// How much of the compressed data was used.
    pub used: usize,
    /// How much there is now.
    pub made: usize,
}

/// Something that decompresses data.
pub trait Inflater {
    /// Continues with more data. `None` if it is damaged, or if it needs more to go on.
    fn inflate(&mut self, input: &[u8], out: &mut [u8]) -> Option<Progress>;
    /// Starts again.
    fn reset(&mut self);
}

/// Compressed data in a file.
#[derive(Debug)]
pub struct Compressed<Z> {
    inflater: Z,
    /// How much compressed data there is.
    length: u64,
    /// How much of it was read.
    position: u64,
    input: [u8; BUFFER],
    /// What part of `input` is needed next.
    next: usize,
    filled: usize,
}

impl<Z: Inflater> Compressed<Z> {
    /// `length` is how much compressed data there is.
    pub fn new(inflater: Z, length: u64) -> Self {
        Self {
            inflater,
            length,
            position: 0,
            input: [0; BUFFER],
            next: 0,
            filled: 0,
        }
    }

    /// What decompresses the data.
    pub fn inflater(&mut self) -> &mut Z {
        &mut self.inflater
    }

    /// Reads more compressed data, which starts at `start`.
    fn fill(&mut self, device: &mut impl Device, start: i64) -> Option<()> {
        let left = self.length.saturating_sub(self.position);
        let count = left.min(BUFFER as u64) as usize;
        device.seek(start.wrapping_add_unsigned(self.position), From::Start);
        if device.read(&mut self.input[..count]) != count as i64 {
            device.report(Problem::End);
            return None;
        }
        (self.next, self.filled) = (0, count);
        self.position += count as u64;
        Some(())
    }

    fn inflate(&mut self, device: &mut impl Device, out: &mut [u8]) -> Option<usize> {
        let input = &self.input[self.next..self.filled];
        let progress = self.inflater.inflate(input, out);
        // After the end of the data, nothing happens anymore.
        let Some(Progress { used, made }) = progress.filter(|&x| x != Progress::default()) else {
            device.report(Problem::Damaged);
            return None;
        };
        self.next = (self.next + used).min(self.filled);
        Some(made.min(out.len()))
    }

    fn reset(&mut self) {
        (self.position, self.next, self.filled) = (0, 0, 0);
        self.inflater.reset();
    }
}

/// Where the contents are.
#[derive(Debug)]
pub enum Source<'a, C> {
    /// In the file, as they are.
    Plain,
    /// In the file, as [`Compressed`] data.
    Compressed(C),
    /// In memory.
    Memory(&'a [u8]),
}

/// The state of a file while it is read or written. The methods need the same device each time.
#[derive(Debug)]
pub struct Stream<'a, C> {
    source: Source<'a, C>,
    /// How long the contents are. Negative if nobody knows, as for a pipe.
    length: i64,
    /// Where the contents start in the file.
    start: i64,
    /// Where the end of the buffer is in the contents.
    position: i64,
    /// A byte that was put back.
    returned: Option<u8>,
    buffer: [u8; BUFFER],
    /// What part of `buffer` is needed next.
    next: usize,
    filled: usize,
}

impl<'a, C, Z> Stream<'a, C>
where
    C: core::ops::DerefMut<Target = Compressed<Z>>,
    Z: Inflater,
{
    /// A file with contents of this length that start somewhere in it.
    pub fn new(source: Source<'a, C>, start: i64, length: i64) -> Self {
        Self {
            source,
            length,
            start,
            position: 0,
            returned: None,
            buffer: [0; BUFFER],
            next: 0,
            filled: 0,
        }
    }

    /// Continues at the end, for a file that gets longer.
    pub fn append(&mut self) {
        self.position = self.length;
    }

    /// How long the contents are.
    pub fn len(&self) -> i64 {
        self.length
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// Where the next byte is.
    pub fn tell(&self) -> i64 {
        self.position - self.buffered()
    }

    /// How much is left in the buffer.
    fn buffered(&self) -> i64 {
        (self.filled - self.next) as i64
    }

    /// Forgets the buffer.
    pub fn purge(&mut self) {
        (self.next, self.filled) = (0, 0);
        self.returned = None;
    }

    /// Puts a byte back, which is the next one to read then. Returns whether that is possible.
    pub fn put_back(&mut self, byte: u8) -> bool {
        let possible = self.returned.is_none();
        self.returned = self.returned.or(Some(byte));
        possible
    }

    /// Copies from the buffer. Returns how much.
    fn take(&mut self, out: &mut [u8]) -> usize {
        let count = out.len().min(self.filled - self.next);
        out[..count].copy_from_slice(&self.buffer[self.next..][..count]);
        self.next += count;
        count
    }

    /// Reads up to so many bytes, and returns how many. If a byte was put back and more than one is
    /// read, the next ones replace it if they are in the buffer or in memory, as in C.
    pub fn read(&mut self, device: &mut impl Device, out: &mut [u8]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let mut done = 0;
        if let Some(byte) = self.returned.take() {
            out[0] = byte;
            done = 1;
        }
        let wanted = out.len() - done;
        if let Source::Memory(data) = self.source {
            let data = data.get(self.position as usize..).unwrap_or(&[]);
            let count = wanted.min(data.len());
            out[..count].copy_from_slice(&data[..count]);
            self.position += count as i64;
            return count;
        }
        if self.next < self.filled {
            done += self.take(&mut out[..wanted]);
            if done == out.len() {
                return done;
            }
        }
        let out = &mut out[done..];
        done + match self.source {
            Source::Compressed(_) => self.read_compressed(device, out),
            _ => self.read_plain(device, out),
        }
    }

    /// Reads once. The buffer must be empty.
    fn read_plain(&mut self, device: &mut impl Device, out: &mut [u8]) -> usize {
        let left = match self.length {
            ..0 => usize::MAX,
            length => usize::try_from(length - self.position).unwrap_or(0),
        };
        // Pipes have no position, so this can fail.
        device.seek(self.start.wrapping_add(self.position), From::Start);
        if out.len() > DIRECT {
            let count = left.min(out.len());
            let Ok(count @ 1..) = usize::try_from(device.read(&mut out[..count])) else {
                return 0;
            };
            self.position += count as i64;
            self.purge();
            return count;
        }
        let Ok(count @ 1..) = usize::try_from(device.read(&mut self.buffer[..left.min(BUFFER)]))
        else {
            return 0;
        };
        (self.next, self.filled) = (0, count.min(BUFFER));
        self.position += count as i64;
        self.take(out)
    }

    /// Reads until there is enough. The buffer must be empty.
    fn read_compressed(&mut self, device: &mut impl Device, out: &mut [u8]) -> usize {
        let mut done = 0;
        while done < out.len() {
            let Source::Compressed(data) = &mut self.source else {
                break;
            };
            if data.next == data.filled {
                if self.position == self.length {
                    break;
                }
                if data.fill(device, self.start).is_none() {
                    break;
                }
            }
            let out = &mut out[done..];
            if out.len() < DIRECT {
                let Some(count) = data.inflate(device, &mut self.buffer) else {
                    break;
                };
                (self.next, self.filled) = (0, count);
                self.position += count as i64;
                done += self.take(out);
            } else {
                let Some(count) = data.inflate(device, out) else {
                    break;
                };
                self.position += count as i64;
                self.purge();
                done += count;
            }
        }
        done
    }

    /// Goes to a position in the contents. Returns whether that is possible.
    pub fn seek(&mut self, device: &mut impl Device, offset: i64, from: From) -> bool {
        let base = match from {
            From::Start => 0,
            From::Current => self.tell(),
            From::End => self.length,
        };
        let Some(offset) = base.checked_add(offset) else {
            return false;
        };
        if !(0..=self.length).contains(&offset) {
            return false;
        }
        if let Source::Memory(_) = self.source {
            self.position = offset;
            return true;
        }
        let first = self.position - self.filled as i64;
        if (first..=self.position).contains(&offset) {
            self.next = (offset - first) as usize;
            return true;
        }
        self.purge();

        let Source::Compressed(data) = &mut self.source else {
            let possible = device.seek(self.start.wrapping_add(offset), From::Start) != -1;
            if possible {
                self.position = offset;
            }
            return possible;
        };
        if offset <= self.position {
            if device.seek(self.start, From::Start) == -1 {
                device.report(Problem::SeekToStart);
            }
            data.reset();
            self.position = 0;
        }
        // Everything before has to be decompressed.
        let mut unused = [0; 2 * BUFFER];
        while offset > self.tell() {
            let count = (offset - self.tell()).min(unused.len() as i64) as usize;
            if self.read(device, &mut unused[..count]) != count {
                return false;
            }
        }
        true
    }

    /// Writes at the current position. Returns how much was written.
    pub fn write(&mut self, device: &mut impl Device, data: &[u8]) -> usize {
        if let Source::Memory(_) = self.source {
            return 0;
        }
        if self.next != self.filled && device.seek(-self.buffered(), From::Current) == -1 {
            device.report(Problem::SeekBeforeWriting);
        }
        self.purge();
        let mut written = 0;
        for part in data.chunks(WRITTEN_AT_ONCE) {
            let count = usize::try_from(device.write(part)).unwrap_or(0);
            written += count;
            if count != part.len() {
                break;
            }
        }
        self.position = device.seek(0, From::Current);
        self.length = self.length.max(self.position);
        written
    }
}

#[cfg(test)]
mod tests;
