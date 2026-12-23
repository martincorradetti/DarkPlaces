//! QuakeWorld info strings: `\key\value\key\value`.
//!
//! They describe players and servers. Keys and values can't contain `\` or `"`,
//! and setting a key to nothing removes it.
//!
//! Derived from `com_infostring.c`. [`get`] and [`replace`] skip over other keys
//! differently, which matters for strings with empty keys or values. Other
//! programs send such strings, so both are kept as they are.

use core::ops::Range;

/// Why a key or value can't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// It contains a `\`.
    Backslash,
    /// It contains a `"`.
    Quote,
    /// The key is empty.
    NoKey,
    /// The result would be too long.
    NoRoom,
}

fn check(key: &[u8], value: &[u8]) -> Result<(), Error> {
    let contains = |byte| key.contains(&byte) || value.contains(&byte);
    if contains(b'\\') {
        Err(Error::Backslash)
    } else if contains(b'"') {
        Err(Error::Quote)
    } else if key.is_empty() {
        Err(Error::NoKey)
    } else {
        Ok(())
    }
}

/// The length of `text` up to the next `\`.
fn token_len(text: &[u8]) -> usize {
    text.iter()
        .position(|&byte| byte == b'\\')
        .unwrap_or(text.len())
}

/// What follows `\key` if `text` starts with exactly that.
fn after_key<'a>(text: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let rest = text.strip_prefix(b"\\")?.strip_prefix(key)?;
    matches!(rest, [] | [b'\\', ..]).then_some(rest)
}

/// The value of a key, if there is one.
pub fn get<'a>(info: &'a [u8], key: &[u8]) -> Result<Option<&'a [u8]>, Error> {
    check(key, b"")?;
    let mut rest = info;
    while rest.first() == Some(&b'\\') {
        if let Some(value) = after_key(rest, key) {
            let value = value.strip_prefix(b"\\").unwrap_or(value);
            return Ok(Some(&value[..token_len(value)]));
        }
        // Skip a key and a value. The first character of each is skipped
        // unseen, so if one is empty, this ends up in the middle of the next.
        for _ in 0..2 {
            rest = rest.strip_prefix(b"\\").unwrap_or(rest);
            rest = rest.get(1..).unwrap_or(&[]);
            rest = &rest[token_len(rest)..];
        }
    }
    Ok(None)
}

/// The part of `info` to replace with `\key\value`, or with nothing if the value
/// is empty. New keys go at the end.
///
/// The result has to fit in `capacity` bytes, including a terminator.
pub fn replace(
    info: &[u8],
    capacity: usize,
    key: &[u8],
    value: &[u8],
) -> Result<Range<usize>, Error> {
    check(key, value)?;
    let mut rest = info;
    let mut end = None;
    while rest.first() == Some(&b'\\') {
        if let Some(value) = after_key(rest, key) {
            let value = value.strip_prefix(b"\\").unwrap_or(value);
            end = Some(&value[token_len(value)..]);
            break;
        }
        for _ in 0..2 {
            rest = rest.strip_prefix(b"\\").unwrap_or(rest);
            rest = &rest[token_len(rest)..];
        }
    }
    let start = info.len() - rest.len();
    let end = info.len() - end.unwrap_or(rest).len();
    // Removing a key also needs the room, although it makes the string shorter.
    if capacity <= start + 1 + key.len() + 1 + value.len() + (info.len() - end) {
        return Err(Error::NoRoom);
    }
    Ok(start..end)
}

/// The string doesn't consist of keys with values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrupt;

/// All keys and values in order. Ends after the first error.
pub fn pairs(info: &[u8]) -> impl Iterator<Item = Result<(&[u8], &[u8]), Corrupt>> {
    let mut rest = info;
    core::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut token = || {
            let text = rest.strip_prefix(b"\\")?;
            let (token, after) = text.split_at(token_len(text));
            rest = after;
            Some(token)
        };
        let pair = token().zip(token());
        if pair.is_none() {
            rest = &[];
        }
        Some(pair.ok_or(Corrupt))
    })
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    const INFO: &[u8] = b"\\name\\player\\team\\red\\topcolor\\4";

    fn set(info: &[u8], capacity: usize, key: &[u8], value: &[u8]) -> Result<Vec<u8>, Error> {
        let range = replace(info, capacity, key, value)?;
        let new = [b"\\", key, b"\\", value].concat();
        let new = if value.is_empty() { &[][..] } else { &new };
        Ok([&info[..range.start], new, &info[range.end..]].concat())
    }

    #[test]
    fn values_are_found_by_their_whole_key() {
        assert_eq!(get(INFO, b"team"), Ok(Some(&b"red"[..])));
        assert_eq!(get(INFO, b"topcolor"), Ok(Some(&b"4"[..])));
        assert_eq!(get(INFO, b"tea"), Ok(None));
        assert_eq!(get(INFO, b"red"), Ok(None));
        assert_eq!(get(INFO, b""), Err(Error::NoKey));
    }

    #[test]
    fn keys_are_replaced_added_and_removed() {
        let replaced = set(INFO, 100, b"team", b"blue").unwrap();
        assert_eq!(replaced, b"\\name\\player\\team\\blue\\topcolor\\4");
        assert_eq!(set(b"", 100, b"a", b"1").unwrap(), b"\\a\\1");
        assert_eq!(
            set(INFO, 100, b"team", b"").unwrap(),
            b"\\name\\player\\topcolor\\4"
        );
    }

    #[test]
    fn nothing_that_would_break_the_string_is_accepted() {
        assert_eq!(set(INFO, 100, b"a\\b", b"1"), Err(Error::Backslash));
        assert_eq!(set(INFO, 100, b"a", b"\"1"), Err(Error::Quote));
        assert_eq!(set(b"\\a\\1", 9, b"b", b"2").unwrap(), b"\\a\\1\\b\\2");
        assert_eq!(set(b"\\a\\1", 8, b"b", b"2"), Err(Error::NoRoom));
    }

    #[test]
    fn pairs_stop_at_a_key_without_value() {
        let all: Vec<_> = pairs(b"\\a\\1\\b\\\\c").collect();
        assert_eq!(
            all,
            [Ok((&b"a"[..], &b"1"[..])), Ok((b"b", b"")), Err(Corrupt)]
        );
        assert_eq!(pairs(b"a\\1").collect::<Vec<_>>(), [Err(Corrupt)]);
    }
}
