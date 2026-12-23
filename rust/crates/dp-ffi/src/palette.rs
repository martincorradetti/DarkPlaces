//! Replaces `palette.c`; declared in `palette.h`.
//!
//! The renderer reads the tables directly, and the menus change some player colors to
//! make them flicker.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int};
use core::mem;

use dp_image::palette::{self, Bgra, Curve, PlayerColors, QUAKE, Rgb, Variants};

use crate::engine::{self, OwnSetting, Setting};
use crate::file::Contents;
use crate::raw;

/// A table that C code can also read and change.
#[repr(transparent)]
pub struct Table<T>(UnsafeCell<T>);

// SAFETY: the engine only changes the tables while nothing else uses them.
unsafe impl<T: Sync> Sync for Table<T> {}

impl<T> Table<T> {
    const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    fn set(&self, value: T) {
        // SAFETY: always valid, and see above.
        unsafe { *self.0.get() = value };
    }
}

impl<T: Copy> Table<T> {
    /// A copy of the table.
    pub fn get(&self) -> T {
        // SAFETY: as in `set`.
        unsafe { *self.0.get() }
    }
}

/// The file with the colors that players can choose.
#[unsafe(no_mangle)]
pub static r_colormap_palette: OwnSetting = OwnSetting::new(
    Setting::CLIENT,
    c"r_colormap_palette",
    c"gfx/colormap_palette.lmp",
    c"name of a palette lmp file to override the shirt/pants colors of player models. It consists of 16 shirt colors, 16 scoreboard shirt colors, 16 pants colors and 16 scoreboard pants colors",
);

macro_rules! tables {
    ($($(#[$comment:meta])* $name:ident: $type:ty = $empty:expr;)*) => {
        $(
            $(#[$comment])*
            #[unsafe(no_mangle)]
            pub static $name: Table<$type> = Table::new($empty);
        )*
    };
}

tables! {
    /// The palette as it is in the file.
    palette_rgb: [Rgb; 256] = [[0; 3]; 256];
    /// The colors of the players' pants.
    palette_rgb_pantscolormap: [Rgb; 16] = [[0; 3]; 16];
    /// The colors of the players' shirts.
    palette_rgb_shirtcolormap: [Rgb; 16] = [[0; 3]; 16];
    /// The colors for pants in the list of scores.
    palette_rgb_pantsscoreboard: [Rgb; 16] = [[0; 3]; 16];
    /// The colors for shirts in the list of scores.
    palette_rgb_shirtscoreboard: [Rgb; 16] = [[0; 3]; 16];
    /// The palette for the renderer.
    palette_bgra_complete: [Bgra; 256] = [0; 256];
    /// See [`Variants::font`].
    palette_bgra_font: [Bgra; 256] = [0; 256];
    /// See [`Variants::alpha`].
    palette_bgra_alpha: [Bgra; 256] = [0; 256];
    /// See [`Variants::no_players`].
    palette_bgra_nocolormap: [Bgra; 256] = [0; 256];
    /// See [`Variants::no_players_no_glow`].
    palette_bgra_nocolormapnofullbrights: [Bgra; 256] = [0; 256];
    /// See [`Variants::no_glow`].
    palette_bgra_nofullbrights: [Bgra; 256] = [0; 256];
    /// See [`Variants::no_glow_transparent`].
    palette_bgra_nofullbrights_transparent: [Bgra; 256] = [0; 256];
    /// See [`Variants::only_glow`].
    palette_bgra_onlyfullbrights: [Bgra; 256] = [0; 256];
    /// See [`Variants::only_glow_transparent`].
    palette_bgra_onlyfullbrights_transparent: [Bgra; 256] = [0; 256];
    /// See [`Variants::pants`].
    palette_bgra_pantsaswhite: [Bgra; 256] = [0; 256];
    /// See [`Variants::shirt`].
    palette_bgra_shirtaswhite: [Bgra; 256] = [0; 256];
    /// See [`Variants::transparent`].
    palette_bgra_transparent: [Bgra; 256] = [0; 256];
    /// For the images that are part of the engine, see [`palette::embedded`].
    palette_bgra_embeddedpic: [Bgra; 256] = [0; 256];
    /// See [`Variants::features`].
    palette_featureflags: [u8; 256] = [0; 256];
    /// The palette of Quake 2.
    q2palette_bgra_complete: [Bgra; 256] = [0; 256];
}

/// The start of `sys_t`: how the program was started.
#[repr(C)]
struct Program {
    argument_count: c_int,
    arguments: *const *const c_char,
}

type Callback = extern "C" fn();

unsafe extern "C" {
    static sys: Program;
    /// The place of an argument, or 0 if it isn't there.
    fn Sys_CheckParm(name: *const c_char) -> c_int;
    /// Adds a part of the renderer, with what to call when it starts, stops, there is
    /// a new map, and the graphics device was lost and restored.
    fn R_RegisterModule(
        name: *const c_char,
        start: Callback,
        shutdown: Callback,
        newmap: Callback,
        devicelost: Option<Callback>,
        devicerestored: Option<Callback>,
    );
}

/// The number that follows an argument of the program. `None` if there is no such
/// argument, or nothing follows it.
fn argument(name: &CStr) -> Option<f32> {
    // SAFETY: the engine only sets the arguments when it starts. The place is one of
    // them, and the list ends with a null pointer.
    unsafe {
        let place = Sys_CheckParm(name.as_ptr());
        if place == 0 {
            return None;
        }
        let value = *sys.arguments.add(place as usize + 1);
        (!value.is_null()).then(|| engine::atof(value) as f32)
    }
}

/// Limits a value. What isn't a number gives the smallest.
fn bound(min: f64, value: f32, max: f64) -> f32 {
    let value = f64::from(value);
    let value = if value >= min { value.min(max) } else { min };
    value as f32
}

/// Loads the palettes and makes all variants of them.
extern "C" fn load() {
    let curve = Curve {
        prescale: 1.0,
        gamma: bound(0.01, argument(c"-texgamma").unwrap_or(1.0), 10.0),
        scale: bound(0.01, argument(c"-texcontrast").unwrap_or(1.0), 10.0),
        base: bound(0.0, argument(c"-texbrightness").unwrap_or(0.0), 0.95),
        contrast_boost: 1.0,
    };
    let mut brightness = [0; 256];
    for (level, result) in brightness.iter_mut().zip(curve.bytes(256)) {
        *level = result;
    }

    // SAFETY: a C string.
    let file = unsafe { Contents::load(c"gfx/palette.lmp".as_ptr()) };
    let colors = file.and_then(|file| palette::read(file.bytes()));
    let colors = colors.unwrap_or_else(|| {
        // SAFETY: a C string.
        unsafe {
            engine::Con_DPrint(
                c"^3Couldn't load gfx/palette.lmp, falling back on internal palette\n".as_ptr(),
            );
        }
        QUAKE
    });
    palette_rgb.set(colors);
    let complete = palette::opaque(&colors, &brightness);
    palette_bgra_complete.set(complete);

    let path = r_colormap_palette.string();
    // SAFETY: the values of settings are C strings.
    let file = unsafe {
        if *path == 0 {
            None
        } else {
            Contents::load(path)
        }
    };
    let players = PlayerColors::new(file.as_ref().map_or(&[], Contents::bytes), &colors);
    drop(file);
    palette_rgb_shirtcolormap.set(players.shirt);
    palette_rgb_shirtscoreboard.set(players.shirt_scores);
    palette_rgb_pantscolormap.set(players.pants);
    palette_rgb_pantsscoreboard.set(players.pants_scores);

    palette_bgra_embeddedpic.set(palette::embedded());
    set_variants(&complete);
    load_quake2();
}

fn set_variants(complete: &[Bgra; 256]) {
    // SAFETY: a C string.
    let file = unsafe { Contents::load_quietly(c"gfx/colormap.lmp".as_ptr()) };
    let first_glowing = palette::first_glowing(file.as_ref().map_or(&[], Contents::bytes));
    let variants = Variants::new(complete, first_glowing);
    palette_bgra_font.set(variants.font);
    palette_bgra_alpha.set(variants.alpha);
    palette_bgra_nocolormap.set(variants.no_players);
    palette_bgra_nocolormapnofullbrights.set(variants.no_players_no_glow);
    palette_bgra_nofullbrights.set(variants.no_glow);
    palette_bgra_nofullbrights_transparent.set(variants.no_glow_transparent);
    palette_bgra_onlyfullbrights.set(variants.only_glow);
    palette_bgra_onlyfullbrights_transparent.set(variants.only_glow_transparent);
    palette_bgra_pantsaswhite.set(variants.pants);
    palette_bgra_shirtaswhite.set(variants.shirt);
    palette_bgra_transparent.set(variants.transparent);
    palette_featureflags.set(variants.features);
}

/// Loads the palette of Quake 2, if there is one. Its last color stays invisible.
fn load_quake2() {
    // SAFETY: a C string.
    let Some(file) = (unsafe { Contents::load_quietly(c"pics/colormap.pcx".as_ptr()) }) else {
        return;
    };
    let Some(colors) = palette::read_pcx(file.bytes()) else {
        // C doesn't free the memory here, see `KNOWN_BUGS.md`.
        mem::forget(file);
        return;
    };
    let mut colors = palette::opaque(&colors, &core::array::from_fn(|i| i as u8));
    colors[255] = 0;
    q2palette_bgra_complete.set(colors);
}

/// For the parts of the renderer's life in which there is nothing to do.
extern "C" fn nothing() {}

/// Loads the palettes, now and each time the renderer starts.
#[unsafe(no_mangle)]
pub extern "C" fn Palette_Init() {
    // SAFETY: a C string and functions that can be called at any time.
    unsafe {
        R_RegisterModule(c"Palette".as_ptr(), load, nothing, nothing, None, None);
    }
    r_colormap_palette.register();
    load();
}

/// Calculates how bright each level of a color becomes, in 8 bits.
///
/// # Safety
///
/// `out` must be writable for `rampsize` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuildGammaTable8(
    prescale: f32,
    gamma: f32,
    scale: f32,
    base: f32,
    contrastboost: f32,
    out: *mut u8,
    rampsize: c_int,
) {
    let curve = Curve {
        prescale,
        gamma,
        scale,
        base,
        contrast_boost: contrastboost,
    };
    for (i, level) in curve.bytes(raw::length(rampsize) as u32).enumerate() {
        // SAFETY: the caller guarantees this.
        unsafe { out.add(i).write(level) };
    }
}

/// Calculates how bright each level of a color becomes, in 16 bits.
///
/// # Safety
///
/// `out` must be writable for `rampsize` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BuildGammaTable16(
    prescale: f32,
    gamma: f32,
    scale: f32,
    base: f32,
    contrastboost: f32,
    out: *mut u16,
    rampsize: c_int,
) {
    let curve = Curve {
        prescale,
        gamma,
        scale,
        base,
        contrast_boost: contrastboost,
    };
    for (i, level) in curve.words(raw::length(rampsize) as u32).enumerate() {
        // SAFETY: the caller guarantees this.
        unsafe { out.add(i).write(level) };
    }
}
