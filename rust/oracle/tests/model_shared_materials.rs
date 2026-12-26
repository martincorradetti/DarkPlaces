//! The functions for materials in `model_shared.c` against their Rust replacement: the same
//! materials, layers, textures, messages and blocks of memory.

use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::{offset_of, size_of};
use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::cvar::{Cvar_Get, cvars_all};
use dp_ffi::model::{Model, Pass, SkinFrame, Texture};
use dp_ffi::model_shared_materials::*;
use dp_ffi::skins::{Replacement, Skin};
use dp_oracle::cvar::{c_Cvar_Get, c_cvars_all};
use dp_oracle::files::with_files;
use dp_oracle::image::oracle_prepare_images;
use dp_oracle::prvm_edict_loader::{oracle_loader_pool, oracle_program_memory};
use dp_oracle::{Rng, console, model_shared_materials::*};

/// The functions of one version.
struct Version {
    forget: unsafe extern "C" fn(),
    load_all: unsafe extern "C" fn(),
    load: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *mut Texture,
        *const c_char,
        bool,
        bool,
        c_int,
        c_int,
    ) -> bool,
    custom: unsafe extern "C" fn(
        *mut c_void,
        *mut Texture,
        *const c_char,
        c_int,
        c_int,
        *const SkinFrame,
    ),
    unload: unsafe extern "C" fn(*mut Texture, bool),
    skins: unsafe extern "C" fn() -> *mut Skin,
    free_skins: unsafe extern "C" fn(*mut Skin),
    count: unsafe extern "C" fn(*const Skin) -> c_int,
}

unsafe extern "C" fn forget() {
    Mod_FreeQ3Shaders();
}

const C: Version = Version {
    forget: c_Mod_FreeQ3Shaders,
    load_all: c_Mod_LoadQ3Shaders,
    load: c_Mod_LoadTextureFromQ3Shader,
    custom: c_Mod_LoadCustomMaterial,
    unload: c_Mod_UnloadCustomMaterial,
    skins: c_Mod_LoadSkinFiles,
    free_skins: c_Mod_FreeSkinFiles,
    count: c_Mod_CountSkinFiles,
};
const RUST: Version = Version {
    forget,
    load_all: Mod_LoadQ3Shaders,
    load: Mod_LoadTextureFromQ3Shader,
    custom: Mod_LoadCustomMaterial,
    unload: Mod_UnloadCustomMaterial,
    skins: Mod_LoadSkinFiles,
    free_skins: Mod_FreeSkinFiles,
    count: Mod_CountSkinFiles,
};

/// All threads use the same settings and materials. The settings that materials can ask for exist.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<bool> = Mutex::new(false);
    static GUARD: Mutex<()> = Mutex::new(());
    let guard = GUARD.lock().unwrap_or_else(PoisonError::into_inner);
    let mut is_ready = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if !*is_ready {
        for (name, value) in [
            (c"set_one", c"1"),
            (c"set_two", c"2.5"),
            (c"set_zero", c"0"),
        ] {
            let [name, value] = [name.as_ptr(), value.as_ptr()];
            // SAFETY: C strings, and only this thread uses the settings now.
            unsafe {
                c_Cvar_Get(&raw mut c_cvars_all, name, value, 1, ptr::null());
                Cvar_Get(&raw mut cvars_all, name, value, 1, ptr::null());
            }
        }
        *is_ready = true;
    }
    guard
}

/// What was printed since the last call.
/// Warnings about texts that are too long have the name and line of a function, which are different.
fn printed() -> String {
    let text = String::from_utf8_lossy(&console()).into_owned();
    if !text.contains(": src string unterminated") {
        return text;
    }
    let line = |line: &str| match line.split_once(": src string unterminated") {
        Some((function, rest)) => {
            let (function, _) = function.rsplit_once(':').unwrap();
            format!("{} is too long{rest}\n", function.replace("c_", ""))
        }
        None => format!("{line}\n"),
    };
    text.lines().map(line).collect()
}

#[test]
fn layouts_match() {
    let reflection = offset_of!(Texture, reflection);
    let rust = [
        size_of::<Texture>(),
        offset_of!(Texture, base_alpha),
        offset_of!(Texture, passes),
        offset_of!(Texture, pass_ranges),
        offset_of!(Texture, reflection_cube),
        reflection,
        reflection + 13 * 4,
        offset_of!(Texture, refractive_index),
        offset_of!(Texture, deforms),
        offset_of!(Texture, ambient),
        offset_of!(Texture, quake2_contents),
        offset_of!(Texture, polygon_offsets),
        offset_of!(Texture, polygon_offsets) + 4,
        size_of::<Pass>(),
        offset_of!(Pass, skins),
        offset_of!(Pass, changes),
        size_of::<Skin>(),
        size_of::<usize>(),
        size_of::<Replacement>(),
        size_of::<usize>() + 128,
        offset_of!(SkinFrame, base),
        offset_of!(SkinFrame, has_alpha),
        offset_of!(Model, brush) + offset_of!(dp_ffi::model::Brush, sky),
        offset_of!(Model, skin_count),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for all of them.
    let count = unsafe { oracle_material_layout(c.as_mut_ptr()) };
    assert_eq!(c[..count], rust);
}

const NAMES: [&str; 12] = [
    "wall",
    "textures/a/b",
    "models/player",
    "SKY",
    "lava1",
    "$lightmap",
    "noshader",
    "$whiteimage",
    "common/nodraw",
    "textures/common/nodraw",
    "x",
    "models/weapons/a_very_long_name_that_does_not_fit_into_the_space_for_the_name_of_a_texture",
];

/// The materials that a test asks for.
const ASKED: [&str; 14] = [
    "wall",
    "WALL",
    "textures/a/b",
    "models/player",
    "sky",
    "lava1",
    "noshader",
    "common/nodraw",
    "textures/common/nodraw",
    "x",
    "",
    "missing",
    "other/name",
    "models/weapons/a_very_long_name_that_does_not_fit_into_the_space_for_the_name_of_a_texture",
];

fn pick<'a>(rng: &mut Rng, of: &[&'a str]) -> &'a str {
    of[rng.below(of.len())]
}

/// Mostly a number.
fn number(rng: &mut Rng) -> String {
    match rng.below(12) {
        0 => "0".into(),
        1 => "-1".into(),
        2 => "word".into(),
        3 => ".5".into(),
        4 => "1e30".into(),
        5 => "0x10".into(),
        _ => format!("{:.3}", rng.signed() * 10.0),
    }
}

fn numbers(rng: &mut Rng, most: usize) -> String {
    let count = rng.below(most + 1);
    (0..count).map(|_| format!(" {}", number(rng))).collect()
}

const WAVES: &str = "sin square Triangle sawtooth inversesawtooth noise none user1sin user9noise user \
    user2 user33 userxsquare other";
const BLENDS: &str = "gl_one GL_ONE GL_ZERO GL_SRC_COLOR GL_SRC_ALPHA GL_DST_COLOR GL_DST_ALPHA \
    GL_ONE_MINUS_SRC_COLOR GL_ONE_MINUS_SRC_ALPHA GL_ONE_MINUS_DST_COLOR GL_ONE_MINUS_DST_ALPHA GL_X";
const COLORS: &str = "identity const entity exactvertex identitylighting lightingdiffuse \
    lightingdiffuse oneminusentity oneminusvertex vertex Vertex other";
const OPACITIES: &str = "identity const entity lightingspecular oneminusentity oneminusvertex portal \
    vertex vertex Vertex other";
const CHANGES: &str = "entitytranslate rotate scale scroll page transform turb other";
const SURFACES: &str = "alphashadow areaportal botclip clusterportal detail donotenter dust hint fog \
    lava lightfilter lightgrid metalsteps nodamage nodlight nodraw nodrop noimpact nolightmap nomarks \
    nomipmaps nonsolid origin playerclip sky slick slime structural trans water pointlight antiportal \
    skip custom1 CUSTOM2 unknown";
const DEFORMS: &str = "projectionshadow autosprite autosprite2 text0 text1 text2 text3 text4 text5 \
    text6 text7 bulge normal move other";

fn word(rng: &mut Rng, of: &str) -> String {
    let words: Vec<_> = of.split_whitespace().collect();
    pick(rng, &words).to_owned()
}

/// A line of a layer.
fn layer_line(rng: &mut Rng) -> String {
    match rng.below(24) {
        0..5 => format!("map {}", pick(rng, &NAMES)),
        5 => format!("clampmap {}", pick(rng, &NAMES)),
        6 | 7 => {
            let count = [1, 3, 8, 70][rng.below(4)];
            let names: String = (0..rng.below(count + 1))
                .map(|_| format!(" {}", pick(rng, &NAMES)))
                .collect();
            let kind = pick(rng, &["animmap", "animclampmap", "AnimMap"]);
            format!("{kind} {}{names}", number(rng))
        }
        8 => format!(
            "blendfunc {}",
            pick(rng, &["add", "addalpha", "filter", "blend", "other"])
        ),
        9..12 => format!("blendfunc {} {}", word(rng, BLENDS), word(rng, BLENDS)),
        12 => "blendFunc GL_SRC_ALPHA GL_ONE_MINUS_SRC_ALPHA".into(),
        13 => format!("alphafunc {}", pick(rng, &["GE128", "", "GT0"])),
        14 | 15 => format!("rgbgen {}{}", word(rng, COLORS), numbers(rng, 5)),
        16 | 17 => format!("alphagen {}{}", word(rng, OPACITIES), numbers(rng, 3)),
        18 => {
            let kind = pick(rng, &["rgbgen", "alphagen", "tcmod"]);
            let wave = if kind == "tcmod" { "stretch" } else { "wave" };
            format!("{kind} {wave} {}{}", word(rng, WAVES), numbers(rng, 6))
        }
        19 => {
            let kind = pick(
                rng,
                &[
                    "base",
                    "texture",
                    "environment",
                    "lightmap",
                    "vector",
                    "other",
                ],
            );
            format!(
                "{} {kind}{}",
                pick(rng, &["tcgen", "texgen"]),
                numbers(rng, 8)
            )
        }
        20..23 => format!("tcmod {}{}", word(rng, CHANGES), numbers(rng, 8)),
        _ => format!(
            "{} {}",
            pick(rng, &["depthwrite", "map", "rgbgen", "tcmod"]),
            number(rng)
        ),
    }
}

/// A line of a material that isn't in a layer.
fn material_line(rng: &mut Rng) -> String {
    let start = pick(rng, &["dp", "dp_", "DP_", "dp"]);
    let mut all = |count: usize| -> String {
        let less = usize::from(rng.below(6) == 0);
        (0..count - less)
            .map(|_| format!(" {}", number(rng)))
            .collect()
    };
    let [four, five, eleven, two] = [4, 5, 11, 2].map(&mut all);
    match rng.below(36) {
        0..8 => format!("surfaceparm {}", word(rng, SURFACES)),
        8 => format!("{start}shadow"),
        9 => format!("{start}noshadow"),
        10 => format!("{start}nortlight"),
        11 => format!("{start}reflectcube {}", pick(rng, &["cubes/a", ""])),
        12 => format!("{start}meshcollisions"),
        13 | 14 => {
            let kind = pick(rng, &["shaderkillifcvarzero", "noshaderkillifcvarzero"]);
            let name = pick(rng, &["set_one", "set_two", "set_zero", "set_nothing", ""]);
            format!("{start}{kind} {name}")
        }
        15..18 => {
            let kind = pick(rng, &["shaderkillifcvar", "noshaderkillifcvar"]);
            let name = pick(rng, &["set_one", "set_two", "set_zero", "set_nothing", ""]);
            let how = pick(rng, &["", "==", "!=", "<", ">", "<=", ">=", "~"]);
            let value = pick(rng, &["", "0", "1", "2.5", "3"]);
            format!("{start}{kind} {name} {how} {value}")
        }
        18 => format!("sky {}", pick(rng, &["env/a", "", "env/long_name"])),
        19 => {
            let first = pick(rng, &["env/b", "-", "512", "0", ""]);
            format!("skyparms {first} {}", pick(rng, &["-", "128 -", ""]))
        }
        20 => format!(
            "cull {}",
            pick(rng, &["disable", "none", "TwoSided", "back", ""])
        ),
        21 => "nomipmaps".into(),
        22 => "nopicmip".into(),
        23 => "polygonoffset".into(),
        24 => format!("{start}polygonoffset{}", numbers(rng, 3)),
        25 => {
            let kind = pick(rng, &["sky", "distance", "hud", "HUD", "other", ""]);
            format!("{start}transparentsort {kind}")
        }
        26 => format!("{start}refract{four}"),
        27 => format!("{start}reflect{five}"),
        28 => format!("{start}camera"),
        29 => format!("{start}water{eleven}"),
        30 => format!("{start}waterscroll{two}"),
        31 => {
            let kind = pick(
                rng,
                &["glossintensitymod", "glossexponentmod", "rtlightambient"],
            );
            format!("{start}{kind}{}", numbers(rng, 2))
        }
        32 => {
            let kind = pick(
                rng,
                &[
                    "disable", "none", "off", "default", "normal", "linear", "relief", "x",
                ],
            );
            let bias = pick(rng, &["bias", "match", "match8", "match16", "x", ""]);
            format!(
                "{start}offsetmapping {kind}{} {bias}{}",
                numbers(rng, 1),
                numbers(rng, 1)
            )
        }
        33 => format!("deformvertexes {}{}", word(rng, DEFORMS), numbers(rng, 5)),
        34 => {
            let waves = [word(rng, WAVES), numbers(rng, 5)];
            let place = number(rng);
            match rng.below(2) {
                0 => format!("deformvertexes wave {place} {}{}", waves[0], waves[1]),
                _ => format!("deformvertexes move {place} 1 2 {}{}", waves[0], waves[1]),
            }
        }
        _ => format!(
            "{} {}",
            pick(rng, &["surfaceparm", "qer_editorimage", "q3map_sun"]),
            number(rng)
        ),
    }
}

/// The end of a line, sometimes with a comment.
fn end(rng: &mut Rng) -> &'static str {
    match rng.below(24) {
        0 => " // comment }\n",
        1 => "\n\n",
        2 => " /* { */\n",
        3 => "\r\n",
        // The next line is a part of this one.
        4 => "  ",
        _ => "\n",
    }
}

/// A material file. Not all of them are complete. The first one that exists sets all words.
fn materials(rng: &mut Rng, is_first: bool) -> String {
    // Words that a line doesn't have come from lines before.
    let start: String = (0..68).map(|n| format!(" w{n}")).collect();
    let mut out = String::new();
    if is_first {
        out += &format!("start\n{{\n{start}\n}}\n");
    }
    // Either of models with highlights and few layers, or of maps, with many layers.
    let is_model = rng.below(2) == 0;
    for _ in 0..rng.below(9) {
        out += pick(rng, &NAMES);
        out += pick(rng, &["\n{\n", "\n{\n", " {\n", "\n{ "]);
        for _ in 0..rng.below(7) {
            let count = if rng.below(30) == 0 { 6 } else { 1 };
            out += &format!("{}\n", material_line(rng)).repeat(count);
            out.pop();
            out += end(rng);
        }
        let layers = [0, 1, 2, 2, 3, 3, 4, if is_model { 4 } else { 9 }][rng.below(8)];
        for _ in 0..layers {
            out += "{\n";
            for _ in 0..rng.below(7) {
                let count = if rng.below(50) == 0 { 10 } else { 1 };
                out += &format!("{}\n", layer_line(rng)).repeat(count);
                out.pop();
                out += end(rng);
            }
            out += "}\n";
            if rng.below(8) == 0 {
                out += &material_line(rng);
                out += end(rng);
            }
        }
        out += "}\n";
        if rng.below(60) == 0 {
            out += pick(rng, &["}", "{", "name\nname2\n", "\"open"]);
        }
    }
    if rng.below(12) == 0 {
        out.truncate(rng.below(out.len() + 1));
    }
    if is_model {
        out.replace("  ", "\n")
    } else {
        out.replace("lightingspecular", "wave")
    }
}

/// The file with a game's own flags.
fn flags(rng: &mut Rng) -> String {
    let start = pick(
        rng,
        &["{\n}\n{\n", "{ a 1 b 2 }\n{\n", "{\n}\n{\n", "", "{", "{}"],
    );
    let mut out = start.to_owned();
    for _ in 0..rng.below(5) {
        let name = pick(rng, &["custom1", "custom2", "CUSTOM1", "lava"]);
        out += &format!(
            "{name} {}\n",
            pick(rng, &["0x100000", "7", "010", "-1", "x"])
        );
    }
    out + pick(rng, &["}\n", "", "last"])
}

/// Loads materials, and returns everything that this did.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn load(version: &Version, seed: u64) -> String {
    let rng = &mut Rng(seed);
    let mut out = String::new();
    let custom = (rng.below(3) > 0).then(|| flags(rng));
    let count = 1 + rng.below(3);
    // The first one could be missing, too.
    let is_first_missing = rng.below(20) == 0;
    let first = usize::from(is_first_missing);
    let texts: Vec<_> = (0..count).map(|n| materials(rng, n == first)).collect();
    let names = [
        c"scripts/a.shader",
        c"scripts/b.shader",
        c"scripts/c.shader",
    ];
    let mut files = vec![(
        c"scripts/custinfoparms.txt",
        custom.as_ref().map(|text| text.as_bytes()),
    )];
    for (index, text) in texts.iter().enumerate() {
        let data = (index > 0 || !is_first_missing).then_some(text.as_bytes());
        files.push((names[index], data));
    }
    let mut found: String = names[..count]
        .iter()
        .map(|name| format!("{}\n", name.to_str().unwrap()))
        .collect();
    if rng.below(40) == 0 {
        found.clear();
    }
    let found = CString::new(found).unwrap();
    let insane = c_int::from(rng.below(4) == 0);
    let logs = [rng.below(2) as c_int, rng.below(2) as c_int];
    let settings = rng.below(16) as u32;
    let size = rng.signed() as f32;
    let is_dedicated = rng.below(8) == 0;
    // SAFETY: all of this is valid when it's only zeros, and the caller has the lock.
    unsafe {
        let model =
            Box::into_raw(Box::new(std::mem::MaybeUninit::<Model>::zeroed())).cast::<Model>();
        let has_model = rng.below(8) > 0;
        oracle_prepare_images(0, 0, 0, found.as_ptr());
        oracle_set_materials(
            if has_model { model } else { ptr::null_mut() },
            settings,
            size,
            logs[0],
            insane,
            logs[1],
            is_dedicated,
        );
        let pool = oracle_loader_pool(1);
        with_files(&files, || {
            (version.forget)();
            if rng.below(2) == 0 {
                (version.load_all)();
            }
            let mut asked = ASKED;
            asked.rotate_right(rng.below(2));
            for name in asked {
                let texture = Box::into_raw(Box::new(std::mem::MaybeUninit::<Texture>::zeroed()))
                    .cast::<Texture>();
                (*texture).surface_flags = [0, 0, 0x80, 4][rng.below(4)];
                (*texture).quake2_contents = rng.below(2) as c_int * 5;
                (*texture).polygon_offsets = [0.5, 0.25];
                // Some textures have had a layer before.
                let mut old = std::mem::MaybeUninit::<Pass>::zeroed();
                if rng.below(4) == 0 {
                    (*texture).pass = old.as_mut_ptr();
                }
                let name = CString::new(name).unwrap();
                let texture_flags = rng.bits() as c_int & 0xffff;
                let material_flags = 0x40 | (rng.below(2) as c_int * 0x2000_0000);
                let [warns, fallback] = [0; 2].map(|_| rng.below(2) == 0);
                let is_found = (version.load)(
                    pool,
                    c"maps/test.bsp".as_ptr(),
                    texture,
                    match rng.below(30) {
                        0 => ptr::null(),
                        // It can be the name of the texture.
                        1..8 if name.count_bytes() < 64 => {
                            let own = (&raw mut (*texture).name).cast::<c_char>();
                            ptr::copy_nonoverlapping(name.as_ptr(), own, name.count_bytes() + 1);
                            own
                        }
                        _ => name.as_ptr(),
                    },
                    warns,
                    fallback,
                    texture_flags,
                    material_flags,
                );
                out += &printed();
                out += &format!("{is_found}\n");
                oracle_print_material(texture);
                let mut bytes = 0;
                let blocks = oracle_program_memory(1, &mut bytes, false);
                out += &format!("{}{blocks} blocks, {bytes} bytes\n", printed());
                (version.unload)(texture, rng.below(2) == 0);
                oracle_print_material(texture);
                drop(Box::from_raw(
                    texture.cast::<std::mem::MaybeUninit<Texture>>(),
                ));
                out += &printed();
                assert_eq!(oracle_program_memory(1, &mut bytes, false), 0);
            }
            (version.forget)();
        });
        let sky = CStr::from_ptr((&raw const (*model).brush.sky).cast());
        out += &format!("sky {}\n{}", sky.to_str().unwrap(), printed());
        drop(Box::from_raw(model.cast::<std::mem::MaybeUninit<Model>>()));
        oracle_set_materials(ptr::null_mut(), 0, 0.0, 0, 0, 0, false);
    }
    out
}

/// Compares two texts and shows only where they differ.
fn assert_same(c: &str, rust: &str, seed: u64) {
    for (line, (c, rust)) in c.lines().zip(rust.lines()).enumerate() {
        assert_eq!(c, rust, "seed {seed}, line {line}");
    }
    assert_eq!(c.len(), rust.len(), "seed {seed}");
}

#[test]
fn materials_match() {
    let _guard = lock();
    let mut all = BTreeSet::<&str>::new();
    let expected = [
        "loaded shader for",
        "killing shader",
        "using fallback noshader",
        "using fallback nodraw",
        "No shader found",
        "could not load texture",
        "cubemap cubes/a",
        "unknown rgbgen",
        "unknown alphagen",
        "unknown tcgen",
        "unknown tcmod",
        "too many tcmods",
        "unknown surfaceparm",
        "unknown dpshaderkillifcvar op",
        "unknown dptransparentsort",
        "unknown wavefunc",
        "expected \"{\"",
        "contentflags section",
        "surfaceflags section",
        "contents 5",
        "purge image",
        "sky env/a_",
        "sky env/b_",
        "layer 7: ",
        "behind 1",
        "behind -1",
        "Mod_LoadQ3Shaders is too long",
        "Mod_LoadTextureFromQ3Shader is too long",
    ];
    for seed in 0..3000 {
        // SAFETY: this has the lock.
        let [c, rust] = unsafe { [load(&C, seed), load(&RUST, seed)] };
        assert_same(&c, &rust, seed);
        all.extend(expected.iter().filter(|text| c.contains(**text)));
    }
    let missing: Vec<_> = expected
        .iter()
        .filter(|text| !all.contains(*text))
        .collect();
    assert!(missing.is_empty(), "{missing:?} never happened");
}

#[test]
fn custom_materials_match() {
    let _guard = lock();
    let run = |version: &Version| {
        let mut out = String::new();
        // SAFETY: this has the lock, and everything is valid when it's only zeros.
        unsafe {
            for (settings, extra) in [(0, 0), (1, 1)] {
                oracle_set_materials(ptr::null_mut(), settings, 1.0, 0, 0, extra, false);
                for (name, flags) in [(c"first", 0x40), (c"", 0), (c"sky", 0x80)] {
                    for has_skin in [false, true] {
                        let texture =
                            Box::into_raw(Box::new(std::mem::MaybeUninit::<Texture>::zeroed()))
                                .cast::<Texture>();
                        (*texture).name[0] = b'o';
                        (*texture).background_skin = R_SkinFrame_LoadMissing();
                        let skin = if has_skin {
                            R_SkinFrame_LoadMissing()
                        } else {
                            ptr::null()
                        };
                        let pool = oracle_loader_pool(1);
                        (version.custom)(pool, texture, name.as_ptr(), 9, flags, skin);
                        oracle_print_material(texture);
                        (version.unload)(texture, true);
                        oracle_print_material(texture);
                        // The name can be the one of the texture.
                        (*texture).name = [b'x'; 64];
                        (*texture).name[3] = 0;
                        (version.custom)(
                            pool,
                            texture,
                            (*texture).name.as_ptr().cast(),
                            1,
                            0,
                            skin,
                        );
                        oracle_print_material(texture);
                        (version.unload)(texture, false);
                        drop(Box::from_raw(
                            texture.cast::<std::mem::MaybeUninit<Texture>>(),
                        ));
                    }
                }
                out += &printed();
            }
            let mut bytes = 0;
            assert_eq!(oracle_program_memory(1, &mut bytes, false), 0);
        }
        out
    };
    let c = run(&C);
    assert_same(&c, &run(&RUST), 0);
    assert!(c.contains("does not have MATERIALFLAG_WALL"));
}

unsafe extern "C" {
    fn R_SkinFrame_LoadMissing() -> *const SkinFrame;
}

/// A file with materials for the meshes of a model.
fn skin_file(rng: &mut Rng) -> String {
    let mut out = String::new();
    for _ in 0..rng.below(9) {
        let mesh = pick(rng, &["U_Head", "body", "tag_head", "\"a b\"", NAMES[11]]);
        let material = pick(rng, &NAMES);
        out += &match rng.below(9) {
            0 => format!("replace {mesh} {material}"),
            1 => format!("replace {mesh}"),
            2 => format!("replace \"{mesh}\" {material} 3 4"),
            3 => format!("{mesh},"),
            4 => mesh.to_owned(),
            5 => (0..8 + rng.below(5)).map(|n| format!("{n} ")).collect(),
            6 => String::new(),
            _ => format!("{mesh},{material}"),
        };
        out += end(rng);
    }
    out
}

/// Loads and frees such files, and returns everything that this did.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn load_skins(version: &Version, seed: u64) -> String {
    let rng = &mut Rng(seed);
    let texts: Vec<_> = (0..rng.below(5)).map(|_| skin_file(rng)).collect();
    let names: Vec<_> = (0..texts.len())
        .map(|n| CString::new(format!("models/a.md3_{n}.skin")).unwrap())
        .collect();
    let files: Vec<_> = names
        .iter()
        .zip(&texts)
        .map(|(name, text)| (name.as_c_str(), Some(text.as_bytes())))
        .collect();
    // SAFETY: a model is valid when it's only zeros, and the caller has the lock.
    unsafe {
        let model =
            Box::into_raw(Box::new(std::mem::MaybeUninit::<Model>::zeroed())).cast::<Model>();
        let name = c"models/a.md3";
        ptr::copy_nonoverlapping(name.as_ptr(), (&raw mut (*model).name).cast(), 13);
        (*model).pool = oracle_loader_pool(1);
        (*model).skin_count = 7;
        oracle_prepare_images(0, 0, 0, c"".as_ptr());
        oracle_set_materials(model, 0, 0.0, rng.below(2) as c_int, 0, 0, false);
        let skins = with_files(&files, || (version.skins)());
        oracle_print_skins(skins);
        let count = (version.count)(skins);
        let mut bytes = 0;
        let blocks = oracle_program_memory(1, &mut bytes, false);
        (version.free_skins)(skins);
        let mut rest = 0;
        assert_eq!(oracle_program_memory(1, &mut rest, false), 0);
        drop(Box::from_raw(model.cast::<std::mem::MaybeUninit<Model>>()));
        oracle_set_materials(ptr::null_mut(), 0, 0.0, 0, 0, 0, false);
        format!(
            "{}{count} files, {blocks} blocks, {bytes} bytes\n",
            printed()
        )
    }
}

#[test]
fn skins_match() {
    let _guard = lock();
    let mut all = String::new();
    for seed in 0..2000 {
        // SAFETY: this has the lock.
        let [c, rust] = unsafe { [load_skins(&C, seed), load_skins(&RUST, seed)] };
        assert_same(&c, &rust, seed);
        all += &c;
    }
    for text in [
        "too many statements",
        "wrong number of parameters",
        "does not look like",
        "shader replacement",
        "\n0 files",
        "\n4 files",
    ] {
        assert!(all.contains(text), "{text}");
    }
}

/// Loads one texture, and returns everything that this printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn load_one(version: &Version, files: &[(&CStr, Option<&[u8]>)]) -> String {
    // SAFETY: a texture is valid when it's only zeros, and the caller has the lock.
    unsafe {
        oracle_prepare_images(0, 0, 0, c"scripts/a.shader\nscripts/b.shader\n".as_ptr());
        oracle_set_materials(ptr::null_mut(), 0, 1.0, 0, 0, 0, false);
        let pool = oracle_loader_pool(1);
        let texture =
            Box::into_raw(Box::new(std::mem::MaybeUninit::<Texture>::zeroed())).cast::<Texture>();
        with_files(files, || {
            (version.forget)();
            let [model, name] = [c"m", c"a"].map(CStr::as_ptr);
            (version.load)(pool, model, texture, name, true, true, 0, 0);
            (version.forget)();
        });
        oracle_print_material(texture);
        (version.unload)(texture, false);
        drop(Box::from_raw(
            texture.cast::<std::mem::MaybeUninit<Texture>>(),
        ));
    }
    printed()
}

#[test]
fn many_flags_and_the_same_material_twice_match() {
    let _guard = lock();
    let flags: String = (0..258).map(|n| format!("flag{n} {n}\n")).collect();
    let flags = format!("{{\n}}\n{{\n{flags}}}\n");
    let same = "a\n{\nsurfaceparm flag255\n{\nmap x\n}\n}\n";
    let empty = "b\n{\n{\n}\n}\n".repeat(2);
    let first = format!("{same}{same}{empty}c\n{{\nsurfaceparm flag256\ncull none\n}}\n");
    // The word is from the last line of the other file.
    let second = "d\n{\ndpreflectcube\n}\nA\n{\n}\n";
    let files = [
        (c"scripts/custinfoparms.txt", Some(flags.as_bytes())),
        (c"scripts/a.shader", Some(first.as_bytes())),
        (c"scripts/b.shader", Some(second.as_bytes())),
    ];
    // SAFETY: this has the lock.
    let [c, rust] = unsafe { [load_one(&C, &files), load_one(&RUST, &files)] };
    assert_same(&c, &rust, 0);
    for text in [
        "max 256 surfaceflags",
        "'a' already defined, ignoring mismatching",
        "'b' already defined\n",
        "unknown surfaceparm \"flag256\"",
    ] {
        assert!(c.contains(text), "{text}");
    }
    assert!(!c.contains("\"flag255\""));
}

#[test]
fn words_of_the_file_before_match() {
    let _guard = lock();
    let files = [
        (c"scripts/a.shader", Some(&b"b\n{\ncull cubes/a\n}\n"[..])),
        (c"scripts/b.shader", Some(&b"a\n{\ndpreflectcube\n}\n"[..])),
    ];
    // SAFETY: this has the lock.
    let [c, rust] = unsafe { [load_one(&C, &files), load_one(&RUST, &files)] };
    assert!(c.contains("cubemap cubes/a"));
    assert_same(&c, &rust, 0);
}
