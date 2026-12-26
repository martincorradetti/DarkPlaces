//! The description of a file in a ZIP archive.

/// The size of a description without the name and the extra data behind it.
pub const DESCRIPTION: usize = 30;

/// Where the contents of a file are, counted from the start of its description. `None` if this isn't
/// one. Sizes from 32,768 on count as negative, as in C.
pub fn contents(description: &[u8; DESCRIPTION]) -> Option<i64> {
    let number = |place| {
        i64::from(i16::from_le_bytes([
            description[place],
            description[place + 1],
        ]))
    };
    description
        .starts_with(b"PK\x03\x04")
        .then(|| DESCRIPTION as i64 + number(26) + number(28))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_left_out() {
        let mut description = [0; DESCRIPTION];
        assert_eq!(contents(&description), None);
        description[..4].copy_from_slice(b"PK\x03\x04");
        assert_eq!(contents(&description), Some(30));
        description[26..].copy_from_slice(&[3, 1, 0, 2]);
        assert_eq!(contents(&description), Some(30 + 259 + 512));
        description[29] = 0xff;
        assert_eq!(contents(&description), Some(30 + 259 - 256));
    }
}
