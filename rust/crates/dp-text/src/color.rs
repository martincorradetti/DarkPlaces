//! Text with color codes: `^` and a digit, or `^x` and three hexadecimal digits.
//! `^^` stands for a single `^`.

use crate::characters::{PATIENCE, find};

/// The length of the color code at the start of a text.
fn code(mut text: impl Iterator<Item = u8>) -> Option<usize> {
    if text.next() != Some(b'^') {
        return None;
    }
    match text.next()? {
        b'0'..=b'9' => Some(2),
        b'x' if three_digits(text) => Some(5),
        _ => None,
    }
}

fn three_digits(text: impl Iterator<Item = u8>) -> bool {
    text.take(3).filter(u8::is_ascii_hexdigit).count() == 3
}

/// How many characters of a text are visible, and whether it is complete. It isn't
/// if there is a single `^` at the end, which could turn into a color code.
pub fn visible(mut text: impl Iterator<Item = u8> + Clone) -> (usize, bool) {
    let mut count = 0;
    loop {
        let mut rest = text.clone();
        let Some(first) = rest.next() else {
            return (count, true);
        };
        if first == b'^' {
            match rest.next() {
                None => return (count + 1, false),
                Some(b'0'..=b'9') => {}
                Some(b'x') if three_digits(rest.clone()) => _ = rest.nth(2),
                Some(b'^') => count += 1,
                // Not a code, so both are visible. Whatever is left of the second
                // one is skipped later.
                Some(_) => count += 2,
            }
        } else if first < 0x80 {
            count += 1;
        } else if first >= 0xc2 {
            rest = text;
            if find(&mut rest, PATIENCE).is_err() {
                return (count, true);
            }
            count += 1;
        }
        text = rest;
    }
}

/// How many bytes the first `characters` take with the color codes between them,
/// and how many of them there are. If `utf8` is off, each byte is a character.
pub fn prefix(
    mut text: impl Iterator<Item = u8> + Clone,
    characters: usize,
    utf8: bool,
) -> (usize, usize) {
    let (mut length, mut count) = (0, 0);
    while count < characters {
        if let Some(code) = code(text.clone()) {
            text.nth(code - 1);
            length += code;
            continue;
        }
        let mut rest = text.clone();
        match (rest.next(), rest.clone().next()) {
            (None, _) => break,
            (Some(b'^'), Some(b'^')) => {
                rest.next();
                length += 2;
                count += 1;
            }
            (Some(byte), _) if !utf8 || byte < 0x80 => {
                length += 1;
                count += 1;
            }
            (Some(0x80..0xc2), _) => length += 1,
            _ => {
                rest = text;
                let Ok(found) = find(&mut rest, PATIENCE) else {
                    break;
                };
                length += found.end();
                count += 1;
            }
        }
        text = rest;
    }
    (length, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_invisible() {
        assert_eq!(visible("^1rö^x0F8t".bytes()), (3, true));
        assert_eq!(visible("^^1^x0g".bytes()), (6, true));
        assert_eq!(visible("a^".bytes()), (2, false));
        assert_eq!(prefix("^1rö^x0F8t".bytes(), 2, true), (5, 2));
        assert_eq!(prefix("^1rö^x0F8t".bytes(), 9, false), (11, 4));
        assert_eq!(prefix("^^1".bytes(), 1, true), (2, 1));
    }
}
