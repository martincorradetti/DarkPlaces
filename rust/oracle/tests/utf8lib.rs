//! `utf8lib.c` against its Rust replacement.

use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::utf8lib::*;
use dp_oracle::{Rng, utf8lib::*};

/// Turns UTF-8 on or off. The setting is the same for all threads, so tests that
/// need it have to wait for each other.
fn utf8(on: bool) -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: every test has the lock while it uses the setting.
    unsafe { enable_utf8(on) };
    guard
}

/// Random text: valid characters, color codes, and bytes that aren't valid.
fn text(rng: &mut Rng) -> CString {
    const PARTS: &[&[u8]] = &[
        b"a",
        b"Z",
        b"7",
        b"f",
        b" ",
        b"^",
        b"^",
        b"^^",
        b"^3",
        b"^x",
        b"^x1fA",
        "ß".as_bytes(),
        "大".as_bytes(),
        "\u{e012}".as_bytes(),
        "😀".as_bytes(),
        "\u{10fffe}".as_bytes(),
        "\u{10ffff}".as_bytes(),
        b"\xed\xa0\x80",
        b"\xc0\x80",
        b"\xc1",
        b"\xe0\x80\x80",
        b"\xf0\x80\x80\x80",
        b"\xf4\x90\x80\x80",
        b"\xf5",
        b"\xff\xff\xff\xff",
        b"\x80\x80\x80\x80",
        b"\xc3",
        b"\xe5\xa4",
        b"\xf0\x9f\x98",
        b"\xbf",
    ];
    let mut text = Vec::new();
    // Now and then only a few kinds of parts, so that they repeat.
    let kinds = [PARTS.len(), 3][usize::from(rng.below(4) == 0)];
    let first = rng.below(PARTS.len());
    for _ in 0..rng.below(14) {
        if rng.below(12) == 0 {
            text.push(1 + rng.below(255) as u8);
        }
        text.extend(PARTS[(first + rng.below(kinds)) % PARTS.len()]);
    }
    CString::new(text).unwrap()
}

/// Calls a function that also stores a value. 77 stays if it doesn't.
fn stored<R, V: From<u8>>(call: impl FnOnce(*mut V) -> R) -> (R, V) {
    let mut value = V::from(77);
    (call(&mut value), value)
}

/// Compares everything that measures or searches text.
fn compare_measures(text: &CStr) {
    let t = text.as_ptr();
    // SAFETY: a string, and variables to write to. All positions are in the string
    // or are only used as a limit.
    unsafe {
        assert_eq!(u8_strlen(t), c_u8_strlen(t), "{text:?}");
        for n in (0..text.count_bytes() + 3).chain([1000, usize::MAX]) {
            let case = format!("{text:?} {n}");
            assert_eq!(u8_strnlen(t, n), c_u8_strnlen(t, n), "{case}");
            assert_eq!(u8_bytelen(t, n), c_u8_bytelen(t, n), "{case}");
            assert_eq!(u8_prevbyte(t, n), c_u8_prevbyte(t, n), "{case}");
            assert_eq!(
                stored::<_, usize>(|v| u8_charidx(t, n, v)),
                stored(|v| c_u8_charidx(t, n, v)),
                "{case}"
            );
            assert_eq!(
                u8_charidx(t, n, ptr::null_mut()),
                c_u8_charidx(t, n, ptr::null_mut())
            );
            if n < 1001 {
                assert_eq!(
                    stored::<_, usize>(|v| u8_byteofs(t, n, v)),
                    stored(|v| c_u8_byteofs(t, n, v)),
                    "{case}"
                );
                assert_eq!(
                    u8_byteofs(t, n, ptr::null_mut()),
                    c_u8_byteofs(t, n, ptr::null_mut())
                );
            }
        }
        for n in 0..=text.count_bytes() {
            let mut ends = [ptr::null(); 2];
            assert_eq!(
                u8_getnchar_utf8_enabled(t, &mut ends[0], n),
                c_u8_getnchar_utf8_enabled(t, &mut ends[1], n)
            );
            assert_eq!(ends[0], ends[1], "{text:?} {n}");
            let from = t.add(n);
            assert_eq!(
                u8_getchar_utf8_enabled(from, &mut ends[0]),
                c_u8_getchar_utf8_enabled(from, &mut ends[1])
            );
            assert_eq!(ends[0], ends[1], "{text:?} {n}");
            assert_eq!(
                u8_getchar_utf8_enabled(from, ptr::null_mut()),
                c_u8_getchar_utf8_enabled(from, ptr::null_mut())
            );
            for start in [false, true] {
                let mut valid = [start; 2];
                assert_eq!(
                    u8_COM_StringLengthNoColors(t, n, &mut valid[0]),
                    c_u8_COM_StringLengthNoColors(t, n, &mut valid[1]),
                    "{text:?} {n}"
                );
                assert_eq!(valid[0], valid[1], "{text:?} {n}");
            }
            assert_eq!(
                u8_COM_StringLengthNoColors(from, 0, ptr::null_mut()),
                c_u8_COM_StringLengthNoColors(from, 0, ptr::null_mut()),
            );
        }
    }
}

type Pad = unsafe extern "C" fn(*mut c_char, usize, *const c_char, bool, usize, usize) -> usize;

fn compare_padding(rng: &mut Rng, text: &CStr) {
    let functions: [[Pad; 2]; 2] = [
        [u8_strpad, c_u8_strpad],
        [u8_strpad_colorcodes, c_u8_strpad_colorcodes],
    ];
    let left = rng.below(2) == 0;
    let (smallest, largest) = (rng.below(24), rng.below(24));
    let size = [128, 1 + rng.below(20)][usize::from(rng.below(4) == 0)];
    for pair in functions {
        let [rust, c] = pair.map(|pad| {
            let mut out = [0x55; 128];
            // SAFETY: the buffer has room for `size` bytes, and the text is a string.
            let result = unsafe {
                pad(
                    out.as_mut_ptr(),
                    size,
                    text.as_ptr(),
                    left,
                    smallest,
                    largest,
                )
            };
            (result, out)
        });
        assert_eq!(rust, c, "{text:?} {left} {smallest} {largest} {size}");
    }
}

fn compare_random_text(rng: &mut Rng, cases: usize) {
    for _ in 0..cases {
        let text = text(rng);
        compare_measures(&text);
        for _ in 0..4 {
            compare_padding(rng, &text);
        }
    }
}

#[test]
fn utf8_text_matches() {
    let _guard = utf8(true);
    compare_random_text(&mut Rng(40), 100_000);
}

#[test]
fn other_text_matches() {
    let _guard = utf8(false);
    compare_random_text(&mut Rng(41), 20_000);
}

/// All texts of up to four bytes that matter for the decoder.
#[test]
fn short_text_matches() {
    let _guard = utf8(true);
    let bytes = b"a^\x80\x8f\x90\x9f\xa0\xbf\xc1\xc2\xdf\xe0\xe1\xef\xf0\xf1\xf4\xf5\xff";
    let mut texts = vec![Vec::new()];
    let mut start = 0;
    for _ in 0..4 {
        let end = texts.len();
        for i in start..end {
            for &byte in bytes {
                texts.push([&texts[i], &[byte][..]].concat());
            }
        }
        start = end;
    }
    for text in texts {
        compare_measures(&CString::new(text).unwrap());
    }
}

#[test]
fn characters_match() {
    for on in [false, true] {
        let _guard = utf8(on);
        let numbers = (-0x1000..0x11_1000).chain([c_int::MIN, c_int::MIN + 5, c_int::MAX]);
        for number in numbers {
            for size in 0..6 {
                let (mut rust, mut c) = ([0x55; 16], [0x55; 16]);
                // SAFETY: both buffers have room for this.
                let results = unsafe {
                    [
                        u8_fromchar(number, rust.as_mut_ptr(), size),
                        c_u8_fromchar(number, c.as_mut_ptr(), size),
                    ]
                };
                assert_eq!(results[0], results[1], "{number:#x} {size}");
                assert_eq!(rust, c, "{number:#x} {size}");
            }
            let mut buffer: [c_char; 16] = [0; 16];
            let to = buffer.as_mut_ptr();
            // SAFETY: the buffer has the size that these expect.
            unsafe {
                let rust = stored::<_, usize>(|v| u8_encodech(number, v, to));
                assert_eq!(
                    rust,
                    stored(|v| c_u8_encodech(number, v, to)),
                    "{number:#x}"
                );
            }
        }
    }
}

#[test]
fn case_matches() {
    let mut changed = 0;
    for character in (-1000..0x11_1000).chain([c_int::MIN, c_int::MAX]) {
        // SAFETY: these take any number.
        let (upper, lower) = unsafe { (c_u8_toupper(character), c_u8_tolower(character)) };
        assert_eq!(u8_toupper(character), upper, "{character:#x}");
        assert_eq!(u8_tolower(character), lower, "{character:#x}");
        changed += i32::from(upper != character) + i32::from(lower != character);
    }
    assert_eq!(changed, 1046 + 1038);
}

#[test]
fn tables_and_setting_match() {
    let _guard = utf8(true);
    // SAFETY: the table never changes, and the settings are valid.
    unsafe {
        assert_eq!(u8_quake2utf8map, c_u8_quake2utf8map);
        c_u8_Init();
        u8_Init();
        let [c, rust] = settings();
        assert!(oracle_same_setting(c, rust));
        assert_eq!(size_of_val(&utf8_enable), oracle_setting_size());
        assert_eq!(utf8_enable.integer(), 0);
    }
}

#[cfg(windows)]
#[test]
fn windows_characters_match() {
    let mut rng = Rng(42);
    for case in 0..100_000 {
        let units: Vec<u16> = (0..rng.below(12))
            .map(|_| match rng.below(3) {
                0 => rng.below(0x80) as u16,
                1 => 0xd800 + rng.below(0x800) as u16,
                _ => rng.bits() as u16,
            })
            .chain([0])
            .collect();
        let length = units.len() as c_int - 1;
        let size = rng.below(40) as c_int;
        let (mut rust, mut c) = ([0x55; 64], [0x55; 64]);
        // SAFETY: the texts have this length, and the buffers more than this size.
        unsafe {
            assert_eq!(wstrlen(units.as_ptr()), c_wstrlen(units.as_ptr()));
            assert_eq!(
                towtf8(units.as_ptr(), length, rust.as_mut_ptr(), size),
                c_towtf8(units.as_ptr(), length, c.as_mut_ptr(), size)
            );
        }
        assert_eq!(rust, c, "{units:x?} {size}");

        // Back again, or with bytes that may not be valid.
        let bytes = if case % 2 == 0 {
            // SAFETY: just written, with a terminator.
            unsafe { CStr::from_ptr(rust.as_ptr()) }.to_owned()
        } else {
            text(&mut rng)
        };
        let size = [90, rng.below(8)][usize::from(rng.below(4) == 0)] as c_int;
        let (mut rust, mut c) = ([0x5555_u16; 100], [0x5555_u16; 100]);
        let length = bytes.count_bytes() as c_int;
        // SAFETY: as above; no text is longer than the size.
        let results = unsafe {
            [
                fromwtf8(bytes.as_ptr(), length, rust.as_mut_ptr(), size),
                c_fromwtf8(bytes.as_ptr(), length, c.as_mut_ptr(), size),
            ]
        };
        assert_eq!(results[0], results[1], "{bytes:?} {size}");
        if results[0] < 0 {
            // Only the Rust version ends the text here.
            let end = rust.iter().position(|&unit| unit == 0x5555).unwrap() - 1;
            assert_eq!(rust[end], 0);
            rust[end] = 0x5555;
            assert_eq!(rust[..end], c[..end], "{bytes:?} {size}");
        } else {
            assert_eq!(rust, c, "{bytes:?} {size}");
        }
    }
}
