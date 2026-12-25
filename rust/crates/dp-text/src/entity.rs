//! Entities of maps and saved games as text, and when their numbers are used again.
//!
//! Derived from `prvm_edict.c`. An entity is a list of names and values between braces.

/// Whether a field is a part of a vector, such as `origin_x`, which is shown with the vector.
pub fn is_component(name: &[u8]) -> bool {
    matches!(name, [_, .., b'_', b'x'..=b'z'] | [b'_', b'x'..=b'z'])
}

/// Whether a field isn't saved: parts of vectors, but also all other names that end with an
/// underscore and one more byte. Some games rely on that.
pub fn is_unsaved(name: &[u8]) -> bool {
    matches!(name, [.., b'_', _])
}

/// The parts of a name or value that a list shows, where only 256 bytes fit.
pub fn shortened(text: &[u8]) -> [&[u8]; 2] {
    match text.split_at_checked(256) {
        Some((start, [_, ..])) => [start, b"..."],
        _ => [text, b""],
    }
}

/// The text that is meant by one with backslashes. `n` and `r` after them are line breaks. One
/// at the end stays.
pub fn unescape(text: &[u8]) -> impl Iterator<Item = u8> + '_ {
    let mut place = 0;
    core::iter::from_fn(move || {
        let mut byte = *text.get(place)?;
        place += 1;
        if byte == b'\\' {
            if let Some(&next) = text.get(place) {
                place += 1;
                byte = match next {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    _ => next,
                };
            }
        }
        Some(byte)
    })
}

/// Which numbers of entities can be used again. Clients would mistake a new entity for the one
/// that had the number a moment ago.
#[derive(Clone, Copy, Debug)]
pub struct Reuse {
    /// The time now, in seconds.
    pub now: f64,
    /// When the program was loaded.
    pub start: f64,
    /// How long after that numbers are used again at once.
    pub free_time: f32,
    /// Whether even then this isn't possible in the frame in which the entity was freed.
    pub never_in_frame: bool,
    /// If this is the time now, all numbers can be used. The entities of a map are being made.
    pub always_at: f64,
}

impl Reuse {
    /// Whether the number of an entity can be used again that was freed at this time.
    pub fn allows(&self, freed: f64) -> bool {
        if self.always_at == self.now {
            return true;
        }
        if self.never_in_frame && self.now <= freed + 0.1 {
            return false;
        }
        freed < self.start + f64::from(self.free_time) || self.now > freed + 1.0
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn names_are_sorted_out() {
        assert!(is_component(b"origin_x") && is_component(b"_z"));
        assert!(!is_component(b"origin_w") && !is_component(b"x") && !is_component(b"originx"));
        assert!(is_unsaved(b"origin_w") && is_unsaved(b"_z") && is_unsaved(b"__"));
        assert!(!is_unsaved(b"_") && !is_unsaved(b"") && !is_unsaved(b"a_bc"));
    }

    #[test]
    fn long_texts_are_cut() {
        let text = [b'a'; 257];
        assert_eq!(shortened(&text), [&text[..256], b"..."]);
        assert_eq!(shortened(&text[1..]), [&text[1..], b""]);
    }

    #[test]
    fn backslashes_are_removed() {
        let read = |text| unescape(text).collect::<Vec<_>>();
        assert_eq!(read(br#"a\nb\r\\n\"\"#), b"a\nb\r\\n\"\\");
        assert_eq!(read(b""), b"");
    }

    #[test]
    fn numbers_wait() {
        let reuse = Reuse {
            now: 10.0,
            start: 5.0,
            free_time: 2.0,
            never_in_frame: true,
            always_at: 0.0,
        };
        assert!(reuse.allows(6.9) && reuse.allows(8.9));
        assert!(!reuse.allows(9.0) && !reuse.allows(10.0));
        // Freed exactly when the time after the start ends.
        assert!(!Reuse { now: 7.5, ..reuse }.allows(7.0));
        assert!(Reuse { now: 7.5, ..reuse }.allows(6.9));
        let started = Reuse {
            start: 9.0,
            ..reuse
        };
        assert!(started.allows(9.5) && !started.allows(9.95));
        assert!(
            Reuse {
                never_in_frame: false,
                ..started
            }
            .allows(9.95)
        );
        assert!(
            Reuse {
                always_at: 10.0,
                ..reuse
            }
            .allows(10.0)
        );
    }
}
