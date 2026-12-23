//! Characters in UTF-8 text, and the width of text in characters.
//!
//! Text comes from games and from other players, so any bytes can occur. Bytes
//! that aren't part of a valid character are left out. The functions here take
//! the bytes one at a time, because the engine reads single characters from long
//! strings and shouldn't have to look for the end of the string each time.

/// How many bytes [`find`] looks at in most of the engine before it gives up.
pub const PATIENCE: usize = 7;

/// A valid character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// How many bytes there are before it.
    pub start: usize,
    /// How many bytes it takes.
    pub length: usize,
    /// Its number. Unlike a [`char`], this can be half of a UTF-16 pair, but not
    /// the very last character, U+10FFFF.
    pub character: u32,
}

impl Found {
    /// How many bytes there are up to its end.
    pub fn end(&self) -> usize {
        self.start + self.length
    }
}

/// Finds the first valid character among those that start in the first `limit`
/// bytes, and leaves `text` behind it. If there is none, the error is how many
/// bytes were skipped.
#[inline]
pub fn find(text: &mut (impl Iterator<Item = u8> + Clone), limit: usize) -> Result<Found, usize> {
    let mut start = 0;
    while start < limit {
        let Some(first) = text.next() else { break };
        // How many bytes it takes, which bits of the first one count, and the
        // smallest number that needs this many.
        let (length, mask, smallest) = match first {
            0..0x80 => (1, 0x7f, 0),
            0xc2..0xe0 => (2, 0x1f, 0x80),
            0xe0..0xf0 => (3, 0x0f, 0x800),
            0xf0..0xf5 => (4, 0x07, 0x10000),
            _ => {
                start += 1;
                continue;
            }
        };
        let mut character = u32::from(first & mask);
        let mut read = 1;
        while read < length {
            let Some(byte @ 0x80..0xc0) = text.clone().next() else {
                break;
            };
            text.next();
            character = character << 6 | u32::from(byte & 0x3f);
            read += 1;
        }
        if read == length && (smallest..0x10ffff).contains(&character) {
            return Ok(Found {
                start,
                length,
                character,
            });
        }
        start += read;
    }
    Err(start)
}

/// Where a character is in a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    /// Where the search for it began. Bytes that can't start a character are
    /// skipped before.
    search: usize,
    start: usize,
    end: usize,
}

/// The places of all characters, up to the end of the text or up to where
/// [`find`] gives up.
#[derive(Clone)]
struct Places<I> {
    text: I,
    position: usize,
    patience: usize,
}

impl<I: Iterator<Item = u8> + Clone> Places<I> {
    fn new(text: I, patience: usize) -> Self {
        Self {
            text,
            position: 0,
            patience,
        }
    }

    /// Whether there is text left. If so after the last character, the search was
    /// given up.
    fn has_more(&self) -> bool {
        self.text.clone().next().is_some()
    }
}

impl<I: Iterator<Item = u8> + Clone> Iterator for Places<I> {
    type Item = Place;

    #[inline]
    fn next(&mut self) -> Option<Place> {
        loop {
            let mut rest = self.text.clone();
            let search = self.position;
            match rest.next()? {
                0..0x80 => {
                    self.text = rest;
                    self.position += 1;
                    return Some(Place {
                        search,
                        start: search,
                        end: self.position,
                    });
                }
                0x80..0xc2 => {
                    self.text = rest;
                    self.position += 1;
                    continue;
                }
                _ => {}
            }
            rest = self.text.clone();
            let found = find(&mut rest, self.patience).ok()?;
            self.text = rest;
            self.position += found.end();
            return Some(Place {
                search,
                start: search + found.start,
                end: self.position,
            });
        }
    }
}

/// How many characters a text has.
pub fn count(text: impl Iterator<Item = u8> + Clone) -> usize {
    Places::new(text, PATIENCE).count()
}

/// How many characters are completely in the first `length` bytes.
pub fn count_within(text: impl Iterator<Item = u8> + Clone, length: usize) -> usize {
    Places::new(text.take(length), usize::MAX).count()
}

/// How many bytes the first `characters` take, and how many of them there are.
pub fn prefix(text: impl Iterator<Item = u8> + Clone, characters: usize) -> (usize, usize) {
    let mut places = Places::new(text, PATIENCE);
    let count = places.by_ref().take(characters).count();
    (places.position, count)
}

/// Where a character is, and its length.
pub fn position(
    mut text: impl Iterator<Item = u8> + Clone,
    character: usize,
) -> Option<(usize, usize)> {
    let mut position = 0;
    for _ in 0..character {
        position += find(&mut text, PATIENCE).ok()?.end();
    }
    let found = find(&mut text, PATIENCE).ok()?;
    Some((position + found.start, found.length))
}

/// How many characters start before a position.
///
/// If the position is within a character, or in bytes that are skipped, the second
/// number is how far it is from the start of the last character before or around
/// it. Otherwise that is 0.
pub fn index(text: impl Iterator<Item = u8> + Clone, position: usize) -> Option<(usize, usize)> {
    let mut places = Places::new(text, PATIENCE);
    let (mut index, mut last) = (0, 0);
    while places.position < position {
        let Some(place) = places.next() else {
            let gave_up = places.has_more() && places.position < position;
            return (!gave_up).then_some((index, 0));
        };
        if place.search >= position {
            break;
        }
        if place.start <= position {
            index += 1;
            last = place.start;
        }
        if place.end > position {
            return Some((index, position - last));
        }
    }
    Some((index, 0))
}

/// Where the character before a position starts, or the one around it.
pub fn previous(text: impl Iterator<Item = u8> + Clone, position: usize) -> usize {
    let mut last = 0;
    for place in Places::new(text, PATIENCE) {
        if place.start > position || place.search >= position {
            break;
        }
        if place.end >= position {
            return place.start;
        }
        last = place.search;
    }
    last
}

/// The UTF-8 bytes of a character, and how many of them count. That is none for
/// numbers that are too large.
pub fn encode(character: u32) -> ([u8; 4], usize) {
    let first = |mark: u8, shift: u32| mark | (character >> shift) as u8;
    let next = |shift: u32| 0x80 | (character >> shift & 0x3f) as u8;
    match character {
        0..0x80 => ([character as u8, 0, 0, 0], 1),
        0x80..0x800 => ([first(0xc0, 6), next(0), 0, 0], 2),
        0x800..0x10000 => ([first(0xe0, 12), next(6), next(0), 0], 3),
        0x10000..=0x10ffff => ([first(0xf0, 18), next(12), next(6), next(0)], 4),
        _ => ([0; 4], 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_text() {
        let text = "aß大😀";
        let bytes = || text.bytes();
        assert_eq!(count(bytes()), 4);
        assert_eq!(count_within(bytes(), 5), 2);
        assert_eq!(prefix(bytes(), 3), (6, 3));
        assert_eq!(prefix(bytes(), 9), (10, 4));
        assert_eq!(position(bytes(), 2), Some((3, 3)));
        assert_eq!(position(bytes(), 4), None);
        assert_eq!(index(bytes(), 3), Some((2, 0)));
        assert_eq!(index(bytes(), 5), Some((3, 2)));
        assert_eq!(previous(bytes(), 6), 3);
    }

    #[test]
    fn every_character() {
        for c in '\0'..'\u{10ffff}' {
            let (bytes, length) = encode(c.into());
            assert_eq!(&bytes[..length], c.encode_utf8(&mut [0; 4]).as_bytes());
            let found = Found {
                start: 0,
                length,
                character: c.into(),
            };
            assert_eq!(find(&mut bytes[..length].iter().copied(), 1), Ok(found));
        }
    }

    #[test]
    fn invalid_text() {
        // Too long for its number, cut off, and not the start of anything.
        let text = b"\xe0\x80\x80\xe5\xa4a\xffb";
        assert_eq!(count(text.iter().copied()), 2);
        assert_eq!(find(&mut [0xff; 9].into_iter(), PATIENCE), Err(PATIENCE));
    }
}
