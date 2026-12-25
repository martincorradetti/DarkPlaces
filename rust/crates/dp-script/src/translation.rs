//! `.po` files, which have the texts of a program and their translations.

use std::collections::HashMap;

/// The longest text, and the longest line.
const LONGEST: usize = 16384;

/// The translations for a language.
#[derive(Debug, Default)]
pub struct Translations {
    places: HashMap<Vec<u8>, usize>,
    texts: Vec<Vec<u8>>,
}

/// What a text in a file is.
#[derive(Clone, Copy)]
enum Kind {
    Original,
    Translation,
}

impl Translations {
    /// Adds the translations of a file. If there are several for the same text, the last one
    /// counts.
    pub fn read(&mut self, file: &[u8]) {
        // As if it was a C string.
        let end = file.iter().position(|&x| x == 0).unwrap_or(file.len());
        let mut rest = &file[..end];
        let mut original = None;
        while !rest.is_empty() {
            let kind;
            if let [b'\r' | b'\n', next @ ..] = rest {
                rest = next;
                continue;
            }
            if let Some(text) = rest.strip_prefix(b"msgid ") {
                (kind, rest) = (Kind::Original, text);
            } else if let Some(text) = rest.strip_prefix(b"msgstr ") {
                (kind, rest) = (Kind::Translation, text);
            } else {
                rest = after_line(rest);
                continue;
            }
            if rest.first() != Some(&b'"') {
                rest = after_line(rest);
                continue;
            }
            let text;
            (text, rest) = quoted(rest);
            match kind {
                Kind::Original => original = Some(text),
                // Without a translation, the original stays the same.
                Kind::Translation if text.is_empty() => {}
                Kind::Translation => {
                    if let Some(original) = original.take() {
                        self.places.insert(original, self.texts.len());
                        self.texts.push(text);
                    }
                }
            }
        }
    }

    /// How many translations there are, with those that others replace.
    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    /// Finds the translation of a text. Also returns its number, which is lower than
    /// [`len`](Self::len).
    pub fn find(&self, original: &[u8]) -> Option<(usize, &[u8])> {
        let place = *self.places.get(original)?;
        Some((place, &self.texts[place]))
    }
}

/// What follows a line.
fn after_line(text: &[u8]) -> &[u8] {
    let end = text.iter().position(|&x| x == b'\n');
    end.map_or(&[], |end| &text[end + 1..])
}

/// Reads a text in quotes, which can go on in the next lines. Each line has to end with a quote.
/// Returns the text and what follows it.
fn quoted(mut rest: &[u8]) -> (Vec<u8>, &[u8]) {
    let mut text = Vec::new();
    while let Some(line) = rest.strip_prefix(b"\"") {
        rest = line;
        let Some(end) = line.iter().position(|&x| x == b'\n') else {
            break;
        };
        let line = &line[..end];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() >= LONGEST {
            break;
        }
        let Some(line) = line.strip_suffix(b"\"") else {
            break;
        };
        unescape(line, &mut text);
        rest = &rest[end + 1..];
    }
    (text, rest)
}

/// Appends a text to another one, with characters in place of what stands for them.
fn unescape(line: &[u8], text: &mut Vec<u8>) {
    let mut line = line.iter().copied().peekable();
    while let Some(byte) = line.next() {
        let byte = if byte == b'\\' {
            let Some(byte) = line.next() else {
                return;
            };
            match byte {
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'r' => b'\r',
                b'n' => b'\n',
                b'0'..=b'7' => {
                    let mut value = byte - b'0';
                    for _ in 0..2 {
                        let Some(digit) = line.next_if(|x| (b'0'..=b'7').contains(x)) else {
                            break;
                        };
                        value = value << 3 | (digit - b'0');
                    }
                    if value == 0 {
                        // The end of a C string.
                        return;
                    }
                    value
                }
                other => other,
            }
        } else {
            byte
        };
        if text.len() < LONGEST {
            text.push(byte);
        }
    }
}

/// How a text is written in such a file. What is too long is left out.
pub fn escape(text: &[u8]) -> Vec<u8> {
    let mut escaped = Vec::with_capacity(text.len());
    for &byte in text {
        let letter = match byte {
            7 => b'a',
            8 => b'b',
            b'\t' => b't',
            b'\r' => b'r',
            b'\n' => b'n',
            b'\\' | b'"' => byte,
            _ => 0,
        };
        let space = LONGEST - escaped.len();
        if letter != 0 {
            if space >= 2 {
                escaped.extend([b'\\', letter]);
            }
        } else if byte < 0x20 {
            if space >= 4 {
                escaped.extend([b'\\', b'0', b'0' + (byte >> 3), b'0' + (byte & 7)]);
            }
        } else if space >= 1 {
            escaped.push(byte);
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(file: &[u8]) -> Translations {
        let mut translations = Translations::default();
        translations.read(file);
        translations
    }

    fn find<'a>(translations: &'a Translations, original: &[u8]) -> Option<&'a [u8]> {
        translations.find(original).map(|(_, text)| text)
    }

    #[test]
    fn usual_file() {
        let file = b"# a comment\n\
            msgid \"\"\nmsgstr \"\"\n\"Language: de\\n\"\n\n\
            #: somewhere\nmsgid \"yes\"\r\nmsgstr \"ja\"\r\n\n\
            msgid \"no\"\nmsgstr \"\"\n\n\
            \r\rmsgid \"or\"\nmsgstr \"oder\"\n\
            msgid \"two \"\n\"lines\\n\"\nmsgstr \"zwei\\t\"\n\"Zeilen\"\n\
            msgid \"yes\"\nmsgstr \"jawohl\"\n";
        let translations = read(file);
        assert_eq!(translations.len(), 5);
        assert_eq!(find(&translations, b"or"), Some(&b"oder"[..]));
        assert_eq!(find(&translations, b""), Some(&b"Language: de\n"[..]));
        assert_eq!(translations.find(b"yes"), Some((4, &b"jawohl"[..])));
        assert_eq!(find(&translations, b"no"), None);
        assert_eq!(
            find(&translations, b"two lines\n"),
            Some(&b"zwei\tZeilen"[..])
        );
    }

    #[test]
    fn characters() {
        let translations =
            read(b"msgid \"a\"\nmsgstr \"\\a\\b\\t\\r\\n\\\\\\\"\\x\\1018\\7\\777\"\n");
        assert_eq!(
            find(&translations, b"a"),
            Some(&b"\x07\x08\t\r\n\\\"xA8\x07\xFF"[..])
        );
        // A zero ends a line.
        let translations = read(b"msgid \"a\"\nmsgstr \"b\\0c\"\n\"d\\\"\n\"e\"\n");
        assert_eq!(find(&translations, b"a"), Some(&b"bde"[..]));
    }

    #[test]
    fn broken_files() {
        for (file, count) in [
            (&b"msgid \"a\"\nmsgstr \"b\""[..], 0),
            (b"msgid \"a\"\nmsgstr \"b\n", 0),
            (b"msgid \"a\"\nmsgstr \"\n\"b\"\n", 0),
            (b"msgid \"a\"\nmsgstr b\n", 0),
            (b"msgid \"a\" \nmsgstr \"b\"\n", 1),
            (b"msgstr \"b\"\n", 0),
            (b" msgid \"a\"\nmsgstr \"b\"\n", 0),
            (b"msgid \"a\"\nmsgid \"c\"\nmsgstr \"\"\nmsgstr \"b\"\n", 1),
            (b"msgid \"a\"\nmsgstr \"b\"\nmsgstr \"c\"\n", 1),
            (b"msgid \"a\"\n\0msgstr \"b\"\n", 0),
            (b"", 0),
            (b"#", 0),
            (b"msgid ", 0),
        ] {
            assert_eq!(read(file).len(), count, "{:?}", file.escape_ascii());
        }
        assert_eq!(
            find(&read(b"msgid \"a\" \nmsgstr \"b\"\n"), b""),
            Some(&b"b"[..])
        );
    }

    #[test]
    fn long_texts() {
        let line = |length| [b"\"", &vec![b'x'; length][..], b"\"\n"].concat();
        let file = |lines: &[usize]| {
            let lines = lines.iter().flat_map(|&length| line(length));
            [&b"msgid \"a\"\nmsgstr "[..], &lines.collect::<Vec<u8>>()].concat()
        };
        let length = |lines: &[usize]| find(&read(&file(lines)), b"a").map(<[u8]>::len);
        assert_eq!(length(&[LONGEST - 2]), Some(LONGEST - 2));
        assert_eq!(length(&[LONGEST - 1]), None);
        assert_eq!(length(&[9000, 9000]), Some(LONGEST));
    }

    #[test]
    fn escaping() {
        assert_eq!(
            escape(b"\x07\x08\t\r\n\\\"x\x01\x1F\x7F\xFF"),
            b"\\a\\b\\t\\r\\n\\\\\\\"x\\001\\037\x7F\xFF"
        );
        let mut long = vec![b'x'; LONGEST - 3];
        long.extend(b"\x01\n\ny");
        let escaped = escape(&long);
        assert_eq!(escaped.len(), LONGEST);
        assert!(escaped.ends_with(b"x\\ny"));
        assert_eq!(escape(&vec![b'x'; LONGEST + 1]).len(), LONGEST);
    }
}
