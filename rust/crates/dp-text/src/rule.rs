//! How QuakeC programs look for texts.

use crate::pattern::{self, Options};

/// How a text is compared with another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Both are the same.
    Whole,
    /// The text starts with the other one.
    Start,
    /// The first place where the text has the other one is its end.
    End,
    /// The text has the other one somewhere.
    Anywhere,
    /// The other one is a pattern, where `*` stands for any characters and `?` for one.
    Pattern,
}

/// How many bytes [`Rule::Whole`] compares.
const COMPARED: usize = 16384;

impl Rule {
    /// Finds the rule that a pattern needs, and what to compare with then. This never chooses
    /// [`Rule::Start`] or [`Rule::Anywhere`], because [`Rule::Pattern`] gives the same results.
    /// But a `*` alone is only the end of a text without characters.
    pub fn detect(pattern: &[u8]) -> (Self, &[u8]) {
        if pattern.contains(&b'?') {
            return (Self::Pattern, pattern);
        }
        match pattern.split_first() {
            Some((b'*', rest)) if !rest.contains(&b'*') => (Self::End, rest),
            _ if pattern.contains(&b'*') => (Self::Pattern, pattern),
            _ => (Self::Whole, pattern),
        }
    }

    /// Whether a text fits.
    pub fn applies(self, text: &[u8], other: &[u8]) -> bool {
        let start = |x: &[u8]| x.len().min(COMPARED);
        match self {
            Self::Whole => text[..start(text)] == other[..start(other)],
            Self::Start => text.starts_with(other),
            Self::End => find(text, other).is_some_and(|x| x + other.len() == text.len()),
            Self::Anywhere => find(text, other).is_some(),
            Self::Pattern => matches(text, other),
        }
    }
}

/// Whether a pattern, in which `*` and `?` stand for any characters, describes a whole text.
pub fn matches(text: &[u8], pattern: &[u8]) -> bool {
    let options = Options {
        ignore_case: false,
        separators: b"",
        at_least_one: false,
    };
    pattern::matches(text, pattern, options)
}

/// The first place where a text has another one.
fn find(text: &[u8], other: &[u8]) -> Option<usize> {
    let Some((&first, _)) = other.split_first() else {
        return Some(0);
    };
    let mut start = 0;
    loop {
        start += text[start..].iter().position(|&x| x == first)?;
        if text[start..].starts_with(other) {
            return Some(start);
        }
        start += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(text: &str, pattern: &str) -> bool {
        let (rule, other) = Rule::detect(pattern.as_bytes());
        rule.applies(text.as_bytes(), other)
    }

    #[test]
    fn patterns_need_different_rules() {
        assert_eq!(Rule::detect(b"cl_fov"), (Rule::Whole, &b"cl_fov"[..]));
        assert_eq!(Rule::detect(b"*_fov"), (Rule::End, &b"_fov"[..]));
        assert_eq!(Rule::detect(b"cl_*"), (Rule::Pattern, &b"cl_*"[..]));
        assert_eq!(Rule::detect(b"*_f?v"), (Rule::Pattern, &b"*_f?v"[..]));
        assert_eq!(Rule::detect(b"*_*"), (Rule::Pattern, &b"*_*"[..]));
    }

    #[test]
    fn detected_rules_apply() {
        assert!(check("cl_fov", "cl_fov") && !check("cl_fovx", "cl_fov"));
        assert!(check("cl_fov", "cl_*") && !check("r_fov", "cl_*"));
        assert!(check("cl_fov", "*_fov") && !check("cl_fovx", "*_fov"));
        assert!(check("cl_fov", "*_*") && !check("fov", "*_*"));
    }

    #[test]
    fn only_the_first_place_counts_for_the_end() {
        assert!(!check("a_a_", "*_"));
        assert!(check("", "*") && !check("a", "*"));
    }

    #[test]
    fn places_are_found() {
        assert_eq!(find(b"aab", b"ab"), Some(1));
        assert_eq!(find(b"aab", b"b"), Some(2));
        assert_eq!(find(b"aab", b""), Some(0));
        assert_eq!(find(b"aa", b"aab"), None);
        assert_eq!(find(b"", b"a"), None);
    }
}
