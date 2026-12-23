//! How numbers are stored in network messages.

/// A version of the network protocol (`protocolversion_t`), by its number inside
/// the engine. The numbers that are sent are in [`crate::protocol`].
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Protocol(pub i32);

#[allow(missing_docs, reason = "named like in common.h, which describes them")]
impl Protocol {
    pub const UNKNOWN: Self = Self(0);
    pub const DARKPLACES8: Self = Self(1);
    pub const DARKPLACES7: Self = Self(2);
    pub const DARKPLACES6: Self = Self(3);
    pub const DARKPLACES5: Self = Self(4);
    pub const DARKPLACES4: Self = Self(5);
    pub const DARKPLACES3: Self = Self(6);
    pub const DARKPLACES2: Self = Self(7);
    pub const DARKPLACES1: Self = Self(8);
    /// This and all later ones are other versions of Quake's protocol.
    pub const QUAKEDP: Self = Self(9);
    pub const NEHAHRAMOVIE: Self = Self(10);
    pub const QUAKE: Self = Self(11);
    pub const QUAKEWORLD: Self = Self(12);
    pub const NEHAHRABJP: Self = Self(13);
    pub const NEHAHRABJP2: Self = Self(14);
    pub const NEHAHRABJP3: Self = Self(15);
}

impl Protocol {
    /// How it stores positions.
    pub fn coordinates(self) -> Coordinates {
        if self >= Self::QUAKEDP && self <= Self::NEHAHRABJP3 {
            Coordinates::Eighths
        } else if self >= Self::DARKPLACES4 && self <= Self::DARKPLACES2 {
            Coordinates::Whole
        } else {
            Coordinates::Float
        }
    }

    /// Whether it stores angles in one byte instead of two.
    pub fn has_byte_angles(self) -> bool {
        self >= Self::DARKPLACES4 && self <= Self::NEHAHRABJP3
    }
}

/// Which protocols put more than entities into their frames (see [`crate::frame5`]).
/// QuakeWorld and those of other engines never have such frames, but C's lists are like this.
impl Protocol {
    /// Whether changed stats come in front of the entities.
    pub fn has_stats_in_frames(self) -> bool {
        self <= Self::DARKPLACES6 || self == Self::QUAKEWORLD
    }

    /// Whether the number of the player's last movement comes with the entities.
    pub fn has_moves_in_frames(self) -> bool {
        self <= Self::DARKPLACES7 || self >= Self::QUAKEWORLD
    }
}

/// How positions are stored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Coordinates {
    /// In 16 bits, as a multiple of 1/8.
    Eighths,
    /// In 16 bits, without a fraction.
    Whole,
    /// In 32 bits, unchanged.
    Float,
}

/// The nearest whole number, with halves away from zero. The smallest number if
/// it doesn't fit, as on x86: the low bits, which are sent, are zeros then.
fn round(x: f64) -> i32 {
    let x = if x > 0.0 { x + 0.5 } else { x - 0.5 };
    if x > -2_147_483_649.0 && x < 2_147_483_648.0 {
        x as i32
    } else {
        i32::MIN
    }
}

/// A position as a multiple of 1/8.
pub fn eighths(x: f32) -> i16 {
    round(f64::from(x * 8.0)) as i16
}

/// The opposite of [`eighths`].
pub fn from_eighths(x: i16) -> f32 {
    f32::from(x) / 8.0
}

/// A position without its fraction.
pub fn whole(x: f32) -> i16 {
    round(f64::from(x)) as i16
}

/// Degrees as a part of 256.
pub fn byte_angle(degrees: f32) -> u8 {
    round(f64::from(degrees) * (256.0 / 360.0)) as u8
}

/// The opposite of [`byte_angle`], from -180 up to 180.
pub fn from_byte_angle(angle: i8) -> f32 {
    f32::from(angle) * (360.0 / 256.0)
}

/// Degrees as a part of 65536.
pub fn short_angle(degrees: f32) -> i16 {
    round(f64::from(degrees) * (65536.0 / 360.0)) as i16
}

/// The opposite of [`short_angle`], from -180 up to 180.
pub fn from_short_angle(angle: i16) -> f32 {
    f32::from(angle) * (360.0 / 65536.0)
}

/// Reads a message. Behind its end, everything is -1.
#[derive(Debug)]
pub struct Reader<'a> {
    /// The entire message.
    pub bytes: &'a [u8],
    /// Where the next byte is read.
    pub position: usize,
    /// Whether more was read than there is.
    pub bad: bool,
}

impl Reader<'_> {
    fn read<const N: usize>(&mut self) -> Option<[u8; N]> {
        let rest = self.bytes.get(self.position..);
        let bytes = rest.and_then(<[u8]>::first_chunk).copied();
        if bytes.is_some() {
            self.position += N;
        } else {
            self.bad = true;
        }
        bytes
    }

    /// The next byte.
    pub fn byte(&mut self) -> i32 {
        self.read().map_or(-1, |[byte]| byte.into())
    }

    /// The next two bytes.
    pub fn short(&mut self) -> i16 {
        self.read().map_or(-1, i16::from_le_bytes)
    }

    /// The next four bytes.
    pub fn long(&mut self) -> i32 {
        self.read().map_or(-1, i32::from_le_bytes)
    }

    /// The next four bytes.
    pub fn float(&mut self) -> f32 {
        self.read().map_or(-1.0, f32::from_le_bytes)
    }

    /// A position.
    pub fn coordinate(&mut self, protocol: Protocol) -> f32 {
        match protocol.coordinates() {
            Coordinates::Eighths => from_eighths(self.short()),
            Coordinates::Whole => self.short().into(),
            Coordinates::Float => self.float(),
        }
    }

    /// An angle, from -180 up to 180.
    pub fn angle(&mut self, protocol: Protocol) -> f32 {
        if protocol.has_byte_angles() {
            from_byte_angle(self.byte() as i8)
        } else {
            from_short_angle(self.short())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_behind_the_end() {
        let mut reader = Reader {
            bytes: &[1, 2, 255, 7],
            position: 0,
            bad: false,
        };
        assert_eq!((reader.short(), reader.byte()), (0x201, 255));
        assert_eq!((reader.short(), reader.bad), (-1, true));
        assert_eq!((reader.byte(), reader.byte()), (7, -1));
        assert_eq!(reader.angle(Protocol::QUAKE), -360.0 / 256.0);
        assert_eq!(reader.position, 4);
    }

    #[test]
    fn stored_values_survive() {
        for x in i16::MIN..=i16::MAX {
            assert_eq!(eighths(from_eighths(x)), x);
            assert_eq!(whole(x.into()), x);
            assert_eq!(short_angle(from_short_angle(x)), x);
        }
        for x in i8::MIN..=i8::MAX {
            assert_eq!(byte_angle(from_byte_angle(x)) as i8, x);
        }
    }

    #[test]
    fn halves_go_away_from_zero() {
        assert_eq!([whole(1.5), whole(-1.5), whole(0.49)], [2, -2, 0]);
        assert_eq!([whole(1e10), whole(f32::NAN)], [0, 0]);
    }
}
