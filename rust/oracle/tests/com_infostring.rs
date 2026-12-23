//! `com_infostring.c` against its Rust replacement: results, whole buffers and
//! console messages.

use std::ffi::{CString, c_char};
use std::ptr::null;

use dp_ffi::com_infostring::*;
use dp_oracle::{Rng, com_infostring::*, console};

/// Zeros after the string. The C functions can step over the terminator, and
/// then stop at the next one.
const SPACE: usize = 600;

/// Mostly words from a small set, so that keys repeat and are parts of others.
fn word(rng: &mut Rng) -> &'static str {
    const WORDS: [&str; 16] = [
        "name",
        "names",
        "na",
        "n",
        "team",
        "*ip",
        "",
        "x",
        "1",
        "red",
        "a b",
        "\u{e9}",
        "a\\b",
        "say\"",
        "topcolor",
        "192.168.100.200:26000",
    ];
    WORDS[match rng.below(8) {
        0 => rng.below(WORDS.len()),
        _ => rng.below(6),
    }]
}

fn info(rng: &mut Rng) -> Vec<u8> {
    let mut text = String::new();
    for _ in 0..rng.below(12) {
        // Now and then without the separator, which makes it corrupt.
        if rng.below(20) > 0 {
            text.push('\\');
        }
        text.push_str(word(rng));
    }
    let mut buffer = text.into_bytes();
    buffer.resize(SPACE, 0);
    buffer
}

fn pointer(text: &Option<CString>) -> *const c_char {
    text.as_ref().map_or(null(), |text| text.as_ptr())
}

fn argument(rng: &mut Rng) -> Option<CString> {
    (rng.below(50) > 0).then(|| CString::new(word(rng)).unwrap())
}

#[test]
fn lookups_match() {
    let mut rng = Rng(13);
    let mut found = 0;
    for case in 0..300_000 {
        let (info, key) = (info(&mut rng), argument(&mut rng));
        let size = [0, 1, 2, 3, 100][rng.below(5)];
        let run = |rust: bool| {
            let mut value = [b'?'; 100];
            let f = if rust {
                InfoString_GetValue
            } else {
                c_InfoString_GetValue
            };
            // SAFETY: the strings are terminated, and `size` is at most 100.
            let len = unsafe {
                f(
                    info.as_ptr().cast(),
                    pointer(&key),
                    value.as_mut_ptr().cast(),
                    size,
                )
            };
            (len, value[..len + 1].to_vec(), console())
        };
        let expected = run(false);
        assert_eq!(run(true), expected, "case {case}");
        found += usize::from(expected.0 > 0);
    }
    assert!(found > 10_000, "{found}");
}

#[test]
fn changes_match() {
    let mut rng = Rng(14);
    let (mut changed, mut full) = (0, 0);
    for case in 0..300_000 {
        let info = info(&mut rng);
        let len = info.iter().position(|&byte| byte == 0).unwrap();
        let (key, value) = (argument(&mut rng), argument(&mut rng));
        let size = match rng.below(2) {
            0 => SPACE,
            _ => len + 1 + rng.below(20),
        };
        let run = |rust: bool| {
            let mut info = info.clone();
            let f = if rust {
                InfoString_SetValue
            } else {
                c_InfoString_SetValue
            };
            // SAFETY: the strings are terminated, and `size` is at most SPACE.
            unsafe {
                f(
                    info.as_mut_ptr().cast(),
                    size,
                    pointer(&key),
                    pointer(&value),
                )
            };
            // What is left after the terminator doesn't matter.
            info.truncate(info.iter().position(|&byte| byte == 0).unwrap());
            (info, console())
        };
        let expected = run(false);
        assert_eq!(run(true), expected, "case {case}");
        changed += usize::from(expected.0 != info[..len]);
        full += usize::from(expected.1.starts_with(b"InfoString_SetValue: no room"));
    }
    assert!(changed > 100_000 && full > 10_000, "{changed} {full}");
}

#[test]
fn printed_strings_match() {
    let mut rng = Rng(15);
    let long = [
        b"\\",
        &[b'k'; 20_000][..],
        b"\\",
        &[b'v'; 16_384],
        b"\\\\\0",
    ]
    .concat();
    let texts = (0..100_000).map(|_| info(&mut rng)).chain([long]);
    let mut corrupt = 0;
    for (case, mut text) in texts.enumerate() {
        // SAFETY: the string is terminated, and neither function changes it.
        let expected = unsafe {
            c_InfoString_Print(text.as_mut_ptr().cast());
            console()
        };
        // SAFETY: as above.
        unsafe { InfoString_Print(text.as_mut_ptr().cast()) };
        assert!(console() == expected, "case {case}");
        corrupt += usize::from(expected.ends_with(b"corrupt string\n"));
    }
    assert!((10_000..90_000).contains(&corrupt), "{corrupt}");
}
