//! How entities are drawn that a program of the game adds to the scene.

/// `RENDER_`: how the renderer draws an entity.
pub mod render {
    /// The weapon or hands of the player.
    pub const VIEW_MODEL: i32 = 0x4;
    /// Only visible from outside, as the player's own model.
    pub const EXTERIOR: i32 = 0x8;
    /// So large that it is always drawn.
    pub const WORLD_OBJECT: i32 = 0x40;
    /// The program says how it is lit.
    pub const CUSTOM_LIGHT: i32 = 0x1000;
    /// It has a shadow.
    pub const SHADOW: i32 = 0x1_0000;
    /// Lamps light it.
    pub const LIGHT: i32 = 0x2_0000;
    /// It has no shadow on itself.
    pub const NO_SELF_SHADOW: i32 = 0x4_0000;
    /// Visible through walls, or seems closer than it is.
    pub const NO_DEPTH_TEST: i32 = 0x10_0000;
    /// Its light is added to what is behind it.
    pub const ADDITIVE: i32 = 0x20_0000;
    /// Its surfaces are visible from behind, too.
    pub const DOUBLE_SIDED: i32 = 0x40_0000;
    /// Lit by what is around its origin.
    pub const DYNAMIC_LIGHT: i32 = 0x80_0000;
}

/// `EF_`: how something looks, for programs of all kinds.
pub mod effect {
    /// Its light is added to what is behind it.
    pub const ADDITIVE: i32 = 0x20;
    /// Always fully lit.
    pub const FULLBRIGHT: i32 = 0x200;
    /// It has no shadow.
    pub const NO_SHADOW: i32 = 0x1000;
    /// Visible through walls, or seems closer than it is.
    pub const NO_DEPTH_TEST: i32 = 0x2000;
    /// Its surfaces are visible from behind, too.
    pub const DOUBLE_SIDED: i32 = 0x8000;
    /// It has no shadow on itself.
    pub const NO_SELF_SHADOW: i32 = 0x1_0000;
    /// Lit by what is around its origin.
    pub const DYNAMIC_LIGHT: i32 = 0x2_0000;
}

/// `RF_`: more of that, only for programs of the client.
pub mod request {
    /// The weapon or hands of the player.
    pub const VIEW_MODEL: i32 = 0x1;
    /// Only visible from outside, as the player's own model.
    pub const EXTERIOR: i32 = 0x2;
    /// Seems closer than it is.
    pub const DEPTH_HACK: i32 = 0x4;
    /// Its light is added to what is behind it.
    pub const ADDITIVE: i32 = 0x8;
    /// Has its own offset for the order in which transparent things are drawn.
    pub const TRANSPARENT_OFFSET: i32 = 0x40;
    /// So large that it is always drawn.
    pub const WORLD_OBJECT: i32 = 0x80;
    /// Always fully lit.
    pub const FULLBRIGHT: i32 = 0x100;
    /// It has no shadow.
    pub const NO_SHADOW: i32 = 0x200;
    /// The program says how it is lit.
    pub const CUSTOM_LIGHT: i32 = 0x1000;
    /// Lit by what is around its origin.
    pub const DYNAMIC_LIGHT: i32 = 0x2000;
}

/// Which bits follow from which requests.
const REQUESTS: [(i32, i32); 7] = [
    (request::CUSTOM_LIGHT, render::CUSTOM_LIGHT),
    (
        request::VIEW_MODEL,
        render::VIEW_MODEL | render::NO_DEPTH_TEST,
    ),
    (request::EXTERIOR, render::EXTERIOR),
    (request::WORLD_OBJECT, render::WORLD_OBJECT),
    (request::DEPTH_HACK, render::NO_DEPTH_TEST),
    (request::ADDITIVE, render::ADDITIVE),
    (request::DYNAMIC_LIGHT, render::DYNAMIC_LIGHT),
];

/// Which bits follow from which effects.
const EFFECTS: [(i32, i32); 5] = [
    (effect::NO_SELF_SHADOW, render::NO_SELF_SHADOW),
    (effect::NO_DEPTH_TEST, render::NO_DEPTH_TEST),
    (effect::ADDITIVE, render::ADDITIVE),
    (effect::DOUBLE_SIDED, render::DOUBLE_SIDED),
    (effect::DYNAMIC_LIGHT, render::DYNAMIC_LIGHT),
];

/// What decides how an entity is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Appearance {
    /// `RF_` bits.
    pub requests: i32,
    /// `EF_` bits, with those of the model.
    pub effects: i32,
    /// How opaque it is.
    pub alpha: f32,
    /// Whether everything is fully lit.
    pub all_bright: bool,
    /// Whether the player's own model has a shadow.
    pub exterior_shadows: bool,
}

impl Appearance {
    /// The `RENDER_` bits.
    #[inline]
    pub fn flags(&self) -> i32 {
        use render::{EXTERIOR, LIGHT, NO_SELF_SHADOW, SHADOW, VIEW_MODEL};

        let bits = |list: &[(i32, i32)], given: i32| {
            let wanted = list.iter().filter(|(bit, _)| given & bit != 0);
            wanted.fold(0, |all, (_, result)| all | result)
        };
        let mut flags = bits(&REQUESTS, self.requests);

        let is_bright = self.all_bright
            || self.effects & effect::FULLBRIGHT != 0
            || self.requests & request::FULLBRIGHT != 0;
        if !is_bright {
            flags |= LIGHT;
        }

        let without = effect::NO_SHADOW | effect::ADDITIVE | effect::NO_DEPTH_TEST;
        if self.effects & without == 0
            && self.alpha >= 1.0
            && self.requests & request::NO_SHADOW == 0
            && flags & VIEW_MODEL == 0
            && (flags & EXTERIOR == 0 || self.exterior_shadows)
        {
            flags |= SHADOW;
        }
        if flags & VIEW_MODEL != 0 {
            flags |= NO_SELF_SHADOW;
        }
        flags | bits(&EFFECTS, self.effects)
    }
}

/// A color to multiply with, which is white if the program didn't set any.
#[inline]
pub fn tint(color: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = color;
    if r * r + g * g + b * b == 0.0 {
        [1.0; 3]
    } else {
        color
    }
}

/// A number that is 1 if the program didn't set any.
#[inline]
pub fn factor(x: f32) -> f32 {
    if x == 0.0 { 1.0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Appearance = Appearance {
        requests: 0,
        effects: 0,
        alpha: 1.0,
        all_bright: false,
        exterior_shadows: true,
    };

    #[test]
    fn light_and_shadow() {
        assert_eq!(PLAIN.flags(), render::LIGHT | render::SHADOW);
        let transparent = Appearance {
            alpha: 0.5,
            all_bright: true,
            ..PLAIN
        };
        assert_eq!(transparent.flags(), 0);
        let own = Appearance {
            requests: request::EXTERIOR | request::FULLBRIGHT,
            exterior_shadows: false,
            ..PLAIN
        };
        assert_eq!(own.flags(), render::EXTERIOR);
    }

    #[test]
    fn weapons_have_no_shadow() {
        let weapon = Appearance {
            requests: request::VIEW_MODEL,
            ..PLAIN
        };
        let expected =
            render::VIEW_MODEL | render::NO_DEPTH_TEST | render::NO_SELF_SHADOW | render::LIGHT;
        assert_eq!(weapon.flags(), expected);
    }

    #[test]
    fn defaults() {
        assert_eq!(tint([0.0, -0.0, 0.0]), [1.0; 3]);
        assert_eq!(tint([0.0, 0.5, 0.0]), [0.0, 0.5, 0.0]);
        // So small that the square is 0.
        assert_eq!(tint([1e-30, 0.0, 0.0]), [1.0; 3]);
        assert_eq!(factor(0.0), 1.0);
        assert_eq!(factor(-2.0), -2.0);
    }
}
