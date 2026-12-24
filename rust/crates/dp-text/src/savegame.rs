//! Saved games, which are text files.
//!
//! Derived from `sv_save.c`. After a version and a comment, there are the state of the
//! server, the global variables and the entities, in Quake's format. At the end is a part
//! that other engines ignore, because it is a comment for them. Each of its lines starts
//! with what it is about, see [`Entry`].

/// What a line at the end is about. The number of the thing follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// How a light flickers.
    LightStyle,
    /// The name of a model.
    Model,
    /// The name of a sound.
    Sound,
    /// The settings of a list of texts.
    Buffer,
    /// A text of such a list, after its place there.
    BufferText,
}

impl Entry {
    /// The first word of its lines.
    pub fn from_word(word: &[u8]) -> Option<Self> {
        Some(match word {
            b"sv.lightstyles" => Self::LightStyle,
            b"sv.model_precache" => Self::Model,
            b"sv.sound_precache" => Self::Sound,
            b"sv.buffer" => Self::Buffer,
            b"sv.bufstr" => Self::BufferText,
            _ => return None,
        })
    }
}

/// Makes a single word of a comment: replaces spaces, everything that isn't visible, and
/// all bytes that aren't ASCII.
pub fn clean_comment(comment: &mut [u8]) {
    for byte in comment {
        if *byte <= b' ' || *byte >= 0x80 {
            *byte = b'_';
        }
    }
}

/// Writes a text to `line` as it is between quotes. The end is missing if the line is too
/// short. One byte always stays free. Returns the length.
pub fn escape(text: &[u8], line: &mut [u8]) -> usize {
    let mut length = 0;
    for &byte in text {
        if length + 2 >= line.len() {
            break;
        }
        let escaped = match byte {
            b'\n' => b'n',
            b'\r' => b'r',
            b'\\' | b'"' => byte,
            _ => {
                line[length] = byte;
                length += 1;
                continue;
            }
        };
        line[length..length + 2].copy_from_slice(&[b'\\', escaped]);
        length += 2;
    }
    length
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_characters_are_escaped() {
        let mut line = [0; 32];
        let length = escape(b"a\n\"b\"\r\\", &mut line);
        assert_eq!(&line[..length], br#"a\n\"b\"\r\\"#);
        assert_eq!(escape(b"123456", &mut line[..6]), 4);
        assert_eq!(escape(b"123\n56", &mut line[..6]), 5);
        assert_eq!(escape(b"12", &mut line[..2]), 0);
    }

    #[test]
    fn a_comment_is_one_word() {
        let mut comment = *b"The \x07Hall\x80 kills:\0";
        clean_comment(&mut comment);
        assert_eq!(&comment, b"The__Hall__kills:_");
    }
}
