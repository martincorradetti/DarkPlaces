//! Reading numbers from the file of a model, which never goes past its end.

use dp_math::vector::Vec3;

/// A file, with numbers from the largest byte to the smallest if `BIG`.
#[derive(Clone, Copy, Debug)]
pub struct File<'a, const BIG: bool>(pub &'a [u8]);

/// Records of `SIZE` bytes, one after the other.
#[derive(Clone, Copy, Debug)]
pub struct Table<'a, const SIZE: usize, const BIG: bool>(&'a [u8]);

/// A record of a file.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a, const SIZE: usize, const BIG: bool>(&'a [u8; SIZE]);

impl<'a, const BIG: bool> File<'a, BIG> {
    /// The file from this place on. Nothing if the place isn't in it.
    pub fn from(self, start: i64) -> Self {
        let start = usize::try_from(start).unwrap_or(usize::MAX);
        Self(self.0.get(start..).unwrap_or(&[]))
    }

    /// So many records from `start` on, if the file has all of them. If there are none, the place
    /// doesn't matter.
    pub fn table<const SIZE: usize>(self, start: i64, count: i64) -> Option<Table<'a, SIZE, BIG>> {
        let count = usize::try_from(count).ok()?;
        if count == 0 {
            return Some(Table(&[]));
        }
        let start = usize::try_from(start).ok()?;
        let end = start.checked_add(count.checked_mul(SIZE)?)?;
        self.0.get(start..end).map(Table)
    }

    /// One record.
    pub fn record<const SIZE: usize>(self, start: i64) -> Option<Record<'a, SIZE, BIG>> {
        self.table(start, 1)?.get(0)
    }

    /// Takes the next record.
    pub fn next<const SIZE: usize>(&mut self) -> Option<Record<'a, SIZE, BIG>> {
        self.take(1)?.get(0)
    }

    /// Takes the next records, if the file has all of them.
    pub fn take<const SIZE: usize>(&mut self, count: i64) -> Option<Table<'a, SIZE, BIG>> {
        let table = self.table(0, count)?;
        self.0 = &self.0[table.0.len()..];
        Some(table)
    }

    /// Takes the next bytes.
    pub fn take_bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(bytes)
    }
}

impl<'a, const SIZE: usize, const BIG: bool> Table<'a, SIZE, BIG> {
    /// A record, if there are that many.
    pub fn get(self, index: usize) -> Option<Record<'a, SIZE, BIG>> {
        let start = index.checked_mul(SIZE)?;
        let bytes = self.0.get(start..start.checked_add(SIZE)?)?;
        bytes.try_into().ok().map(Record)
    }

    /// The number of records.
    pub fn len(self) -> usize {
        self.0.len() / SIZE
    }

    /// Whether there are none.
    pub fn is_empty(self) -> bool {
        self.0.is_empty()
    }

    /// Some of the records. Nothing if there aren't that many.
    pub fn part(self, first: usize, count: usize) -> Self {
        Self(
            self.0
                .get(first * SIZE..(first + count) * SIZE)
                .unwrap_or(&[]),
        )
    }

    /// All records as bytes.
    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    /// All records.
    pub fn iter(self) -> impl ExactSizeIterator<Item = Record<'a, SIZE, BIG>> + Clone {
        self.0
            .chunks_exact(SIZE)
            .map(|bytes| match bytes.try_into() {
                Ok(bytes) => Record(bytes),
                Err(_) => unreachable!("all chunks have this size"),
            })
    }
}

impl<'a, const SIZE: usize, const BIG: bool> Record<'a, SIZE, BIG> {
    fn array<const N: usize>(self, at: usize) -> [u8; N] {
        std::array::from_fn(|i| self.0[at + i])
    }

    /// A number without a sign.
    pub fn uint(self, at: usize) -> u32 {
        let bytes = self.array(at);
        if BIG {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        }
    }

    /// A number with a sign.
    pub fn int(self, at: usize) -> i32 {
        self.uint(at) as i32
    }

    /// A number with a fraction.
    pub fn float(self, at: usize) -> f32 {
        f32::from_bits(self.uint(at))
    }

    /// Some of these.
    pub fn floats<const N: usize>(self, at: usize) -> [f32; N] {
        std::array::from_fn(|i| self.float(at + i * 4))
    }

    /// Three of these.
    pub fn vector(self, at: usize) -> Vec3 {
        self.floats(at)
    }

    /// A number with 16 bits.
    pub fn short(self, at: usize) -> u16 {
        let bytes = self.array(at);
        if BIG {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }
    }

    /// Some bytes.
    pub fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        self.array(at)
    }

    /// A text with space for `size` bytes, which ends before the first zero.
    pub fn text(self, at: usize, size: usize) -> &'a [u8] {
        until_zero(&self.0[at..at + size])
    }
}

/// The part before the first zero, or everything.
pub fn until_zero(text: &[u8]) -> &[u8] {
    text.split(|&byte| byte == 0).next().unwrap_or(text)
}
