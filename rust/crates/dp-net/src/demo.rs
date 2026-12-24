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
}
