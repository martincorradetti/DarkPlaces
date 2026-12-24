//! Demos: files with the messages that a client got, to watch them again.
//!
//! Derived from `sv_demo.c` and `cl_demo.c`. A demo starts with a line that has the number of
//! the music, or -1. Each message follows after a [`header`].

type Vec3 = [f32; 3];

/// In the size of a message: it is one of the client, not of the server.
pub const FROM_CLIENT: u32 = 1 << 31;

/// `svc_disconnect`, the message at the end of a demo.
pub const END: u8 = 2;
/// `svc_stufftext`: commands for the client follow, and a zero.
const COMMANDS: u8 = 9;

/// What comes before a message in a demo: its size, and where the player looks.
pub fn header(size: i32, from_client: bool, angles: Vec3) -> [u8; 16] {
    let kind = if from_client { FROM_CLIENT } else { 0 };
    let mut header = [0; 16];
    header[..4].copy_from_slice(&(size as u32 | kind).to_le_bytes());
    for (bytes, angle) in header[4..].chunks_exact_mut(4).zip(angles) {
        bytes.copy_from_slice(&angle.to_le_bytes());
    }
    header
}

/// The longest message of [`whose`], without the name.
pub const WHOSE: usize = 64;

/// Writes a message that does nothing, but tells programs who has seen all this. `None` if
/// there isn't enough space.
pub fn whose<'a>(name: &[u8], message: &'a mut [u8]) -> Option<&'a [u8]> {
    let parts: [&[u8]; 4] = [
        &[COMMANDS],
        b"\n// this demo contains the point of view of: ",
        name,
        b"\n\0",
    ];
    let mut length = 0;
    for part in parts {
        let end = length + part.len();
        message.get_mut(length..end)?.copy_from_slice(part);
        length = end;
    }
    Some(&message[..length])
}

/// Reads the first line of a demo, which is the number of the music. Anything that isn't a
/// digit also counts, as a digit with another value. `next` returns `None` at the end.
pub fn track(mut next: impl FnMut() -> Option<u8>) -> i32 {
    let (mut track, mut is_negative) = (0_i32, false);
    while let Some(byte) = next().filter(|&byte| byte != b'\n') {
        if byte == b'-' {
            is_negative = true;
        } else {
            let digit = i32::from(byte) - i32::from(b'0');
            track = track.wrapping_mul(10).wrapping_add(digit);
        }
    }
    if is_negative {
        track.wrapping_neg()
    } else {
        track
    }
}

/// The messages of a whole demo, without its first line.
pub fn messages(demo: &[u8]) -> &[u8] {
    let line = demo.iter().position(|&byte| byte == b'\n');
    line.map_or(&[], |end| &demo[end + 1..])
}

/// Reads where the player looks. A number that isn't complete has the end of the one before
/// it, or zeros.
pub fn angles(bytes: &[u8]) -> Vec3 {
    let mut value = [0; 4];
    let mut rest = bytes;
    [(); 3].map(|()| {
        let (bytes, after) = rest.split_at(rest.len().min(4));
        value[..bytes.len()].copy_from_slice(bytes);
        rest = after;
        f32::from_le_bytes(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_have_the_size_and_the_angles() {
        let angles = [1.0, -2.0, 0.5];
        let expected = [
            0x34, 0x12, 0, 0, 0, 0, 0x80, 0x3f, 0, 0, 0, 0xc0, 0, 0, 0, 0x3f,
        ];
        assert_eq!(header(0x1234, false, angles), expected);
        assert_eq!(header(0x1234, true, angles)[..4], [0x34, 0x12, 0, 0x80]);
    }

    #[test]
    fn demos_say_whose_they_are() {
        let mut message = [0xff; WHOSE + 2];
        let text = b"\x09\n// this demo contains the point of view of: me\n\0";
        assert_eq!(whose(b"me", &mut message), Some(&text[..]));
        assert_eq!(whose(&[b'a'; 30], &mut message), None);
    }

    #[test]
    fn the_music_is_in_the_first_line() {
        let read = |text: &[u8]| {
            let mut bytes = text.iter().copied();
            (track(|| bytes.next()), bytes.count())
        };
        assert_eq!(read(b"-1\n99"), (-1, 2));
        assert_eq!(read(b"12\n"), (12, 0));
        assert_eq!(read(b"1\r\n"), (10 - 35, 0));
        assert_eq!(read(b"7-0"), (-70, 0));
        assert_eq!(read(b"\n\n"), (0, 1));
        assert_eq!(messages(b"-1\nabc\n"), b"abc\n");
        assert_eq!(messages(b"-1"), b"");
    }

    #[test]
    fn angles_are_read_as_they_were_written() {
        let expected = [90.0, -45.5, 0.0];
        let bytes = &header(1, false, expected)[4..];
        assert_eq!(angles(bytes), expected);
        assert_eq!(angles(&bytes[..4]), [90.0; 3]);
        assert_eq!(angles(&[]), [0.0; 3]);
    }
}
