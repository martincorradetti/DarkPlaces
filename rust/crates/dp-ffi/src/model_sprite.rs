//! Replaces `model_sprite.c`; declared in `model_shared.h`.
//!
//! Loads the sprites of Quake, Half-Life and Quake 2. Servers do this too, but without
//! the images.
//!
//! What is wrong with a file is reported with `Host_Error`, which leaves these functions
//! with `longjmp`. So nothing here has a destructor.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_geometry::polygon::Vec3;
use dp_geometry::portals::Bounds;
use dp_image::palette::Bgra;
use dp_image::sprite::{self, Edges, Frame, Mode, Quake2, Radius, Reader, Version};

use crate::engine::{self, OwnSetting, Setting, dpsnprintf};
use crate::model::{Model, Pass, Scene, SkinFrame, SpriteFrame, Texture};
use crate::raw;

const FILE: &CStr = c"model_sprite.rs";

/// Defines a setting of the client that is saved.
macro_rules! settings {
    ($($name:ident = $value:literal, $description:literal;)*) => {
        $(
            #[doc = concat!("See its description: ", stringify!($name))]
            #[unsafe(no_mangle)]
            pub static $name: OwnSetting = OwnSetting::new(
                Setting::CLIENT | Setting::ARCHIVE,
                match CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) {
                    Ok(name) => name,
                    Err(_) => panic!(),
                },
                $value,
                $description,
            );
        )*

        /// Registers the settings for sprites.
        #[unsafe(no_mangle)]
        pub extern "C" fn Mod_SpriteInit() {
            $($name.register();)*
        }
    };
}

settings! {
    r_mipsprites = c"1", c"mipmaps sprites so they render faster in the distance and do not display noise artifacts";
    r_labelsprites_scale = c"1", c"global scale to apply to label sprites before conversion to HUD coordinates";
    r_labelsprites_roundtopixels = c"1", c"try to make label sprites sharper by rounding their size to 0.5x or 1x and by rounding their position to whole pixels if possible";
    r_overheadsprites_perspective = c"5", c"fake perspective effect for SPR_OVERHEAD sprites";
    r_overheadsprites_pushback = c"15", c"how far to pull the SPR_OVERHEAD sprites toward the eye (used to avoid intersections with 3D models)";
    r_overheadsprites_scalex = c"1", c"additional scale for overhead sprites for x axis";
    r_overheadsprites_scaley = c"1", c"additional scale for overhead sprites for y axis";
    r_track_sprites = c"1", c"track SPR_LABEL* sprites by putting them as indicator at the screen border to rotate to";
    r_track_sprites_flags = c"1", c"1: Rotate sprites accordingly, 2: Make it a continuous rotation";
    r_track_sprites_scalew = c"1", c"width scaling of tracked sprites";
    r_track_sprites_scaleh = c"1", c"height scaling of tracked sprites";
}

/// `TEXF_`: what a texture is for.
mod texture_flag {
    use core::ffi::c_int;

    pub const ALPHA: c_int = 0x1;
    pub const MIPMAP: c_int = 0x2;
    pub const CLAMP: c_int = 0x20;
    pub const PICMIP: c_int = 0x100;
    pub const COMPRESS: c_int = 0x200;
    pub const SPRITE: c_int = 0x8000;
}

/// `MATERIALFLAG_`: how something is drawn.
mod material {
    use core::ffi::c_int;

    pub const ALPHA: c_int = 0x2;
    pub const ADD: c_int = 0x4;
    pub const FULLBRIGHT: c_int = 0x20;
    pub const WALL: c_int = 0x40;
    pub const BLENDED: c_int = 0x1000;
    pub const NOSHADOW: c_int = 0x4000;
}

/// `mod_sprite`
const SPRITE: c_int = 2;
/// `SPR_VP_PARALLEL`: turned to the viewer in all directions.
const PARALLEL: c_int = 2;
/// `ST_SYNC`
const SYNC: c_int = 0;
/// `OFFSETMAPPING_OFF`
const FLAT: c_int = 0;
/// `TRANSPARENTSORT_DISTANCE`
const BY_DISTANCE: c_int = 1;
/// `SUPERCONTENTS_SOLID` and `SUPERCONTENTS_OPAQUE`
const SOLID: c_int = 0x1;
const OPAQUE: c_int = 0x1000;

unsafe extern "C" {
    static gl_texturecompression: Setting;
    static gl_texturecompression_sprites: Setting;
    /// The colors of Quake, of which the last one is invisible.
    static palette_bgra_transparent: [Bgra; 256];

    /// Draws a sprite.
    fn R_Model_Sprite_Draw(ent: *mut c_void);
    /// Loads images that replace something, or returns null.
    fn R_SkinFrame_LoadExternal(
        name: *const c_char,
        textureflags: c_int,
        complain: bool,
        fallbacknotexture: bool,
    ) -> *const SkinFrame;
    /// Makes a texture out of an image, unless there is one with this name.
    fn R_SkinFrame_LoadInternalBGRA(
        name: *const c_char,
        textureflags: c_int,
        skindata: *const Bgra,
        width: c_int,
        height: c_int,
        comparewidth: c_int,
        compareheight: c_int,
        comparecrc: c_int,
        srgb: bool,
    ) -> *const SkinFrame;
    /// What is shown if there is no image.
    fn R_SkinFrame_LoadMissing() -> *const SkinFrame;
    /// Makes a material that only shows an image.
    fn Mod_CreateShaderPass(mempool: *mut c_void, skinframe: *const SkinFrame) -> *mut Pass;
    /// Abandons the frame with `longjmp`, with a message in the manner of `printf`.
    fn Host_Error(format: *const c_char, ...) -> !;
    /// In `rust/bridge_common.c`: whether there is no client.
    fn Bridge_IsDedicated() -> bool;
}

/// The model that is being loaded.
#[derive(Clone, Copy)]
struct Loading {
    model: *mut Model,
    /// Whether it is as bright in the dark.
    fullbright: bool,
}

impl Loading {
    /// Sets what is the same for all sprites.
    ///
    /// # Safety
    ///
    /// `model` must be the model that the engine loads now.
    unsafe fn new(model: *mut Model, format: &'static CStr) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            (*model).data_type = format.as_ptr();
            (*model).kind = SPRITE;
            (*model).draw = Some(R_Model_Sprite_Draw);
            (*model).draw_depth = None;
            (*model).draw_light = ptr::null();
            let name = (*model).name;
            let mut name = name.iter().take_while(|&&c| c != 0);
            Self {
                model,
                fullbright: !name.any(|&c| c == b'!' as c_char),
            }
        }
    }

    /// The name of the model, for messages.
    fn name(self) -> *const c_char {
        // SAFETY: `new` got a model.
        unsafe { (&raw const (*self.model).name).cast() }
    }

    /// Leaves with a message that the file can't be used.
    ///
    /// # Safety
    ///
    /// As for `Host_Error`.
    unsafe fn damaged(self) -> ! {
        // SAFETY: the format fits the argument, and the caller guarantees the rest.
        unsafe { Host_Error(c"%s is damaged".as_ptr(), self.name()) }
    }

    /// Allocates memory for some values, which belongs to the model.
    ///
    /// # Safety
    ///
    /// The model must have a memory pool.
    unsafe fn allocate<T>(self, count: c_int) -> *mut T {
        let size = raw::length(count).saturating_mul(size_of::<T>());
        // SAFETY: the caller guarantees this.
        unsafe { engine::allocate((*self.model).pool, size, FILE, line!()).cast() }
    }

    /// Allocates and sets the lists of scenes, pictures and textures.
    ///
    /// # Safety
    ///
    /// The model must have a memory pool.
    unsafe fn allocate_lists(self, scenes: c_int, frames: c_int) -> Lists {
        // SAFETY: the caller guarantees this.
        unsafe {
            let lists = Lists {
                scenes: self.allocate(scenes),
                frames: self.allocate(frames),
                textures: self.allocate(frames),
            };
            (*self.model).scenes = lists.scenes;
            (*self.model).sprite_frames = lists.frames;
            (*self.model).texture_count = frames;
            (*self.model).textures_per_skin = 1;
            (*self.model).texture_list = lists.textures;
            lists
        }
    }

    /// Prepares the texture for a picture, which is cleared.
    ///
    /// # Safety
    ///
    /// The model must have a memory pool, and the engine a renderer.
    unsafe fn set_texture(self, texture: *mut Texture, skin: *const SkinFrame, additive: bool) {
        // SAFETY: the caller guarantees this.
        unsafe {
            let skin = if skin.is_null() {
                R_SkinFrame_LoadMissing()
            } else {
                skin
            };
            let mut flags = material::WALL;
            if self.fullbright {
                flags |= material::FULLBRIGHT;
            }
            if additive {
                flags |= material::ADD | material::BLENDED | material::NOSHADOW;
            } else if (*skin).has_alpha {
                flags |= material::ALPHA | material::BLENDED | material::NOSHADOW;
            }
            let pass = Mod_CreateShaderPass((*self.model).pool, skin);

            (*texture).offset_mapping = FLAT;
            (*texture).offset_scale = 1.0;
            (*texture).offset_bias = 0.0;
            (*texture).specular_scale = 1.0;
            (*texture).specular_power_scale = 1.0;
            (*texture).base_alpha = 1.0;
            (*texture).base_material = flags;
            (*texture).material = flags;
            (*texture).pass = pass;
            (*texture).passes[0] = pass;
            (*texture).skin = skin;
            (*texture).surface_flags = 0;
            (*texture).contents = if flags & material::BLENDED == 0 {
                SOLID | OPAQUE
            } else {
                SOLID
            };
            (*texture).transparent_sort = BY_DISTANCE;
        }
    }

    /// Sets what depends on all pictures together.
    ///
    /// # Safety
    ///
    /// The model must have at least one scene.
    unsafe fn finish(self, radius: Radius) {
        let radius = radius.get();
        let corner = |x| -> Vec3<f32> { [x; 3] };
        let bounds = Bounds {
            mins: corner(-radius),
            maxs: corner(radius),
        };
        // SAFETY: the caller guarantees this.
        unsafe {
            (*self.model).bounds = [bounds; 3];
            (*self.model).radius = radius;
            (*self.model).radius_squared = radius * radius;
            (*self.model).mesh.animated =
                (*self.model).frame_count > 1 || (*(*self.model).scenes).frame_count > 1;
        }
    }
}

/// The lists of a model, whose lengths are known.
#[derive(Clone, Copy)]
struct Lists {
    scenes: *mut Scene,
    frames: *mut SpriteFrame,
    textures: *mut Texture,
}

impl Lists {
    /// Sets a scene, and names it after its number.
    ///
    /// # Safety
    ///
    /// There must be a scene with this number.
    unsafe fn set_scene(self, index: c_int, first_frame: c_int, frame_count: c_int, rate: f32) {
        // SAFETY: the caller guarantees this, and the format fits the argument.
        unsafe {
            let scene = self.scenes.add(index as usize);
            let name = &raw mut (*scene).name;
            dpsnprintf(
                name.cast(),
                size_of_val(&*name),
                c"frame %i".as_ptr(),
                index,
            );
            (*scene).first_frame = first_frame;
            (*scene).frame_count = frame_count;
            (*scene).frame_rate = rate;
            (*scene).loops = 1;
        }
    }

    /// Sets where a picture is.
    ///
    /// # Safety
    ///
    /// There must be a picture with this number.
    unsafe fn set_frame(self, index: c_int, edges: Edges) {
        let Edges {
            up,
            down,
            left,
            right,
        } = edges;
        // SAFETY: the caller guarantees this.
        unsafe {
            self.frames.add(index as usize).write(SpriteFrame {
                up,
                down,
                left,
                right,
            });
        }
    }
}

/// What a file has besides its pictures.
#[derive(Clone, Copy)]
struct Look<'a> {
    version: Version,
    palette: Option<&'a [Bgra; 256]>,
    additive: bool,
}

/// Which picture of which scene, and how many the scene has.
#[derive(Clone, Copy)]
struct Place {
    scene: c_int,
    frame: c_int,
    count: c_int,
}

impl Place {
    /// The name of an image that can replace the picture. Prints a warning if it is too
    /// long, and also if there would be no space for the word `fog` at the end, as in C.
    fn image_name(self, model: Loading) -> [c_char; 128] {
        let mut name = [0; 128];
        let mut unused = [0; 128];
        let unused = unused.as_mut_ptr();
        let out = name.as_mut_ptr();
        // SAFETY: the formats fit the arguments, and there is as much space.
        unsafe {
            if self.count > 1 {
                let (scene, frame) = (self.scene, self.frame);
                dpsnprintf(out, 128, c"%s_%i_%i".as_ptr(), model.name(), scene, frame);
                dpsnprintf(
                    unused,
                    128,
                    c"%s_%i_%ifog".as_ptr(),
                    model.name(),
                    scene,
                    frame,
                );
            } else {
                dpsnprintf(out, 128, c"%s_%i".as_ptr(), model.name(), self.scene);
                dpsnprintf(unused, 128, c"%s_%ifog".as_ptr(), model.name(), self.scene);
            }
        }
        name
    }
}

/// Loads the image for a picture: a file that replaces it, or what is in the sprite.
/// Returns null if it is empty.
///
/// # Safety
///
/// As for [`Mod_IDSP_Load`], and the engine must have a renderer.
unsafe fn load_image(
    model: Loading,
    look: Look<'_>,
    place: Place,
    frame: &Frame<'_>,
    flags: c_int,
) -> *const SkinFrame {
    if frame.is_empty() {
        return ptr::null();
    }
    let name = place.image_name(model);
    // SAFETY: the caller guarantees this. The memory for the pixels is as large as it has
    // to be, and nothing refers to it after it is freed.
    unsafe {
        let external_flags = flags | texture_flag::COMPRESS;
        let external = R_SkinFrame_LoadExternal(name.as_ptr(), external_flags, false, false);
        if !external.is_null() {
            return external;
        }
        let Some(data) = frame.data() else {
            model.damaged();
        };
        let (width, height) = (frame.width, frame.height);
        let count = width as usize * height as usize;
        let size = count * size_of::<Bgra>();
        let pixels: *mut Bgra = engine::allocate((*model.model).pool, size, FILE, line!()).cast();
        let palette = match look.version {
            Version::TrueColor => None,
            _ => Some(look.palette.unwrap_or(&palette_bgra_transparent)),
        };
        sprite::convert(data, palette, raw::slice_mut(pixels, count));
        let skin = R_SkinFrame_LoadInternalBGRA(
            name.as_ptr(),
            flags,
            pixels,
            width,
            height,
            0,
            0,
            0,
            false,
        );
        engine::free(pixels.cast(), FILE, line!());
        skin
    }
}

/// Loads the pictures of a sprite of Quake or Half-Life.
///
/// # Safety
///
/// As for [`Mod_IDSP_Load`].
unsafe fn load_frames(model: Loading, mut reader: Reader<'_>, look: Look<'_>) {
    let version = look.version;
    // SAFETY: the caller guarantees this. The lists are as long as the scenes and pictures
    // that were counted, and reading them again gives the same.
    unsafe {
        let mut flags =
            texture_flag::SPRITE | texture_flag::PICMIP | texture_flag::ALPHA | texture_flag::CLAMP;
        if r_mipsprites.integer() != 0 {
            flags |= texture_flag::MIPMAP;
        }
        if gl_texturecompression.integer != 0 && gl_texturecompression_sprites.integer != 0 {
            flags |= texture_flag::COMPRESS;
        }

        let scenes = (*model.model).frame_count;
        if scenes < 1 {
            Host_Error(
                c"Mod_Sprite_SharedSetup: Invalid # of frames: %d".as_ptr(),
                scenes,
            );
        }
        let dedicated = Bridge_IsDedicated();
        // The renderer needs a picture for the last scene.
        let frames = match reader.count_frames(version, scenes) {
            Some(frames) if dedicated || frames.last > 0 => frames.all,
            _ => model.damaged(),
        };
        let lists = model.allocate_lists(scenes, frames);

        let mut radius = Radius::default();
        let mut index = 0;
        for i in 0..scenes {
            let scene = reader.scene();
            let Some((scene, interval)) = scene.and_then(|s| Some((s, s.interval?))) else {
                model.damaged();
            };
            if interval < 0.01 {
                Host_Error(c"Mod_Sprite_SharedSetup: invalid interval".as_ptr());
            }
            lists.set_scene(i, index, scene.count, 1.0 / interval);
            for j in 0..scene.count {
                let Some(frame) = reader.frame(version) else {
                    model.damaged();
                };
                let edges = frame.edges();
                lists.set_frame(index, edges);
                radius.add(&edges);
                if !dedicated {
                    let place = Place {
                        scene: i,
                        frame: j,
                        count: scene.count,
                    };
                    let skin = load_image(model, look, place, &frame, flags);
                    let texture = lists.textures.add(index as usize);
                    model.set_texture(texture, skin, look.additive);
                }
                index += 1;
            }
        }
        model.finish(radius);
    }
}

/// The contents of a file, with the zero that the engine puts behind them.
///
/// # Safety
///
/// `buffer` must be a file that the engine loaded, which ends at `bufferend`.
unsafe fn contents<'a>(buffer: *const c_void, bufferend: *const c_void) -> &'a [u8] {
    // SAFETY: the caller guarantees this.
    unsafe {
        let size = bufferend.cast::<u8>().offset_from(buffer.cast::<u8>());
        raw::slice(buffer.cast(), size as usize + 1)
    }
}

/// Loads a sprite of Quake or Half-Life.
///
/// # Safety
///
/// Only the main thread may call this. `mod` must be `loadmodel`, with a memory pool, and
/// `buffer` a file that the engine loaded, which ends at `bufferend`. This may leave with
/// `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_IDSP_Load(
    r#mod: *mut Model,
    buffer: *mut c_void,
    bufferend: *mut c_void,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let model = Loading::new(r#mod, c"SPR1");
        let Some((mut reader, number)) = Reader::new(contents(buffer, bufferend)) else {
            model.damaged();
        };
        let Some(version) = Version::from_number(number) else {
            Host_Error(
                c"Mod_IDSP_Load: %s has wrong version number (%i). Only %i (quake), %i (HalfLife), and %i (sprite32) supported".as_ptr(),
                model.name(),
                number,
                1 as c_int,
                2 as c_int,
                32 as c_int,
            );
        };
        let Some(header) = reader.header(version) else {
            model.damaged();
        };
        (*r#mod).frame_count = header.scenes;
        (*r#mod).sprite_type = header.kind;
        (*r#mod).sync = header.sync;

        let mut palette = None;
        let mut additive = false;
        if version == Version::HalfLife {
            let Some(count) = reader.color_count() else {
                model.damaged();
            };
            let count = c_uint::from(count);
            if count != 256 {
                Host_Error(
                    c"Mod_IDSP_Load: unexpected number of palette colors %i (should be 256)"
                        .as_ptr(),
                    count,
                );
            }
            let Some(mode) = Mode::from_number(header.mode) else {
                // The number in the message is wrong, see bug 76 in `KNOWN_BUGS.md`.
                Host_Error(
                    c"Mod_IDSP_Load: unknown texFormat (%i, should be 0, 1, 2, or 3)".as_ptr(),
                    count,
                );
            };
            palette = reader.palette(mode);
            if palette.is_none() {
                model.damaged();
            }
            additive = mode == Mode::Additive;
        }
        let look = Look {
            version,
            palette: palette.as_ref(),
            additive,
        };
        load_frames(model, reader, look);
    }
}

/// Loads a sprite of Quake 2.
///
/// # Safety
///
/// As for [`Mod_IDSP_Load`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Mod_IDS2_Load(
    r#mod: *mut Model,
    buffer: *mut c_void,
    bufferend: *mut c_void,
) {
    // SAFETY: the caller guarantees this. The lists are as long as the number of pictures.
    unsafe {
        let model = Loading::new(r#mod, c"SPR2");
        let Some(sprite) = Quake2::new(contents(buffer, bufferend)) else {
            model.damaged();
        };
        if sprite.version != 2 {
            Host_Error(
                c"Mod_IDS2_Load: %s has wrong version number (%i should be 2 (quake 2)".as_ptr(),
                model.name(),
                sprite.version,
            );
        }
        let frames = sprite.frames;
        (*r#mod).frame_count = frames;
        if frames < 1 {
            Host_Error(c"Mod_IDS2_Load: Invalid # of frames: %d".as_ptr(), frames);
        }
        (*r#mod).sprite_type = PARALLEL;
        (*r#mod).sync = SYNC;
        if !sprite.is_complete() {
            model.damaged();
        }
        let lists = model.allocate_lists(frames, frames);

        let mut radius = Radius::default();
        for i in 0..frames {
            let Some(edges) = sprite.edges(i) else {
                model.damaged();
            };
            lists.set_scene(i, i, 1, 10.0);
            lists.set_frame(i, edges);
            radius.add(&edges);
        }

        if !Bridge_IsDedicated() {
            let mut flags = texture_flag::SPRITE
                | texture_flag::PICMIP
                | texture_flag::COMPRESS
                | texture_flag::ALPHA
                | texture_flag::CLAMP;
            if r_mipsprites.integer() != 0 {
                flags |= texture_flag::MIPMAP;
            }
            for i in 0..frames {
                let Some(name) = sprite.name(i) else {
                    model.damaged();
                };
                let mut skin = R_SkinFrame_LoadExternal(name.as_ptr(), flags, false, false);
                if skin.is_null() {
                    engine::Con_Printf(
                        c"^1Mod_IDS2_Load: failed to load %s".as_ptr(),
                        name.as_ptr(),
                    );
                    skin = R_SkinFrame_LoadMissing();
                }
                model.set_texture(lists.textures.add(i as usize), skin, false);
            }
        }
        model.finish(radius);
    }
}
