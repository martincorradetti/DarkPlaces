//! Names and values of settings.

/// Whether a name begins with a text, where ASCII letters are equal to their counterpart in
/// the other case.
pub fn begins_with(name: &[u8], text: &[u8]) -> bool {
    (name.get(..text.len())).is_some_and(|start| start.eq_ignore_ascii_case(text))
}

/// Where each word of a value starts, such as the numbers of a vector.
pub fn words(value: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let is_space = |place: usize| b" \t\r\n".contains(&value[place]);
    (0..value.len()).filter(move |&i| !is_space(i) && (i == 0 || is_space(i - 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beginnings_have_any_case() {
        assert!(begins_with(b"sv_Cheats", b"SV_c"));
        assert!(begins_with(b"sv_cheats", b""));
        assert!(!begins_with(b"sv", b"sv_"));
        assert!(!begins_with(b"sv_cheats", b"v_"));
        assert!(!begins_with(b"sv\xC4", b"sv\xE4"));
    }

    #[test]
    fn words_are_found() {
        assert!(words(b"1 -2\t\r\n 3.5x").eq([0, 2, 8]));
        assert!(words(b"  12  ").eq([2]));
        assert!(words(b" \n").eq([]));
        assert!(words(b"").eq([]));
        assert!(words(b"a\x0Bb").eq([0]));
    }
}
