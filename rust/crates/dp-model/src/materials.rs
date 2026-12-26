//! Reads Quake 3's material files (`scripts/*.shader`), and keeps the materials.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ops::Range;
use std::sync::Arc;

/// The longest name of a material or a texture is one byte shorter.
pub const NAME_SIZE: usize = 64;
/// The most textures that a layer shows one after the other.
pub const MAX_FRAMES: usize = 64;
/// More layers are only read, not stored.
pub const MAX_LAYERS: usize = 8;
/// More changes of texture coordinates are left out.
pub const MAX_CHANGES: usize = 8;
/// More deformations are left out.
pub const MAX_DEFORMS: usize = 4;
/// More words in a line are left out.
const MAX_WORDS: usize = MAX_FRAMES + 4;
/// More of a game's own surface flags are left out.
const MAX_FLAGS: usize = 256;

/// Factors of `glBlendFunc`.
pub mod blend {
    #![allow(missing_docs, reason = "the names are those of OpenGL")]
    pub const ZERO: i32 = 0;
    pub const ONE: i32 = 1;
    pub const SRC_COLOR: i32 = 0x300;
    pub const ONE_MINUS_SRC_COLOR: i32 = 0x301;
    pub const SRC_ALPHA: i32 = 0x302;
    pub const ONE_MINUS_SRC_ALPHA: i32 = 0x303;
    pub const DST_ALPHA: i32 = 0x304;
    pub const ONE_MINUS_DST_ALPHA: i32 = 0x305;
    pub const DST_COLOR: i32 = 0x306;
    pub const ONE_MINUS_DST_COLOR: i32 = 0x307;
}

/// `TEXF_`: how a texture is loaded.
pub mod texture_flags {
    #![allow(missing_docs, reason = "the names say it")]
    pub const ALPHA: i32 = 1;
    pub const MIPMAP: i32 = 2;
    pub const CLAMP: i32 = 0x20;
    pub const PICMIP: i32 = 0x100;
    pub const COMPRESS: i32 = 0x200;
}

/// `Q3TEXTUREFLAG_`: special effects.
pub mod effects {
    #![allow(missing_docs, reason = "the names say it")]
    pub const TWO_SIDED: i32 = 1;
    pub const NO_PICMIP: i32 = 16;
    pub const POLYGON_OFFSET: i32 = 32;
    pub const REFRACTION: i32 = 256;
    pub const REFLECTION: i32 = 512;
    pub const WATER: i32 = 1024;
    pub const CAMERA: i32 = 2048;
    pub const TRANSPARENT_SORT: i32 = 4096;
}

/// `Q3SURFACEPARM_`: what a surface is for.
pub mod surface {
    #![allow(missing_docs, reason = "the names are those in the files")]
    pub const ALPHASHADOW: u32 = 1;
    pub const AREAPORTAL: u32 = 2;
    pub const CLUSTERPORTAL: u32 = 4;
    pub const DETAIL: u32 = 8;
    pub const DONOTENTER: u32 = 0x10;
    pub const FOG: u32 = 0x20;
    pub const LAVA: u32 = 0x40;
    pub const LIGHTFILTER: u32 = 0x80;
    pub const METALSTEPS: u32 = 0x100;
    pub const NODAMAGE: u32 = 0x200;
    pub const NODLIGHT: u32 = 0x400;
    pub const NODRAW: u32 = 0x800;
    pub const NODROP: u32 = 0x1000;
    pub const NOIMPACT: u32 = 0x2000;
    pub const NOLIGHTMAP: u32 = 0x4000;
    pub const NOMARKS: u32 = 0x8000;
    pub const NOMIPMAPS: u32 = 0x1_0000;
    pub const NONSOLID: u32 = 0x2_0000;
    pub const ORIGIN: u32 = 0x4_0000;
    pub const PLAYERCLIP: u32 = 0x8_0000;
    pub const SKY: u32 = 0x10_0000;
    pub const SLICK: u32 = 0x20_0000;
    pub const SLIME: u32 = 0x40_0000;
    pub const STRUCTURAL: u32 = 0x80_0000;
    pub const TRANS: u32 = 0x100_0000;
    pub const WATER: u32 = 0x200_0000;
    pub const POINTLIGHT: u32 = 0x400_0000;
    pub const HINT: u32 = 0x800_0000;
    pub const DUST: u32 = 0x1000_0000;
    pub const BOTCLIP: u32 = 0x2000_0000;
    pub const LIGHTGRID: u32 = 0x4000_0000;
    pub const ANTIPORTAL: u32 = 0x8000_0000;
}

/// `Q3RGBGEN_`: where the color of a layer comes from.
pub mod color {
    #![allow(missing_docs, reason = "the names are those in the files")]
    pub const IDENTITY: i32 = 0;
    pub const LIGHTING_DIFFUSE: i32 = 5;
    pub const VERTEX: i32 = 8;
    pub const WAVE: i32 = 9;
}

/// `Q3ALPHAGEN_`: where the opacity of a layer comes from.
pub mod opacity {
    #![allow(missing_docs, reason = "the names are those in the files")]
    pub const IDENTITY: i32 = 0;
    pub const LIGHTING_SPECULAR: i32 = 3;
    pub const VERTEX: i32 = 7;
    pub const WAVE: i32 = 8;
}

/// `Q3TCGEN_TEXTURE`: the coordinates of the texture are used.
pub const COORDINATES_OF_TEXTURE: i32 = 1;
/// `OFFSETMAPPING_`: how rough surfaces are drawn.
const OFFSET_MAPPING: [(&str, i32); 7] = [
    ("disable", 0),
    ("none", 0),
    ("off", 0),
    ("default", 1),
    ("normal", 1),
    ("linear", 2),
    ("relief", 3),
];
/// `TRANSPARENTSORT_`: what is drawn first.
const SORTS: [(&str, i32); 3] = [("sky", 0), ("distance", 1), ("hud", 2)];
/// `TRANSPARENTSORT_DISTANCE`
pub const SORT_BY_DISTANCE: i32 = 1;

const COLORS: [(&str, i32); 10] = [
    ("identity", color::IDENTITY),
    ("const", 1),
    ("entity", 2),
    ("exactvertex", 3),
    ("identitylighting", 4),
    ("lightingdiffuse", color::LIGHTING_DIFFUSE),
    ("oneminusentity", 6),
    ("oneminusvertex", 7),
    ("vertex", color::VERTEX),
    ("wave", color::WAVE),
];
const OPACITIES: [(&str, i32); 9] = [
    ("identity", opacity::IDENTITY),
    ("const", 1),
    ("entity", 2),
    ("lightingspecular", opacity::LIGHTING_SPECULAR),
    ("oneminusentity", 4),
    ("oneminusvertex", 5),
    ("portal", 6),
    ("vertex", opacity::VERTEX),
    ("wave", opacity::WAVE),
];
const COORDINATES: [(&str, i32); 5] = [
    ("base", COORDINATES_OF_TEXTURE),
    ("texture", COORDINATES_OF_TEXTURE),
    ("environment", 2),
    ("lightmap", 3),
    ("vector", 4),
];
const STRETCH: i32 = 5;
const CHANGES: [(&str, i32); 8] = [
    ("entitytranslate", 1),
    ("rotate", 2),
    ("scale", 3),
    ("scroll", 4),
    ("stretch", STRETCH),
    ("transform", 6),
    ("turb", 7),
    ("page", 8),
];
const DEFORM_WAVE: i32 = 13;
const DEFORM_MOVE: i32 = 15;
const DEFORMS: [(&str, i32); 15] = [
    ("projectionshadow", 1),
    ("autosprite", 2),
    ("autosprite2", 3),
    ("text0", 4),
    ("text1", 5),
    ("text2", 6),
    ("text3", 7),
    ("text4", 8),
    ("text5", 9),
    ("text6", 10),
    ("text7", 11),
    ("bulge", 12),
    ("wave", DEFORM_WAVE),
    ("normal", 14),
    ("move", DEFORM_MOVE),
];
/// `Q3WAVEFUNC_`
const WAVES: [(&str, i32); 7] = [
    ("none", 0),
    ("inversesawtooth", 1),
    ("noise", 2),
    ("sawtooth", 3),
    ("sin", 4),
    ("square", 5),
    ("triangle", 6),
];
/// `Q3WAVEFUNC_USER_SHIFT`
const USER_WAVE_SHIFT: u32 = 8;

const BLENDS: [(&str, [i32; 2]); 4] = [
    ("add", [blend::ONE, blend::ONE]),
    ("addalpha", [blend::SRC_ALPHA, blend::ONE]),
    ("filter", [blend::DST_COLOR, blend::ZERO]),
    ("blend", [blend::SRC_ALPHA, blend::ONE_MINUS_SRC_ALPHA]),
];
const FACTORS: [(&str, i32); 10] = [
    ("GL_ONE", blend::ONE),
    ("GL_ZERO", blend::ZERO),
    ("GL_SRC_COLOR", blend::SRC_COLOR),
    ("GL_SRC_ALPHA", blend::SRC_ALPHA),
    ("GL_DST_COLOR", blend::DST_COLOR),
    ("GL_DST_ALPHA", blend::DST_ALPHA),
    ("GL_ONE_MINUS_SRC_COLOR", blend::ONE_MINUS_SRC_COLOR),
    ("GL_ONE_MINUS_SRC_ALPHA", blend::ONE_MINUS_SRC_ALPHA),
    ("GL_ONE_MINUS_DST_COLOR", blend::ONE_MINUS_DST_COLOR),
    ("GL_ONE_MINUS_DST_ALPHA", blend::ONE_MINUS_DST_ALPHA),
];
const SURFACES: [(&str, u32); 33] = [
    ("alphashadow", surface::ALPHASHADOW),
    ("areaportal", surface::AREAPORTAL),
    ("botclip", surface::BOTCLIP),
    ("clusterportal", surface::CLUSTERPORTAL),
    ("detail", surface::DETAIL),
    ("donotenter", surface::DONOTENTER),
    ("dust", surface::DUST),
    ("hint", surface::HINT),
    ("fog", surface::FOG),
    ("lava", surface::LAVA),
    ("lightfilter", surface::LIGHTFILTER),
    ("lightgrid", surface::LIGHTGRID),
    ("metalsteps", surface::METALSTEPS),
    ("nodamage", surface::NODAMAGE),
    ("nodlight", surface::NODLIGHT),
    ("nodraw", surface::NODRAW),
    ("nodrop", surface::NODROP),
    ("noimpact", surface::NOIMPACT),
    ("nolightmap", surface::NOLIGHTMAP),
    ("nomarks", surface::NOMARKS),
    ("nomipmaps", surface::NOMIPMAPS),
    ("nonsolid", surface::NONSOLID),
    ("origin", surface::ORIGIN),
    ("playerclip", surface::PLAYERCLIP),
    ("sky", surface::SKY),
    ("slick", surface::SLICK),
    ("slime", surface::SLIME),
    ("structural", surface::STRUCTURAL),
    ("trans", surface::TRANS),
    ("water", surface::WATER),
    ("pointlight", surface::POINTLIGHT),
    ("antiportal", surface::ANTIPORTAL),
    // Known, but it has no meaning here.
    ("skip", 0),
];

/// A name or a word that is cut off if it is too long. It ends with a zero, and what comes behind
/// that doesn't matter to anyone but [`Material::is_same`].
pub type Name = [u8; NAME_SIZE];

/// Puts a text into a name.
fn store(name: &mut Name, text: &[u8]) {
    let length = text.len().min(NAME_SIZE - 1);
    name[..length].copy_from_slice(&text[..length]);
    name[length] = 0;
}

/// The part of a name before the zero.
pub fn text(name: &Name) -> &[u8] {
    name.split(|&byte| byte == 0).next().unwrap_or(name)
}

fn is(word: &[u8], name: &str) -> bool {
    word.eq_ignore_ascii_case(name.as_bytes())
}

/// The value for a word in a list.
fn find<T: Copy>(list: &[(&str, T)], word: &[u8]) -> Option<T> {
    let found = list.iter().find(|(name, _)| is(word, name));
    found.map(|&(_, value)| value)
}

/// A `float` that is the same as another one if all bits are the same.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Number(u32);

impl Number {
    /// The value.
    pub fn get(self) -> f32 {
        f32::from_bits(self.0)
    }
}

impl From<f32> for Number {
    fn from(value: f32) -> Self {
        Self(value.to_bits())
    }
}

/// Something with up to `N` numbers that can also follow a wave: the color or opacity of a layer, or
/// a change of its coordinates. C has structures with the same layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule<const N: usize> {
    /// What it does.
    pub kind: i32,
    /// Its numbers.
    pub numbers: [Number; N],
    /// `Q3WAVEFUNC_`
    pub wave: i32,
    /// The numbers of the wave.
    pub wave_numbers: [Number; 4],
}

impl<const N: usize> Default for Rule<N> {
    fn default() -> Self {
        Self {
            kind: 0,
            numbers: [Number::default(); N],
            wave: 0,
            wave_numbers: Default::default(),
        }
    }
}

/// Where the coordinates of a layer come from (`q3shaderinfo_layer_tcgen_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coordinates {
    /// `Q3TCGEN_`
    pub kind: i32,
    /// Its numbers.
    pub numbers: [Number; 6],
}

/// A texture that is drawn on a surface, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layer {
    /// Whether transparent parts aren't drawn.
    pub alpha_test: bool,
    clamps: bool,
    /// How many textures it shows in a second.
    pub frame_rate: Number,
    /// `TEXF_` bits.
    pub flags: i32,
    /// The names of the textures.
    pub textures: Box<[Box<[u8]>]>,
    /// See [`blend`].
    pub blend: [i32; 2],
    /// See [`color`].
    pub color: Rule<3>,
    /// See [`opacity`].
    pub opacity: Rule<1>,
    /// Where the coordinates come from.
    pub coordinates: Coordinates,
    /// How they change. At most [`MAX_CHANGES`].
    pub changes: Vec<Rule<6>>,
}

impl Layer {
    fn new() -> Self {
        Self {
            blend: [blend::ONE, blend::ZERO],
            coordinates: Coordinates {
                kind: COORDINATES_OF_TEXTURE,
                ..Coordinates::default()
            },
            ..Self::default()
        }
    }

    /// Whether this is the light of the map.
    pub fn is_lightmap(&self) -> bool {
        self.textures
            .first()
            .is_some_and(|name| is(name, "$lightmap"))
    }
}

/// What a material reflects, and what can be seen through it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reflection {
    /// The least and the most that is reflected.
    pub limits: [Number; 2],
    /// How much what is behind it is distorted.
    pub refraction: Number,
    /// The color of what is behind it.
    pub refraction_color: [Number; 4],
    /// How much the reflection is distorted.
    pub reflection: Number,
    /// The color of the reflection.
    pub reflection_color: [Number; 4],
    /// The opacity of water.
    pub water_alpha: Number,
    /// The size and speed of waves.
    pub water_scroll: [Number; 2],
}

/// How rough surfaces are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relief {
    /// `OFFSETMAPPING_`
    pub technique: i32,
    /// How deep it is.
    pub scale: Number,
    /// Which height is that of the surface.
    pub bias: Number,
}

/// The engine's settings for materials that don't say something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defaults {
    /// How rough surfaces are drawn.
    pub relief: Relief,
    /// How much nearer a surface is drawn: the factor, and the constant.
    pub polygon_offset: [Number; 2],
    /// Whether materials with several layers that have an own opacity need it in the first one.
    pub forces_terrain_alpha: bool,
    /// Whether layers are only added where they are opaque.
    pub forces_add_alpha: bool,
}

/// A material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Material {
    /// See [`surface`].
    pub surface: u32,
    /// The flags that a game has given to its own names of surfaces.
    pub surface_flags: i32,
    /// See [`effects`].
    pub effects: i32,
    /// Whether it uses the light of the map.
    pub is_lit: bool,
    /// Whether the vertices say how opaque the first layer is.
    pub has_vertex_alpha: bool,
    /// The same for another layer.
    blends_textures: bool,
    /// At most [`MAX_LAYERS`].
    pub layers: Vec<Layer>,
    /// The images of a sky.
    pub sky: Name,
    /// How vertices move. At most [`MAX_DEFORMS`].
    pub deforms: Vec<Rule<3>>,
    /// No light of lamps.
    pub no_lamps: bool,
    /// Whether it has a shadow even though others like it don't.
    pub shadow: bool,
    /// Whether it has none.
    pub no_shadow: bool,
    /// Whether all triangles of a model can be hit.
    pub mesh_collisions: bool,
    /// Whether a setting says that it isn't used. Then it has no layers.
    pub is_killed: bool,
    /// Images of what it reflects.
    pub cube: Name,
    /// What it reflects.
    pub reflection: Reflection,
    /// How rough it is.
    pub relief: Relief,
    /// How much nearer it is drawn: the factor, and the constant.
    pub polygon_offset: [Number; 2],
    /// `TRANSPARENTSORT_`
    pub sort: i32,
    /// How bright its gloss is.
    pub gloss: Number,
    /// How sharp its gloss is.
    pub gloss_exponent: Number,
    /// How much light of lamps comes from all sides.
    pub ambient: Number,
}

impl Material {
    fn new(defaults: &Defaults) -> Self {
        let one = Number::from(1.0);
        Self {
            surface: 0,
            surface_flags: 0,
            effects: 0,
            is_lit: false,
            has_vertex_alpha: false,
            blends_textures: false,
            layers: Vec::new(),
            sky: [0; NAME_SIZE],
            deforms: Vec::new(),
            no_lamps: false,
            shadow: false,
            no_shadow: false,
            mesh_collisions: false,
            is_killed: false,
            cube: [0; NAME_SIZE],
            reflection: Reflection {
                limits: [Number::default(), one],
                refraction: one,
                refraction_color: [one; 4],
                reflection: one,
                reflection_color: [one; 4],
                water_alpha: one,
                water_scroll: [Number::default(); 2],
            },
            relief: defaults.relief,
            polygon_offset: defaults.polygon_offset,
            sort: SORT_BY_DISTANCE,
            gloss: one,
            gloss_exponent: one,
            ambient: Number::default(),
        }
    }

    /// The layers that are drawn.
    pub fn used_layers(&self) -> &[Layer] {
        if self.is_killed { &[] } else { &self.layers }
    }

    /// Finds out what each layer is for. `has_vertex_color` says whether the model has vertices with
    /// colors. `None` if there are no layers.
    pub fn order(&self, has_vertex_color: bool) -> Option<Order> {
        let layers = self.used_layers();
        let first = layers.first()?;
        let last = |matches: &dyn Fn(&Layer) -> bool| layers.iter().rposition(matches);
        let lightmap = last(&Layer::is_lightmap);
        let vertex = last(&|layer| layer.color.kind == color::VERTEX);
        let diffuse = last(&|layer| layer.color.kind == color::LIGHTING_DIFFUSE);
        let specular = last(&|layer| layer.opacity.kind == opacity::LIGHTING_SPECULAR);
        let is_opaque = |layer: &Layer| layer.blend == [blend::ONE, blend::ZERO];
        let is_terrain = |second: &&Layer| {
            let is_blended = second.blend == [blend::SRC_ALPHA, blend::ONE_MINUS_SRC_ALPHA];
            second.opacity.kind == opacity::VERTEX
                && (is_opaque(first) && !first.alpha_test)
                && (is_blended || (is_opaque(second) && second.alpha_test))
        };
        let mut order = Order {
            main: 0,
            background: None,
            before: 0..0,
            after: 1..layers.len(),
            uses_vertex_color: false,
        };
        if layers.get(1).filter(is_terrain).is_some() {
            order.main = 1;
            order.background = Some(0);
            order.after.start = lightmap.map_or(2, |lightmap| lightmap + 1);
        } else if lightmap == Some(0) {
            // It doesn't have to exist.
            order.main = 1;
            order.after.start = 2;
        } else if let Some(lightmap) = lightmap {
            order.main = lightmap - 1;
            order.before = 0..lightmap - 1;
            order.after.start = lightmap + 1;
        } else if let Some(vertex) = vertex {
            order.main = vertex;
            order.before = 0..vertex;
            order.after.start = vertex + 1;
            order.uses_vertex_color = has_vertex_color;
        } else if let Some(diffuse) = diffuse {
            order.main = diffuse;
            order.before = 0..diffuse;
            order.after.start = specular.unwrap_or(diffuse) + 1;
        }
        Some(order)
    }

    /// Whether another one with this name is surely the same. Two that have textures never count as
    /// the same.
    fn is_same(&self, other: &Self) -> bool {
        self == other && self.layers.iter().all(|layer| layer.textures.is_empty())
    }
}

/// What the layers of a material are for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// The most important layer, which is drawn with all effects.
    pub main: usize,
    /// The one that is behind it.
    pub background: Option<usize>,
    /// Those that are drawn before.
    pub before: Range<usize>,
    /// Those that are drawn afterwards.
    pub after: Range<usize>,
    /// Whether the vertices have the color of the main layer.
    pub uses_vertex_color: bool,
}

/// What reading materials needs from the engine.
pub trait Engine {
    /// Puts the next word of the file into `word`, as `COM_ParseToken_QuakeC` does. Returns `false`
    /// at the end, where the word is empty. The end of a line is only a word if `lines` is true.
    fn word(&mut self, word: &mut Vec<u8>, lines: bool) -> bool;
    /// A number, as from `atof`.
    fn number(&self, text: &Name) -> f64;
    /// A whole number, as from `strtol` with any base.
    fn flags(&self, text: &[u8]) -> i32;
    /// The value of a setting, 0 if there is none.
    fn setting(&self, name: &Name) -> f32;
    /// Prints a message for developers.
    fn debug(&self, message: &[u8]);
    /// Prints a message for everyone.
    fn warn(&self, message: &[u8]);
    /// Prints a warning about a name that is too long.
    fn warn_cut(&self, name: &[u8]);
    /// Whether all lines are printed.
    fn prints_all(&self) -> bool;
}

/// Joins parts of a message.
macro_rules! message {
    ($($part:expr),*) => {
        &[$(AsRef::<[u8]>::as_ref($part)),*].concat()
    };
}

/// The materials of all files.
#[derive(Debug, Default)]
pub struct Library {
    /// The names have lower case letters.
    materials: HashMap<Box<[u8]>, Arc<Material>>,
    /// Names of surfaces that a game has, and their flags.
    flags: Vec<(Box<[u8]>, i32)>,
    /// Its words stay for the next file.
    line: Line,
}

impl Library {
    /// The material with this name.
    pub fn get(&self, name: &[u8]) -> Option<Arc<Material>> {
        let mut key = [0; NAME_SIZE];
        let key = key
            .get_mut(..name.len())
            .filter(|key| key.len() < NAME_SIZE)?;
        key.copy_from_slice(name);
        key.make_ascii_lowercase();
        self.materials.get(&*key).cloned()
    }

    /// Reads the names that a game gives to flags of surfaces (`scripts/custinfoparms.txt`).
    pub fn read_flags(&mut self, engine: &mut impl Engine) {
        const FILE: &str = "scripts/custinfoparms.txt: ";
        let mut word = Vec::new();
        for part in ["contentflags", "surfaceflags"] {
            if !engine.word(&mut word, false) || word != b"{" {
                let error = " section parsing error - expected \"{\", found \"";
                engine.debug(message!(FILE, part, error, &word, "\"\n"));
                return;
            }
            while engine.word(&mut word, false) && word != b"}" {
                if part == "contentflags" {
                    continue;
                }
                if self.flags.len() >= MAX_FLAGS {
                    let error =
                        "surfaceflags section parsing error - max 256 surfaceflags exceeded\n";
                    engine.warn(message!(FILE, error));
                    return;
                }
                let name = word.as_slice().into();
                engine.word(&mut word, false);
                self.flags.push((name, engine.flags(&word)));
            }
        }
    }

    /// Reads a file with materials. `is_first` must be true for the first one.
    pub fn read(
        &mut self,
        engine: &mut impl Engine,
        file: &[u8],
        is_first: bool,
        defaults: &Defaults,
    ) {
        Reader {
            engine,
            file,
            is_first,
            defaults,
            flags: &self.flags,
            word: Vec::new(),
            line: &mut self.line,
        }
        .materials(&mut self.materials);
    }
}

/// The words of a line. Those behind `count` are still from lines before, also in other files.
#[derive(Debug)]
struct Line {
    words: Box<[Name; MAX_WORDS]>,
    count: usize,
}

impl Default for Line {
    fn default() -> Self {
        Self {
            words: Box::new([[0; NAME_SIZE]; MAX_WORDS]),
            count: 0,
        }
    }
}

impl Line {
    fn word(&self, index: usize) -> &[u8] {
        text(&self.words[index])
    }

    /// Whether it starts with this name and has at least `count` words.
    fn is(&self, name: &str, count: usize) -> bool {
        self.count >= count && is(self.word(0), name)
    }
}

struct Reader<'a, E> {
    engine: &'a mut E,
    file: &'a [u8],
    is_first: bool,
    defaults: &'a Defaults,
    flags: &'a [(Box<[u8]>, i32)],
    word: Vec<u8>,
    line: &'a mut Line,
}

impl<E: Engine> Reader<'_, E> {
    fn materials(&mut self, all: &mut HashMap<Box<[u8]>, Arc<Material>>) {
        while self.next(false) {
            let mut name = [0; NAME_SIZE];
            store(&mut name, &self.word);
            if self.word.len() >= NAME_SIZE {
                self.engine.warn_cut(&self.word);
            }
            if !self.next(false) || self.word != b"{" {
                let error = " parsing error - expected \"{\", found \"";
                self.engine
                    .debug(message!(self.file, error, &self.word, "\"\n"));
                return;
            }
            let material = self.material(&name);
            let key = text(&name).to_ascii_lowercase().into_boxed_slice();
            // Nothing can use a material without a name.
            if key.is_empty() {
                let error = "Shader '' already defined, ignoring mismatching redeclaration\n";
                if !material.is_killed {
                    self.engine.debug(error.as_bytes());
                }
                continue;
            }
            match all.entry(key) {
                Entry::Vacant(place) => {
                    place.insert(Arc::new(material));
                }
                Entry::Occupied(mut old) => {
                    if material.is_killed {
                        continue;
                    }
                    if old.get().is_killed {
                        old.insert(Arc::new(material));
                        continue;
                    }
                    let end = if material.is_same(old.get()) {
                        "' already defined\n"
                    } else {
                        "' already defined, ignoring mismatching redeclaration\n"
                    };
                    self.engine.debug(message!("Shader '", text(&name), end));
                }
            }
        }
    }

    fn next(&mut self, lines: bool) -> bool {
        self.engine.word(&mut self.word, lines)
    }

    /// Reads the rest of a line, which ends before a closing brace, too.
    fn read_line(&mut self) {
        self.line.count = 0;
        let mut index = 0;
        while self.word != b"\n" && self.word != b"}" {
            if let Some(place) = self.line.words.get_mut(index) {
                // `dp_water` is the same as `dpwater`.
                let prefix = self.word.get(..3);
                if index == 0 && prefix.is_some_and(|prefix| is(prefix, "dp_")) {
                    self.word.remove(2);
                    self.word[..2].copy_from_slice(b"dp");
                } else if self.word.len() >= NAME_SIZE {
                    self.engine.warn_cut(&self.word);
                }
                store(place, &self.word);
                index += 1;
                self.line.count = index;
            }
            if !self.next(true) {
                break;
            }
        }
    }

    fn print_line(&mut self, start: &[u8]) {
        if !self.engine.prints_all() {
            return;
        }
        self.engine.debug(start);
        for index in 0..self.line.count {
            self.engine.debug(message!(" ", self.line.word(index)));
        }
        self.engine.debug(b"\n");
    }

    fn warn(&self, message: &str, word: &[u8], end: &str) {
        let warning = " parsing warning: ";
        self.engine
            .debug(message!(self.file, warning, message, word, end));
    }

    fn number(&self, index: usize) -> f64 {
        self.engine.number(&self.line.words[index])
    }

    fn float(&self, index: usize) -> Number {
        (self.number(index) as f32).into()
    }

    /// Puts the words from `start` on into `numbers`, as far as there are any.
    fn numbers(&self, start: usize, numbers: &mut [Number]) {
        for (index, number) in (start..self.line.count).zip(numbers) {
            *number = self.float(index);
        }
    }

    /// The kind of wave in a word, and the numbers behind it. If the line is too short, the word is
    /// one from a line before, as it always was.
    fn wave<const N: usize>(&self, index: usize, rule: &mut Rule<N>) {
        let word = self.line.word(index);
        let mut name = word;
        let mut user = 0;
        if word.get(..4).is_some_and(|start| is(start, "user")) {
            let digit = word.get(4).map_or(0, |&digit| i32::from(digit as i8));
            user = ((digit - i32::from(b'0')).clamp(0, 9) + 1) << USER_WAVE_SHIFT;
            name = word.get(5..).unwrap_or(&[]);
        }
        let kind = find(&WAVES, name).unwrap_or_else(|| {
            let error = "Mod_LoadQ3Shaders: unknown wavefunc ";
            self.engine.debug(message!(error, name, "\n"));
            0
        });
        rule.wave = user | kind;
        self.numbers(index + 1, &mut rule.wave_numbers);
    }

    fn material(&mut self, name: &Name) -> Material {
        let mut material = Material::new(self.defaults);
        let mut layer_count = 0;
        while self.next(false) && self.word != b"}" {
            if self.word == b"{" {
                let is_first = layer_count == 0;
                layer_count = (layer_count + 1).min(MAX_LAYERS);
                let layer = self.layer(name, layer_count - 1, &mut material);
                self.finish_layer(layer, is_first, &mut material);
                continue;
            }
            self.read_line();
            // In other files, this brace is ignored.
            if self.is_first && self.word == b"}" {
                break;
            }
            self.print_line(message!(text(name), ": "));
            if self.line.count > 0 {
                self.property(&mut material);
            }
        }
        // Only this of its layers still matters.
        if material.is_killed {
            material.layers.truncate(1);
        }
        if material.effects & effects::WATER != 0 {
            material.effects &= !(effects::REFRACTION | effects::REFLECTION | effects::CAMERA);
        }
        material
    }

    fn layer(&mut self, name: &Name, number: usize, material: &mut Material) -> Layer {
        let mut layer = Layer::new();
        while self.next(false) && self.word != b"}" {
            if self.word == b"\n" {
                continue;
            }
            self.read_line();
            self.print_line(message!(text(name), " ", &number.to_string(), ": "));
            self.layer_property(&mut layer, material);
            if self.word == b"}" {
                break;
            }
        }
        layer
    }

    fn layer_property(&self, layer: &mut Layer, material: &mut Material) {
        let line = &*self.line;
        let kind = line.word(1);
        if line.is("blendfunc", 2) {
            if line.count == 2 {
                layer.blend = find(&BLENDS, kind).unwrap_or(layer.blend);
            } else if line.count == 3 {
                let factor = |index| find(&FACTORS, line.word(index)).unwrap_or(blend::ONE);
                layer.blend = [factor(1), factor(2)];
            }
        } else if line.is("alphafunc", 2) {
            layer.alpha_test = true;
        } else if line.is("map", 2) || line.is("clampmap", 2) {
            layer.clamps |= line.is("clampmap", 2);
            layer.frame_rate = 1.0.into();
            layer.textures = [kind.into()].into();
            material.is_lit |= is(kind, "$lightmap");
        } else if line.is("animmap", 3) || line.is("animclampmap", 3) {
            layer.frame_rate = self.float(1);
            let names = (2..line.count).map(|index| line.word(index).into());
            layer.textures = names.take(MAX_FRAMES).collect();
        } else if line.is("rgbgen", 2) {
            self.numbers(2, &mut layer.color.numbers);
            match find(&COLORS, kind) {
                Some(kind) => layer.color.kind = kind,
                None => self.warn("unknown rgbgen ", kind, "\n"),
            }
            if is(kind, "wave") {
                self.wave(2, &mut layer.color);
            }
        } else if line.is("alphagen", 2) {
            self.numbers(2, &mut layer.opacity.numbers);
            match find(&OPACITIES, kind) {
                Some(kind) => layer.opacity.kind = kind,
                None => self.warn("unknown alphagen ", kind, "\n"),
            }
            if is(kind, "wave") {
                self.wave(2, &mut layer.opacity);
            }
        } else if line.is("texgen", 2) || line.is("tcgen", 2) {
            self.numbers(2, &mut layer.coordinates.numbers);
            match find(&COORDINATES, kind) {
                Some(kind) => layer.coordinates.kind = kind,
                None => self.warn("unknown tcgen mode ", kind, "\n"),
            }
        } else if line.is("tcmod", 2) {
            self.change(kind, layer);
        }
    }

    /// Adds a change of the texture's coordinates.
    fn change(&self, kind: &[u8], layer: &mut Layer) {
        // One of an unknown kind has a place, too, which the next one takes.
        let old = unknown(&mut layer.changes);
        if old.is_none() && layer.changes.len() == MAX_CHANGES {
            self.warn("too many tcmods on one layer", b"", "\n");
            return;
        }
        let mut change = old.unwrap_or_default();
        self.numbers(2, &mut change.numbers);
        match find(&CHANGES, kind) {
            Some(kind) => change.kind = kind,
            None => self.warn("unknown tcmod mode ", kind, "\n"),
        }
        if change.kind == STRETCH {
            self.wave(2, &mut change);
        }
        layer.changes.push(change);
    }

    fn finish_layer(&self, mut layer: Layer, is_first: bool, material: &mut Material) {
        material.is_lit |= matches!(layer.color.kind, color::LIGHTING_DIFFUSE | color::VERTEX);
        if layer.opacity.kind == opacity::VERTEX {
            if is_first {
                material.has_vertex_alpha = true;
            } else {
                material.blends_textures = true;
                if self.defaults.forces_terrain_alpha {
                    material.layers[0].flags |= texture_flags::ALPHA;
                }
            }
        }
        if self.defaults.forces_add_alpha && layer.blend == [blend::ONE; 2] {
            layer.blend[0] = blend::SRC_ALPHA;
        }
        let uses_alpha =
            |factor: &i32| matches!(*factor, blend::SRC_ALPHA | blend::ONE_MINUS_SRC_ALPHA);
        if layer.alpha_test || layer.blend.iter().any(uses_alpha) {
            layer.flags |= texture_flags::ALPHA;
        }
        if material.surface & surface::NOMIPMAPS == 0 {
            layer.flags |= texture_flags::MIPMAP;
        }
        if material.effects & effects::NO_PICMIP == 0 {
            layer.flags |= texture_flags::PICMIP | texture_flags::COMPRESS;
        }
        if layer.clamps {
            layer.flags |= texture_flags::CLAMP;
        }
        if material.layers.len() < MAX_LAYERS {
            material.layers.push(layer);
        }
    }

    fn property(&self, material: &mut Material) {
        let line = &*self.line;
        let kind = line.word(1);
        let one = Number::from(1.0);
        if line.is("surfaceparm", 2) {
            if let Some(flag) = find(&SURFACES, kind) {
                material.surface |= flag;
            } else {
                let mut flags = self.flags.iter();
                match flags.find(|(name, _)| name.eq_ignore_ascii_case(kind)) {
                    Some(&(_, flags)) => material.surface_flags |= flags,
                    None => self.warn("unknown surfaceparm \"", kind, "\"\n"),
                }
            }
        } else if line.is("dpshadow", 1) {
            material.shadow = true;
        } else if line.is("dpnoshadow", 1) {
            material.no_shadow = true;
        } else if line.is("dpnortlight", 1) {
            material.no_lamps = true;
        } else if line.is("dpreflectcube", 1) {
            store(&mut material.cube, kind);
        } else if line.is("dpmeshcollisions", 1) {
            material.mesh_collisions = true;
        } else if line.is("dpshaderkillifcvarzero", 2) || line.is("dpnoshaderkillifcvarzero", 2) {
            if self.engine.setting(&line.words[1]) == 0.0 {
                material.is_killed = line.is("dpshaderkillifcvarzero", 2);
            }
        } else if line.is("dpshaderkillifcvar", 2) || line.is("dpnoshaderkillifcvar", 2) {
            if self.compare_setting() {
                material.is_killed = line.is("dpshaderkillifcvar", 2);
            }
        } else if line.is("sky", 2) {
            material.surface |= surface::SKY;
            store(&mut material.sky, kind);
        } else if line.is("skyparms", 2) {
            material.surface |= surface::SKY;
            if !starts_with_number(kind) && kind != b"-" {
                store(&mut material.sky, kind);
            }
        } else if line.is("cull", 2) {
            if ["disable", "none", "twosided"].iter().any(|x| is(kind, x)) {
                material.effects |= effects::TWO_SIDED;
            }
        } else if line.is("nomipmaps", 1) {
            material.surface |= surface::NOMIPMAPS;
        } else if line.is("nopicmip", 1) {
            material.effects |= effects::NO_PICMIP;
        } else if line.is("polygonoffset", 1) {
            material.effects |= effects::POLYGON_OFFSET;
        } else if line.is("dppolygonoffset", 1) {
            material.effects |= effects::POLYGON_OFFSET;
            if line.count >= 2 {
                material.polygon_offset = [self.float(1), Number::default()];
                self.numbers(2, &mut material.polygon_offset[1..]);
            }
        } else if line.is("dptransparentsort", 2) {
            material.effects |= effects::TRANSPARENT_SORT;
            match find(&SORTS, kind) {
                Some(sort) => material.sort = sort,
                None => {
                    let end = "\", or not enough arguments\n";
                    self.warn("unknown dptransparentsort category \"", kind, end);
                }
            }
        } else if line.is("dprefract", 5) {
            material.effects |= effects::REFRACTION;
            material.reflection.refraction = self.float(1);
            material.reflection.refraction_color =
                [self.float(2), self.float(3), self.float(4), one];
        } else if line.is("dpreflect", 6) {
            material.effects |= effects::REFLECTION;
            material.reflection.reflection = self.float(1);
            self.numbers(2, &mut material.reflection.reflection_color);
        } else if line.is("dpcamera", 1) {
            material.effects |= effects::CAMERA;
        } else if line.is("dpwater", 12) {
            material.effects |= effects::WATER;
            material.reflection = Reflection {
                limits: [self.float(1), self.float(2)],
                refraction: self.float(3),
                reflection: self.float(4),
                refraction_color: [self.float(5), self.float(6), self.float(7), one],
                reflection_color: [self.float(8), self.float(9), self.float(10), one],
                water_alpha: self.float(11),
                ..material.reflection
            };
        } else if line.is("dpwaterscroll", 3) {
            let inverse = |index| ((1.0 / self.number(index)) as f32).into();
            material.reflection.water_scroll = [inverse(1), inverse(2)];
        } else if line.is("dpglossintensitymod", 2) {
            material.gloss = self.float(1);
        } else if line.is("dpglossexponentmod", 2) {
            material.gloss_exponent = self.float(1);
        } else if line.is("dprtlightambient", 2) {
            material.ambient = self.float(1);
        } else if line.is("dpoffsetmapping", 2) {
            self.relief(&mut material.relief);
        } else if line.is("deformvertexes", 2) {
            self.deform(&mut material.deforms);
        }
    }

    fn relief(&self, relief: &mut Relief) {
        let line = &*self.line;
        relief.technique = find(&OFFSET_MAPPING, line.word(1)).unwrap_or(relief.technique);
        if line.count >= 3 {
            relief.scale = self.float(2);
        }
        if line.count >= 5 {
            let kind = line.word(3);
            let value = self.number(4);
            // One minus a height, which is given in several ways.
            let bias = if is(kind, "bias") {
                value
            } else if is(kind, "match") {
                1.0 - value
            } else if is(kind, "match8") {
                1.0 - value / 255.0
            } else if is(kind, "match16") {
                1.0 - value / 65535.0
            } else {
                return;
            };
            relief.bias = (bias as f32).into();
        }
    }

    fn deform(&self, deforms: &mut Vec<Rule<3>>) {
        // As for changes of coordinates.
        let old = unknown(deforms);
        if old.is_none() && deforms.len() == MAX_DEFORMS {
            return;
        }
        let mut deform = old.unwrap_or_default();
        self.numbers(2, &mut deform.numbers);
        deform.kind = find(&DEFORMS, self.line.word(1)).unwrap_or(0);
        match deform.kind {
            DEFORM_WAVE => self.wave(3, &mut deform),
            DEFORM_MOVE => self.wave(5, &mut deform),
            _ => {}
        }
        deforms.push(deform);
    }

    /// Whether the setting in the second word is what the rest of the line says, or not 0 if there
    /// is no rest.
    fn compare_setting(&self) -> bool {
        let setting = f64::from(self.engine.setting(&self.line.words[1]));
        if self.line.count < 3 {
            return setting != 0.0;
        }
        let operator = self.line.word(2);
        if self.line.count >= 4 {
            let value = self.number(3);
            match operator {
                b"==" => return setting == value,
                b"!=" => return setting != value,
                b">" => return setting > value,
                b"<" => return setting < value,
                b">=" => return setting >= value,
                b"<=" => return setting <= value,
                _ => {}
            }
        }
        let end = "\", or not enough arguments\n";
        self.warn("unknown dpshaderkillifcvar op \"", operator, end);
        false
    }
}

/// Takes the last rule from a list if its kind isn't known.
fn unknown<const N: usize>(rules: &mut Vec<Rule<N>>) -> Option<Rule<N>> {
    if rules.last()?.kind == 0 {
        rules.pop()
    } else {
        None
    }
}

/// Whether `atoi` finds something else than 0.
fn starts_with_number(word: &[u8]) -> bool {
    let start = word.iter().take_while(|x| matches!(x, b' ' | 9..=13));
    let word = &word[start.count()..];
    let digits = word.strip_prefix(b"-").or(word.strip_prefix(b"+"));
    let digits = digits.unwrap_or(word).iter();
    digits
        .take_while(|digit| digit.is_ascii_digit())
        .any(|&digit| digit != b'0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A file whose words have spaces around them.
    struct File<'a> {
        rest: &'a str,
        messages: RefCell<String>,
    }

    impl Engine for File<'_> {
        fn word(&mut self, word: &mut Vec<u8>, lines: bool) -> bool {
            word.clear();
            loop {
                self.rest = self.rest.trim_start_matches(' ');
                if let Some(rest) = self.rest.strip_prefix('\n') {
                    self.rest = rest;
                    if !lines {
                        continue;
                    }
                    word.push(b'\n');
                    return true;
                }
                let end = self.rest.find([' ', '\n']).unwrap_or(self.rest.len());
                let (text, rest) = self.rest.split_at(end);
                self.rest = rest;
                word.extend_from_slice(text.as_bytes());
                return !text.is_empty();
            }
        }

        fn number(&self, name: &Name) -> f64 {
            let text = str::from_utf8(text(name)).unwrap();
            text.parse().unwrap_or(0.0)
        }

        fn flags(&self, text: &[u8]) -> i32 {
            str::from_utf8(text).unwrap().parse().unwrap_or(0)
        }

        fn setting(&self, name: &Name) -> f32 {
            f32::from(text(name) == b"on")
        }

        fn debug(&self, message: &[u8]) {
            *self.messages.borrow_mut() += str::from_utf8(message).unwrap();
        }

        fn warn(&self, message: &[u8]) {
            self.debug(message);
        }

        fn warn_cut(&self, name: &[u8]) {
            self.debug(message!("cut ", name));
        }

        fn prints_all(&self) -> bool {
            false
        }
    }

    fn defaults() -> Defaults {
        Defaults {
            relief: Relief {
                technique: 1,
                scale: 1.0.into(),
                bias: 0.0.into(),
            },
            polygon_offset: [0.0.into(), (-2.0).into()],
            forces_terrain_alpha: false,
            forces_add_alpha: false,
        }
    }

    /// Reads a file, and returns the messages for it.
    fn read(library: &mut Library, text: &str, is_first: bool) -> String {
        let mut file = File {
            rest: text,
            messages: RefCell::default(),
        };
        library.read(&mut file, b"file", is_first, &defaults());
        file.messages.into_inner()
    }

    const WALL: &str = "Wall\n{\nsurfaceparm mine\n{\nmap $lightmap\n}\n{\nmap a/wall\n\
        blendfunc filter\ntcmod scroll 1 2.5\n}\n}\n";

    #[test]
    fn a_wall_has_its_texture_and_flags() {
        let mut library = Library::default();
        library.read_flags(&mut File {
            rest: "{\n}\n{\nmine 64\n}\n",
            messages: RefCell::default(),
        });
        assert_eq!(read(&mut library, WALL, true), "");
        assert!(library.get(b"other").is_none());
        let wall = library.get(b"wALL").unwrap();
        assert_eq!((wall.surface_flags, wall.is_lit), (64, true));
        let layer = &wall.layers[1];
        assert_eq!(layer.blend, [blend::DST_COLOR, blend::ZERO]);
        assert_eq!(*layer.textures[0], *b"a/wall");
        assert_eq!(layer.changes[0].numbers[..2], [1.0, 2.5].map(Number::from));
        // The light is drawn with the main layer.
        let order = wall.order(false).unwrap();
        assert_eq!((order.main, order.background), (1, None));
        assert!(order.before.is_empty() && order.after.is_empty());
    }

    #[test]
    fn the_first_of_two_with_the_same_name_counts() {
        let mut library = Library::default();
        read(&mut library, "a\n{\nnomipmaps\n}\n", true);
        let message = read(&mut library, "a\n{\nnomipmaps\n}\n", false);
        assert_eq!(message, "Shader 'a' already defined\n");
        let message = read(&mut library, "A\n{\n}\n", false);
        assert!(message.ends_with("ignoring mismatching redeclaration\n"));
        assert_eq!(library.get(b"a").unwrap().surface, surface::NOMIPMAPS);
    }

    #[test]
    fn a_setting_can_turn_a_material_off() {
        let mut library = Library::default();
        let killed = "a\n{\ndpshaderkillifcvar on == 1\n{\nmap x\n}\n}\n";
        read(&mut library, killed, true);
        let material = library.get(b"a").unwrap();
        assert!(material.is_killed && material.order(false).is_none());
        // Then another file can have it.
        assert_eq!(read(&mut library, "a\n{\n{\nmap y\n}\n}\n", false), "");
        assert!(library.get(b"a").unwrap().order(false).is_some());
    }

    #[test]
    fn what_comes_before_and_after_the_light_is_kept() {
        let text = "a\n{\n{\nmap x\n}\n{\nmap y\n}\n{\nmap $lightmap\n}\n{\nmap z\n}\n}\n";
        let mut library = Library::default();
        read(&mut library, text, true);
        let order = library.get(b"a").unwrap().order(false).unwrap();
        assert_eq!((order.main, order.before, order.after), (1, 0..1, 3..4));
    }
}
