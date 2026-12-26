extern crate std;

use std::boxed::Box;
use std::vec::Vec;
use std::{format, vec};

use super::*;

/// A file in memory.
#[derive(Default)]
struct Disk {
    data: Vec<u8>,
    position: usize,
    /// As a pipe, which has no position.
    is_pipe: bool,
    /// How many of the next writes fail.
    broken: usize,
    reads: Vec<usize>,
    problems: Vec<Problem>,
}

impl Disk {
    fn new(data: &[u8]) -> Self {
        Self {
            data: data.to_vec(),
            ..Self::default()
        }
    }
}

impl Device for Disk {
    fn seek(&mut self, offset: i64, from: From) -> i64 {
        let base = match from {
            From::Start => 0,
            From::Current => self.position,
            From::End => self.data.len(),
        };
        let place = base as i64 + offset;
        if place < 0 || self.is_pipe {
            return -1;
        }
        self.position = place as usize;
        place
    }

    fn read(&mut self, out: &mut [u8]) -> i64 {
        self.reads.push(out.len());
        let data = self.data.get(self.position..).unwrap_or(&[]);
        let count = data.len().min(out.len());
        out[..count].copy_from_slice(&data[..count]);
        self.position += count;
        count as i64
    }

    fn write(&mut self, data: &[u8]) -> i64 {
        if self.broken > 0 {
            self.broken -= 1;
            return -1;
        }
        let end = self.position + data.len();
        self.data.resize(self.data.len().max(end), 0);
        self.data[self.position..end].copy_from_slice(data);
        self.position = end;
        data.len() as i64
    }

    fn report(&mut self, problem: Problem) {
        self.problems.push(problem);
    }
}

/// Each two bytes are a count and the byte that is repeated.
#[derive(Default)]
struct Repeat {
    count: u8,
    byte: Option<u8>,
    done: u8,
}

impl Inflater for Repeat {
    fn inflate(&mut self, input: &[u8], out: &mut [u8]) -> Option<Progress> {
        let mut progress = Progress::default();
        loop {
            if self.byte.is_some() && self.done == self.count {
                *self = Self::default();
            }
            let Some(byte) = self.byte else {
                let Some(&next) = input.get(progress.used) else {
                    break;
                };
                progress.used += 1;
                if self.count == 0 {
                    self.count = next;
                } else {
                    self.byte = Some(next);
                }
                continue;
            };
            let Some(place) = out.get_mut(progress.made) else {
                break;
            };
            *place = byte;
            progress.made += 1;
            self.done += 1;
        }
        Some(progress)
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

type Opened<'a> = Stream<'a, Box<Compressed<Repeat>>>;

fn plain(start: i64, length: usize) -> Opened<'static> {
    Stream::new(Source::Plain, start, length as i64)
}

fn numbers(count: usize) -> Vec<u8> {
    (0..count).map(|n| (n * 7 / 5) as u8).collect()
}

/// Reads up to so many bytes.
fn read(stream: &mut Opened, disk: &mut Disk, size: usize) -> Vec<u8> {
    let mut out = vec![0; size];
    let count = stream.read(disk, &mut out);
    out.truncate(count);
    out
}

#[test]
fn little_is_read_in_advance_and_much_directly() {
    let data = numbers(10_000);
    let mut disk = Disk::new(&data);
    let mut stream = plain(0, data.len());
    assert_eq!(read(&mut stream, &mut disk, 10), data[..10]);
    assert_eq!(read(&mut stream, &mut disk, 100), data[10..110]);
    assert_eq!(disk.reads, [BUFFER]);
    assert_eq!(stream.tell(), 110);
    // First the rest of the buffer, then the file.
    assert_eq!(read(&mut stream, &mut disk, 5000), data[110..5110]);
    assert_eq!(disk.reads, [BUFFER, 5000 - (BUFFER - 110)]);
    assert_eq!(read(&mut stream, &mut disk, 9000), data[5110..]);
    assert_eq!(read(&mut stream, &mut disk, 1), []);
    assert_eq!(stream.tell(), stream.len());
}

#[test]
fn a_part_of_a_file_ends_before_the_file() {
    let data = numbers(6000);
    for size in [1, 100, 1024, 1025, 7000] {
        let mut disk = Disk::new(&data);
        let mut stream = plain(500, 3000);
        let mut found = vec![];
        loop {
            let part = read(&mut stream, &mut disk, size);
            if part.is_empty() {
                break;
            }
            found.extend(part);
        }
        assert_eq!(found, data[500..3500]);
    }
}

#[test]
fn files_of_unknown_length_are_read_until_they_end() {
    let data = numbers(5000);
    let mut disk = Disk::new(&data);
    disk.is_pipe = true;
    let mut stream: Opened = Stream::new(Source::Plain, 0, -1);
    assert_eq!(read(&mut stream, &mut disk, 3), data[..3]);
    assert_eq!(read(&mut stream, &mut disk, 2045), data[3..2048]);
    assert_eq!(read(&mut stream, &mut disk, 4000), data[2048..]);
    assert_eq!(read(&mut stream, &mut disk, 4), []);
}

#[test]
fn a_byte_can_be_put_back() {
    let mut disk = Disk::new(b"abcdef");
    let mut stream = plain(0, 6);
    assert_eq!(read(&mut stream, &mut disk, 2), b"ab");
    assert!(stream.put_back(b'x'));
    assert!(!stream.put_back(b'y'));
    assert_eq!(read(&mut stream, &mut disk, 1), b"x");
    assert_eq!(read(&mut stream, &mut disk, 1), b"c");
    assert!(stream.put_back(b'x'));
    stream.purge();
    assert!(stream.put_back(b'z'));
    // Nothing is in the buffer, so the next bytes come behind it.
    assert_eq!(read(&mut stream, &mut disk, 1), b"z");
    // If they are, they replace it, as in C.
    let mut stream = plain(0, 6);
    assert_eq!(read(&mut stream, &mut disk, 2), b"ab");
    assert!(stream.put_back(b'x'));
    assert_eq!(read(&mut stream, &mut disk, 3), b"cd\0");
}

#[test]
fn seeking_stays_in_the_contents() {
    let data = numbers(9000);
    let mut disk = Disk::new(&data);
    let mut stream = plain(0, data.len());
    read(&mut stream, &mut disk, 50);
    // These are in the buffer.
    for (offset, from, place) in [
        (-50, From::Current, 0),
        (2048, From::Start, 2048),
        (-1048, From::Current, 1000),
    ] {
        assert!(stream.seek(&mut disk, offset, from));
        assert_eq!(stream.tell(), place);
    }
    assert_eq!(read(&mut stream, &mut disk, 20), data[1000..1020]);
    assert_eq!(disk.reads.len(), 1);
    assert!(stream.seek(&mut disk, -10, From::End));
    assert_eq!(read(&mut stream, &mut disk, 20), data[8990..]);
    for (offset, from) in [
        (-1, From::Start),
        (9001, From::Start),
        (1, From::End),
        (i64::MAX, From::Current),
    ] {
        assert!(!stream.seek(&mut disk, offset, from));
    }
    assert_eq!(stream.tell(), 9000);
}

#[test]
fn writing_continues_where_reading_stopped() {
    let mut disk = Disk::new(b"0123456789");
    let mut stream = plain(0, 10);
    assert_eq!(read(&mut stream, &mut disk, 4), b"0123");
    assert_eq!(stream.write(&mut disk, b"ab"), 2);
    assert_eq!((stream.tell(), stream.len()), (6, 10));
    assert_eq!(read(&mut stream, &mut disk, 1), b"6");
    assert!(stream.seek(&mut disk, 0, From::End));
    assert_eq!(stream.write(&mut disk, b"xyz"), 3);
    assert_eq!(stream.len(), 13);
    assert_eq!(disk.data, b"0123ab6789xyz");
    assert!(disk.problems.is_empty());
}

#[test]
fn failures_change_nothing() {
    let data = numbers(5000);
    let mut disk = Disk::new(&data);
    let mut stream = plain(0, data.len());
    read(&mut stream, &mut disk, 10);
    disk.broken = 1;
    assert_eq!(stream.write(&mut disk, b"ab"), 0);
    assert_eq!((stream.tell(), stream.len()), (10, 5000));
    assert!(disk.data == data && disk.problems.is_empty());

    disk.is_pipe = true;
    assert!(!stream.seek(&mut disk, 4000, From::Start));
    assert_eq!(stream.tell(), 10);
    read(&mut stream, &mut disk, 10);
    stream.write(&mut disk, b"ab");
    assert_eq!(disk.problems, [Problem::SeekBeforeWriting]);
}

#[test]
fn data_in_memory_is_only_read() {
    let mut disk = Disk::default();
    let mut stream: Opened = Stream::new(Source::Memory(b"abcdef"), 0, 6);
    assert_eq!(read(&mut stream, &mut disk, 4), b"abcd");
    assert_eq!(stream.write(&mut disk, b"no"), 0);
    assert!(stream.seek(&mut disk, -2, From::End));
    assert_eq!(read(&mut stream, &mut disk, 4), b"ef");
    assert!(!stream.is_empty());
    assert!(disk.reads.is_empty() && disk.data.is_empty());
}

/// Compressed data and its contents.
fn repeated() -> (Vec<u8>, Vec<u8>) {
    let (mut packed, mut contents) = (vec![], vec![]);
    for n in 0..3000_usize {
        let (count, byte) = (1 + n % 11, (n * 3) as u8);
        packed.extend([count as u8, byte]);
        contents.resize(contents.len() + count, byte);
    }
    (packed, contents)
}

fn compressed(packed: usize, contents: usize) -> Opened<'static> {
    let data = Compressed::new(Repeat::default(), packed as u64);
    Stream::new(
        Source::Compressed(Box::new(data)),
        BUFFER as i64,
        contents as i64,
    )
}

#[test]
fn compressed_data_is_read_in_parts() {
    let (packed, contents) = repeated();
    let mut file = vec![9; BUFFER];
    file.extend(&packed);
    for size in [1, 500, 1023, 1024, 5000, 40_000] {
        let mut disk = Disk::new(&file);
        let mut stream = compressed(packed.len(), contents.len());
        let mut found = vec![];
        while found.len() < contents.len() {
            let part = read(
                &mut stream,
                &mut disk,
                size.min(contents.len() - found.len()),
            );
            assert!(!part.is_empty());
            found.extend(part);
        }
        assert!(found == contents, "{size}");
        assert_eq!(read(&mut stream, &mut disk, 1), []);
        assert!(disk.problems.is_empty());
        assert!(disk.reads.iter().all(|&count| count <= BUFFER));
    }
}

#[test]
fn seeking_in_compressed_data_reads_what_is_before() {
    let (packed, contents) = repeated();
    let mut file = vec![9; BUFFER];
    file.extend(&packed);
    let mut disk = Disk::new(&file);
    let mut stream = compressed(packed.len(), contents.len());
    for place in [12_000, 100, 101, 17_000, 0, contents.len() - 5] {
        assert!(stream.seek(&mut disk, place as i64, From::Start));
        assert_eq!(stream.tell(), place as i64);
        assert_eq!(
            read(&mut stream, &mut disk, 5),
            contents[place..place + 5],
            "{place}"
        );
    }
}

#[test]
fn problems_are_reported() {
    let (packed, contents) = repeated();
    let mut disk = Disk::new(&vec![9; BUFFER]);
    let mut stream = compressed(packed.len(), contents.len());
    assert_eq!(read(&mut stream, &mut disk, 10), []);
    assert!(!stream.seek(&mut disk, 10, From::Start));
    assert_eq!(disk.problems, [Problem::End; 2]);

    struct Broken;
    impl Inflater for Broken {
        fn inflate(&mut self, _: &[u8], _: &mut [u8]) -> Option<Progress> {
            None
        }
        fn reset(&mut self) {}
    }
    let mut disk = Disk::new(&packed);
    let data = Box::new(Compressed::new(Broken, 50));
    let mut stream = Stream::new(Source::Compressed(data), 0, 70);
    assert_eq!(stream.read(&mut disk, &mut [0; 10]), 0);
    assert_eq!(format!("{:?}", disk.problems), "[Damaged]");
}
