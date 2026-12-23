//! How numbers are stored in network messages.

/// A version of the network protocol (`protocolversion_t`), by its number inside
/// the engine. Only the ones that store positions or angles in their own way have
/// a name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Protocol(pub i32);

impl Protocol {
    const DARKPLACES4: i32 = 5;
    const DARKPLACES2: i32 = 7;
    const DARKPLACES1: i32 = 8;
    /// This and all later ones are other versions of Quake's protocol.
    const QUAKEDP: i32 = 9;
    const LAST: i32 = 15;

    /// How it stores positions.
    pub fn coordinates(self) -> Coordinates {
        match self.0 {
            Self::QUAKEDP..=Self::LAST => Coordinates::Eighths,
            Self::DARKPLACES4..=Self::DARKPLACES2 => Coordinates::Whole,
            _ => Coordinates::Float,
        }
    }

    /// Whether it stores angles in one byte instead of two.
    pub fn has_byte_angles(self) -> bool {
        (Self::DARKPLACES4..=Self::LAST).contains(&self.0)
    }
}

const _: () = assert!(Protocol::DARKPLACES1 + 1 == Protocol::QUAKEDP);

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

#[cfg(test)]
mod tests {
    use super::*;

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
