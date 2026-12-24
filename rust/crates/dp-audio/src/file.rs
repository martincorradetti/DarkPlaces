//! Which files a sound can be in.

use core::ffi::CStr;

/// The longest name of a sound, in bytes.
pub const MAX_NAME: usize = 127;

const FOLDER: &[u8] = b"sound/";

/// What a file has to be, going by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A WAV file.
    Wave,
    /// An Ogg Vorbis file.
    Ogg,
    /// Anything else can only be a music module.
    Module,
}

/// Tries the files that a sound can be in, until `load` returns true for one of them.
/// Returns whether there was one.
///
/// If the name doesn't start with `sound/`, the file in that folder is tried first. In
/// place of each WAV file, there can be an Ogg file. Only the first [`MAX_NAME`] bytes of
/// the name count.
pub fn find(name: &[u8], mut load: impl FnMut(Kind, &CStr) -> bool) -> bool {
    let name = &name[..name.len().min(MAX_NAME)];
    let in_folder = name
        .get(..FOLDER.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(FOLDER));
    (!in_folder && find_in(FOLDER, name, &mut load)) || find_in(b"", name, &mut load)
}

/// Tries the file with this name in a folder, and the Ogg file in place of a WAV file.
fn find_in(folder: &[u8], name: &[u8], load: &mut impl FnMut(Kind, &CStr) -> bool) -> bool {
    // The rest stays zero, which terminates the name.
    let mut buffer = [0; FOLDER.len() + MAX_NAME + 1];
    let length = folder.len() + name.len();
    buffer[..folder.len()].copy_from_slice(folder);
    buffer[folder.len()..length].copy_from_slice(name);

    let mut attempt = |kind, file: &[u8]| {
        CStr::from_bytes_until_nul(file).is_ok_and(|file| !file.is_empty() && load(kind, file))
    };
    let extension = length.checked_sub(4).map(|dot| &buffer[dot..length]);
    match extension {
        Some(extension) if extension.eq_ignore_ascii_case(b".wav") => {
            attempt(Kind::Wave, &buffer) || {
                buffer[length - 3..length].copy_from_slice(b"ogg");
                attempt(Kind::Ogg, &buffer)
            }
        }
        Some(extension) if extension.eq_ignore_ascii_case(b".ogg") => attempt(Kind::Ogg, &buffer),
        _ => attempt(Kind::Module, &buffer),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files that are tried if there is none.
    fn attempts(name: &[u8]) -> Vec<(Kind, String)> {
        let mut attempts = Vec::new();
        assert!(!find(name, |kind, file| {
            attempts.push((kind, file.to_str().unwrap().to_owned()));
            false
        }));
        attempts
    }

    #[test]
    fn every_place_is_tried() {
        let expect = |name: &str, expected: &[(Kind, &str)]| {
            let attempts = attempts(name.as_bytes());
            let attempts: Vec<_> = attempts.iter().map(|(k, f)| (*k, f.as_str())).collect();
            assert_eq!(attempts, expected, "{name}");
        };
        use Kind::{Module, Ogg, Wave};
        expect(
            "a.WAV",
            &[
                (Wave, "sound/a.WAV"),
                (Ogg, "sound/a.ogg"),
                (Wave, "a.WAV"),
                (Ogg, "a.ogg"),
            ],
        );
        expect("a.ogg", &[(Ogg, "sound/a.ogg"), (Ogg, "a.ogg")]);
        expect(
            "Sound/a.wav",
            &[(Wave, "Sound/a.wav"), (Ogg, "Sound/a.ogg")],
        );
        expect("wav", &[(Module, "sound/wav"), (Module, "wav")]);
        expect("", &[(Module, "sound/")]);
    }

    #[test]
    fn it_stops_at_the_first_file() {
        let mut count = 0;
        assert!(find(b"a.wav", |kind, _| {
            count += 1;
            kind == Kind::Ogg
        }));
        assert_eq!(count, 2);
    }

    #[test]
    fn long_names_fit() {
        let name = [b'x'; 200];
        assert_eq!(attempts(&name)[0].1.len(), 133);
        assert_eq!(attempts(&name)[1].1.len(), 127);
    }
}
