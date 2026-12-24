//! What the network protocols transmit about an entity.

/// The most entities in a game.
pub const MAX_ENTITIES: usize = 32768;

/// The value of [`EntityState::active`] for an entity that the server sends.
pub const ACTIVE_NETWORK: u8 = 1;

/// The same for one that the game sends itself.
pub const ACTIVE_SHARED: u8 = 2;

/// An animation that is blended with others (`framegroupblend_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameBlend {
    /// The number of the animation or frame.
    pub frame: i32,
    /// How much it counts.
    pub weight: f32,
    /// When it began to play.
    pub start: f64,
}

/// The state of an entity at some time (`entity_state_t`). Fields marked "local"
/// aren't sent.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityState {
    /// Local: when this state was made.
    pub time: f64,
    /// Local: the centre of the bounding box.
    pub center: [f32; 3],
    /// Position.
    pub origin: [f32; 3],
    /// Pitch, yaw and roll.
    pub angles: [f32; 3],
    /// `EF_` flags.
    pub effects: i32,
    /// Local: a QuakeC function that adapts the entity to each client.
    pub customize: u32,
    /// The entity this describes.
    pub number: u16,
    /// Which model it has.
    pub model: u16,
    /// Which animation frame it shows.
    pub frame: u16,
    /// The entity it is attached to.
    pub tag_entity: u16,
    /// Local: a larger radius for visibility checks, because of effects.
    pub visibility_radius: u16,
    /// Local: the only client whose weapon this is.
    pub view_model_for: u16,
    /// Local: the client that doesn't see it from its own eyes.
    pub exterior_model_for: u16,
    /// Local: a client that doesn't see it.
    pub hidden_from: u16,
    /// Local: the only client that sees it.
    pub only_for: u16,
    /// Which particle effect it leaves behind.
    pub trail: u16,
    /// Colour and radius of its light.
    pub light: [u16; 4],
    /// Whether the state is valid, and who controls the entity.
    pub active: u8,
    /// How its light flickers.
    pub light_style: u8,
    /// `PFLAGS_` of its light.
    pub light_flags: u8,
    /// Player colours.
    pub colormap: u8,
    /// Skin of the model, or cubemap of the light.
    pub skin: u8,
    /// Opacity.
    pub alpha: u8,
    /// Size, in sixteenths.
    pub scale: u8,
    /// Size of the glow.
    pub glow_size: u8,
    /// Colour of the glow.
    pub glow_color: u8,
    /// `RENDER_` flags.
    pub flags: u8,
    /// `INTEF_` flags.
    pub internal_effects: u8,
    /// The tag of the other entity it is attached to.
    pub tag: u8,
    /// Tint.
    pub color_mod: [u8; 3],
    /// Tint of the glowing parts.
    pub glow_mod: [u8; 3],
    /// The animations that are blended.
    pub blend: [FrameBlend; 4],
    /// The skeleton that QuakeC controls: addresses of its model and its bones,
    /// which belong to C.
    pub skeleton: [usize; 2],
}

impl EntityState {
    /// What the first update of an entity is compared with (`defaultstate`): it
    /// doesn't exist, is opaque and has the normal size and colours.
    pub const DEFAULT: Self = Self {
        time: 0.0,
        center: [0.0; 3],
        origin: [0.0; 3],
        angles: [0.0; 3],
        effects: 0,
        customize: 0,
        number: 0,
        model: 0,
        frame: 0,
        tag_entity: 0,
        visibility_radius: 0,
        view_model_for: 0,
        exterior_model_for: 0,
        hidden_from: 0,
        only_for: 0,
        trail: 0,
        light: [0; 4],
        active: 0,
        light_style: 0,
        light_flags: 0,
        colormap: 0,
        skin: 0,
        alpha: 255,
        scale: 16,
        glow_size: 0,
        glow_color: 254,
        flags: 0,
        internal_effects: 0,
        tag: 0,
        color_mod: [32; 3],
        glow_mod: [32; 3],
        blend: [FrameBlend {
            frame: 0,
            weight: 0.0,
            start: 0.0,
        }; 4],
        skeleton: [0; 2],
    };
}
