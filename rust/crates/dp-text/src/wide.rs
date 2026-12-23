//! Conversion from and to the 16 bit characters of Windows.
//!
//! Each of them is stored on its own, in the way UTF-8 stores small numbers. So a
//! character that needs two of them, such as an emoji, takes twice three bytes
//! instead of four, and halves without a counterpart survive. File names go from
//! Windows to the engine and back like this.

/// The bytes for one 16 bit character.
pub fn encode(unit: u16) -> impl Iterator<Item = u8> {
    let continuation = |shift: u32| 0x80 | (unit >> shift & 0x3f) as u8;
    let (bytes, count) = match unit {
        0..0x80 => ([unit as u8, 0, 0], 1),
        0x80..0x800 => ([0xc0 | (unit >> 6) as u8, continuation(0), 0], 2),
        _ => (
            [0xe0 | (unit >> 12) as u8, continuation(6), continuation(0)],
            3,
        ),
    };
    bytes.into_iter().take(count)
}

/// The opposite of [`encode`] for a whole text.
///
/// The result has no meaning for bytes that don't come from there.
pub fn decode(mut text: &[u8]) -> impl Iterator<Item = u16> {
    core::iter::from_fn(move || {
        let (&first, rest) = text.split_first()?;
        let (start, count) = match first {
            0xe0..0xf0 => (first & 0x0f, 2),
            0xc0..0xe0 => (first & 0x1f, 1),
            _ => (first, 0),
        };
        let (following, rest) = rest.split_at(count.min(rest.len()));
        text = rest;
        let add = |unit: u16, byte: &u8| unit << 6 | u16::from(byte & 0x3f);
        Some(following.iter().fold(start.into(), add))
    })
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    #[test]
    fn everything_survives() {
        for unit in 0..=u16::MAX {
            assert!(decode(&encode(unit).collect::<Vec<_>>()).eq([unit]));
        }
    }

    #[test]
    fn small_characters_are_utf8() {
        let text = "Größe 大";
        assert!(text.encode_utf16().flat_map(encode).eq(text.bytes()));
    }
}
