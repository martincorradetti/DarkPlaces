//! File name patterns.

/// How a [pattern](matches) is applied.
#[derive(Clone, Copy, Debug)]
pub struct Options<'a> {
    /// Treat ASCII letters as equal to their counterpart in the other case.
    pub ignore_case: bool,
    /// Characters that `*` and `?` don't stand for.
    pub separators: &'a [u8],
    /// Whether `*` stands for at least one character.
    pub at_least_one: bool,
}

/// Whether a pattern describes a whole text. `?` stands for one character and `*`
/// for any number of them, but neither for separators.
pub fn matches(text: &[u8], pattern: &[u8], options: Options) -> bool {
    let is_wild = |c: Option<&u8>| c.is_some_and(|c| !options.separators.contains(c));
    let (mut at, mut next) = (0, 0);
    // Where the pattern goes on after the latest `*`, and where that ends in the
    // text. If the rest doesn't match, it takes one more character. Trying an
    // earlier `*` again would be pointless, because the latest one can take any
    // characters that the earlier one could.
    let mut star = None;
    loop {
        let matched = match pattern.get(next) {
            Some(b'*') => {
                let taken = !options.at_least_one || is_wild(text.get(at));
                if taken {
                    at += usize::from(options.at_least_one);
                    star = Some((next + 1, at));
                }
                taken
            }
            Some(b'?') => {
                let matched = is_wild(text.get(at));
                at += 1;
                matched
            }
            Some(c) => {
                let matched = text
                    .get(at)
                    .is_some_and(|t| t == c || options.ignore_case && t.eq_ignore_ascii_case(c));
                at += 1;
                matched
            }
            None if at == text.len() => return true,
            None => false,
        };
        if matched {
            next += 1;
            continue;
        }
        let Some((after, end)) = star.filter(|&(_, end)| is_wild(text.get(end))) else {
            return false;
        };
        (next, at) = (after, end + 1);
        star = Some((after, at));
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    fn check(text: &str, pattern: &str) -> bool {
        let options = Options {
            ignore_case: true,
            separators: b"/\\:",
            at_least_one: false,
        };
        matches(text.as_bytes(), pattern.as_bytes(), options)
    }

    #[test]
    fn wildcards_stop_at_separators() {
        assert!(check("maps/E1M1.bsp", "maps/*.BSP"));
        assert!(check("maps/e1m1.bsp", "*/e?m?.*"));
        assert!(!check("maps/old/e1m1.bsp", "maps/*.bsp"));
        assert!(!check("a/b", "a?b"));
        assert!(check("", "*") && !check("", "?") && !check("a", ""));
    }

    #[test]
    fn many_wildcards_are_quick() {
        let text = "a".repeat(5_000);
        assert!(!check(&text, &("*a".repeat(50) + "b")));
    }
}
