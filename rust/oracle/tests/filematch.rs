//! `filematch.c` against its Rust replacement.

use std::ffi::{CStr, CString};
use std::mem::MaybeUninit;

use dp_ffi::filematch::*;
use dp_oracle::{Rng, com_ents4::oracle_allocations, filematch::*};

/// All strings of up to `length` characters from an alphabet.
fn all_strings(alphabet: &[u8], length: usize) -> Vec<CString> {
    let mut all = vec![Vec::new()];
    let mut start = 0;
    for _ in 0..length {
        let end = all.len();
        for i in start..end {
            for &c in alphabet {
                all.push([&all[i], &[c][..]].concat());
            }
        }
        start = end;
    }
    all.into_iter().map(|s| CString::new(s).unwrap()).collect()
}

/// Compares the two versions, with all options. Returns how often it matches.
fn compare(text: &CStr, pattern: &CStr, separators: &CStr) -> i32 {
    let (t, p, s) = (text.as_ptr(), pattern.as_ptr(), separators.as_ptr());
    let mut matches = 0;
    for ignore_case in [0, 1] {
        for at_least_one in [false, true] {
            // SAFETY: all of them are strings.
            let [c, rust] = unsafe {
                [
                    c_matchpattern_with_separator(t, p, ignore_case, s, at_least_one),
                    matchpattern_with_separator(t, p, ignore_case, s, at_least_one),
                ]
            };
            assert_eq!(rust, c, "{text:?} {pattern:?} {ignore_case} {at_least_one}");
            matches += c;
        }
    }
    matches
}

#[test]
fn all_short_patterns_match() {
    let texts = all_strings(b"aB/", 5);
    let patterns = all_strings(b"ab/*?", 5);
    let mut matches = 0_i64;
    for text in &texts {
        for pattern in &patterns {
            matches += i64::from(compare(text, pattern, c"/\\:"));
        }
    }
    assert!(matches > 100_000, "{matches}");
}

#[test]
fn longer_patterns_match() {
    let mut rng = Rng(36);
    let mut matches = 0;
    for _ in 0..300_000 {
        let mut string = |alphabet: &[u8], length: usize| {
            let length = rng.below(length);
            let bytes: Vec<u8> = (0..length)
                .map(|_| alphabet[rng.below(alphabet.len())])
                .collect();
            CString::new(bytes).unwrap()
        };
        let text = string(b"aaabbA/\\:.\xc4\xe4", 24);
        let pattern = string(b"aaabB**?/.\xc4", 10);
        let separators = string(b"/\\:.b", 4);
        matches += compare(&text, &pattern, &separators);
        // SAFETY: both are strings.
        let [c, rust] = unsafe {
            [
                c_matchpattern(text.as_ptr(), pattern.as_ptr(), 1),
                matchpattern(text.as_ptr(), pattern.as_ptr(), 1),
            ]
        };
        assert_eq!(rust, c);
    }
    assert!(matches > 10_000, "{matches}");
}

type Init = unsafe extern "C" fn(*mut List);

fn empty(init: Init) -> List {
    let mut list = MaybeUninit::uninit();
    // SAFETY: makes a valid list.
    unsafe {
        init(list.as_mut_ptr());
        list.assume_init()
    }
}

fn strings(list: &List) -> Vec<Vec<u8>> {
    // SAFETY: the list is valid.
    let length = unsafe { oracle_list_length(list) };
    let string = |i| {
        // SAFETY: the list is valid, and longer than this.
        let string = unsafe { CStr::from_ptr(oracle_list_string(list, i)) };
        string.to_bytes().to_vec()
    };
    (0..length).map(string).collect()
}

fn lowercase(strings: &[Vec<u8>]) -> Vec<Vec<u8>> {
    strings.iter().map(|s| s.to_ascii_lowercase()).collect()
}

#[test]
fn lists_match() {
    let mut rng = Rng(37);
    // SAFETY: only counts.
    let before = unsafe { oracle_allocations() };
    for case in 0..2_000 {
        let (mut c, mut rust) = (empty(c_stringlistinit), empty(stringlistinit));
        let count = match case {
            0 => 10_000,
            _ => rng.below(40),
        };
        let mut added = Vec::new();
        for _ in 0..count {
            let bytes: Vec<u8> = (0..rng.below(4))
                .map(|_| b"abAB_\xc4\xe4"[rng.below(7)])
                .collect();
            let string = CString::new(bytes).unwrap();
            // SAFETY: a list and a string.
            unsafe {
                c_stringlistappend(&mut c, string.as_ptr());
                stringlistappend(&mut rust, string.as_ptr());
            }
            added.push(string.into_bytes());
        }
        assert_eq!(strings(&rust), added);
        let uniq = rng.below(2) == 0;
        // SAFETY: both are lists.
        unsafe {
            c_stringlistsort(&mut c, uniq);
            stringlistsort(&mut rust, uniq);
        }
        // Which of the strings that only differ in case comes first depends on the
        // C library, so these can differ. For the Rust version it is defined.
        let (c_sorted, rust_sorted) = (strings(&c), strings(&rust));
        assert_eq!(lowercase(&rust_sorted), lowercase(&c_sorted), "case {case}");
        added.sort_by_key(|s| s.to_ascii_lowercase());
        if uniq {
            added.dedup_by_key(|s| s.to_ascii_lowercase());
        }
        assert_eq!(rust_sorted, added);
        // SAFETY: both are lists. A list can be used again after it was freed.
        unsafe {
            c_stringlistfreecontents(&mut c);
            stringlistfreecontents(&mut rust);
            assert!(strings(&rust).is_empty());
            stringlistfreecontents(&mut rust);
            assert_eq!(oracle_allocations(), before);
        }
    }
}

#[test]
fn directories_match() {
    let root = std::env::temp_dir().join(format!("dp-oracle-{}", std::process::id()));
    std::fs::create_dir_all(root.join("maps/old ones")).unwrap();
    // The last two take two 16 bit characters on Windows, or none that it knows.
    for name in [
        "maps/a.bsp",
        "maps/B.BSP",
        "maps/größe.txt",
        "maps/大.lit",
        "maps/😀.map",
    ] {
        std::fs::write(root.join(name), name).unwrap();
    }
    let base = CString::new(format!("{}/", root.display())).unwrap();
    for (path, expected) in [
        (c"", 1),
        (c"maps/", 6),
        (c"maps/old ones/", 0),
        (c"missing/", 0),
    ] {
        let (mut c, mut rust) = (empty(c_stringlistinit), empty(stringlistinit));
        // SAFETY: lists and strings.
        unsafe {
            c_listdirectory(&mut c, base.as_ptr(), path.as_ptr());
            listdirectory(&mut rust, base.as_ptr(), path.as_ptr());
        }
        assert_eq!(strings(&rust), strings(&c), "{path:?}");
        assert_eq!(strings(&rust).len(), expected);
        // SAFETY: as above.
        unsafe {
            c_stringlistfreecontents(&mut c);
            stringlistfreecontents(&mut rust);
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
