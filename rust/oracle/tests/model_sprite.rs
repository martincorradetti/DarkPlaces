//! `model_sprite.c` against its Rust replacement: the same models, images and messages.

use std::ffi::{CStr, CString, c_int, c_void};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::model::{Mesh, Model, Scene, SkinFrame, SpriteFrame, Texture};
use dp_ffi::model_sprite::*;
use dp_geometry::portals::Bounds;
use dp_oracle::{Rng, console, model_sprite::*};

/// Settings and palettes are the same for all threads, so only one test uses them at a
/// time.
static ENGINE: Mutex<()> = Mutex::new(());

#[test]
fn layouts_match() {
    let bounds = offset_of!(Model, bounds);
    let rust = [
        size_of::<Texture>(),
        offset_of!(Texture, base_material),
        offset_of!(Texture, material),
        offset_of!(Texture, base_alpha),
        offset_of!(Texture, skin),
        offset_of!(Texture, passes),
        offset_of!(Texture, pass),
        offset_of!(Texture, surface_flags),
        offset_of!(Texture, contents),
        offset_of!(Texture, offset_mapping),
        offset_of!(Texture, offset_scale),
        offset_of!(Texture, offset_bias),
        offset_of!(Texture, transparent_sort),
        offset_of!(Texture, specular_scale),
        offset_of!(Texture, specular_power_scale),
        offset_of!(Texture, ambient_light),
        offset_of!(Texture, diffuse_light),
        offset_of!(Texture, specular_light),
        offset_of!(SkinFrame, has_alpha),
        size_of::<SpriteFrame>(),
        offset_of!(SpriteFrame, up),
        offset_of!(SpriteFrame, down),
        offset_of!(SpriteFrame, left),
        offset_of!(SpriteFrame, right),
        size_of::<Scene>(),
        offset_of!(Scene, name),
        offset_of!(Scene, first_frame),
        offset_of!(Scene, frame_count),
        offset_of!(Scene, loops),
        offset_of!(Scene, frame_rate),
        offset_of!(Model, name),
        offset_of!(Model, kind),
        offset_of!(Model, pool),
        offset_of!(Model, frame_count),
        offset_of!(Model, sync),
        bounds,
        bounds + size_of::<Bounds>(),
        bounds + 2 * size_of::<Bounds>() + offset_of!(Bounds, maxs),
        offset_of!(Model, radius),
        offset_of!(Model, radius_squared),
        offset_of!(Model, scenes),
        offset_of!(Model, texture_count),
        offset_of!(Model, textures_per_skin),
        offset_of!(Model, texture_list),
        offset_of!(Model, mesh) + offset_of!(Mesh, animated),
        offset_of!(Model, data_type),
        offset_of!(Model, draw),
        offset_of!(Model, draw_depth),
        offset_of!(Model, draw_light),
        offset_of!(Model, sprite_type),
        offset_of!(Model, sprite_frames),
    ];
    let mut c = [0; 64];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_sprite_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

#[test]
fn settings_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: only one test uses the settings at a time.
    unsafe {
        c_Mod_SpriteInit();
        Mod_SpriteInit();
        macro_rules! compare {
            ($($c:ident $rust:ident,)*) => {
                $(assert!(
                    oracle_same_setting((&raw const $c).cast(), (&raw const $rust).cast()),
                    stringify!($rust),
                );)*
            };
        }
        compare! {
            c_r_mipsprites r_mipsprites,
            c_r_labelsprites_scale r_labelsprites_scale,
            c_r_labelsprites_roundtopixels r_labelsprites_roundtopixels,
            c_r_overheadsprites_perspective r_overheadsprites_perspective,
            c_r_overheadsprites_pushback r_overheadsprites_pushback,
            c_r_overheadsprites_scalex r_overheadsprites_scalex,
            c_r_overheadsprites_scaley r_overheadsprites_scaley,
            c_r_track_sprites r_track_sprites,
            c_r_track_sprites_flags r_track_sprites_flags,
            c_r_track_sprites_scalew r_track_sprites_scalew,
            c_r_track_sprites_scaleh r_track_sprites_scaleh,
        }
    }
}

/// Loads a file. Returns the error, and everything that was printed or can be seen in the
/// model.
fn load(function: Load, name: &CStr, file: &[u8]) -> (Option<String>, String) {
    // The engine puts a zero behind each file.
    let mut buffer = [file, &[0]].concat();
    // SAFETY: there is a whole model, which is freed in the end, and the file ends where
    // it says.
    unsafe {
        let before = oracle_allocations();
        let mut model = vec![0_u64; oracle_model_size().div_ceil(8)];
        let model = model.as_mut_ptr().cast();
        let buffer = buffer.as_mut_ptr().cast::<c_void>();
        let end = buffer.byte_add(file.len());
        let failed = oracle_load_sprite(function, model, name.as_ptr(), buffer, end);
        let error = failed.then(|| {
            let error = CStr::from_ptr(oracle_error());
            error.to_string_lossy().into_owned()
        });
        oracle_describe_sprite(model);
        if !failed {
            assert_eq!(oracle_allocations(), before);
        }
        (error, String::from_utf8_lossy(&console()).into_owned())
    }
}

/// Loads a file with both versions, and returns what happens.
fn compare(name: &CStr, file: &[u8], quake2: bool) -> (Option<String>, String) {
    let (c, rust): (Load, Load) = if quake2 {
        (c_Mod_IDS2_Load, Mod_IDS2_Load)
    } else {
        (c_Mod_IDSP_Load, Mod_IDSP_Load)
    };
    let rust = load(rust, name, file);
    if let Some(error) = &rust.0 {
        assert!(!error.contains("damaged"), "{error}");
    }
    let c = load(c, name, file);
    assert_eq!(c, rust, "{name:?}");
    c
}

/// Changes the settings and palettes. Returns whether there is a client.
fn change_engine(rng: &mut Rng) -> bool {
    let dedicated = rng.below(6) == 0;
    // SAFETY: only one test runs at a time.
    unsafe {
        let mipmaps = rng.below(2) as c_int;
        oracle_change_setting((&raw mut c_r_mipsprites).cast(), mipmaps);
        oracle_change_setting((&raw const r_mipsprites).cast_mut().cast(), mipmaps);
        oracle_set_sprites(
            rng.below(2) as c_int,
            rng.below(3) as c_int,
            dedicated,
            [0, 0, 2, 5][rng.below(4)],
        );
        set_palette(&std::array::from_fn(|_| rng.bits() as u32));
    }
    !dedicated
}

/// The name of a model, sometimes so long that those of its images don't fit.
fn some_name(rng: &mut Rng) -> CString {
    let length = match rng.below(4) {
        0 => 115 + rng.below(13),
        _ => rng.below(40),
    };
    let letters = b"abc/_.%d ";
    let mut name: Vec<u8> = (0..length)
        .map(|_| letters[rng.below(letters.len())])
        .collect();
    if rng.below(3) == 0 && !name.is_empty() {
        let place = rng.below(name.len());
        name[place] = b'!';
    }
    CString::new(name).unwrap()
}

fn push(file: &mut Vec<u8>, numbers: &[i32]) {
    file.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
}

/// The place and the size of a picture. Mostly small, sometimes empty or negative.
fn some_place(rng: &mut Rng) -> [i32; 4] {
    let mut origin = || match rng.below(8) {
        0 => rng.below(32_000) as i32 - 16_000,
        _ => rng.below(60) as i32 - 30,
    };
    let origin = [origin(), origin()];
    let mut size = || match rng.below(12) {
        0 => 0,
        1 => 100,
        _ => 1 + rng.below(12) as i32,
    };
    let [width, height] = [size(), size()];
    if rng.below(20) == 0 {
        // This still counts as pixels.
        return [origin[0], origin[1], -width, -height];
    }
    [origin[0], origin[1], width, height]
}

/// Adds a picture.
fn push_picture(rng: &mut Rng, file: &mut Vec<u8>, bytes_per_pixel: usize) {
    let place = some_place(rng);
    push(file, &place);
    let mut pixels = rng.bytes((place[2] * place[3]) as usize * bytes_per_pixel);
    if bytes_per_pixel == 4 && rng.below(2) == 0 {
        // Nothing is transparent.
        pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    file.extend(pixels);
}

/// How long a picture is shown.
fn some_interval(rng: &mut Rng) -> f32 {
    match rng.below(40) {
        0 => 0.0099,
        1 => f32::NAN,
        2 => -1.0,
        3 | 4 => 0.01,
        5 => f32::INFINITY,
        _ => 0.02 + rng.below(300) as f32 / 100.0,
    }
}

/// A sprite of Quake, Half-Life or with 32 bits. Sometimes one number is wrong.
fn some_sprite(rng: &mut Rng) -> Vec<u8> {
    let odd = |rng: &mut Rng| rng.below(40) == 0;
    let version = if odd(rng) {
        [0, 3, 33, -1][rng.below(4)]
    } else {
        [1, 2, 2, 2, 32, 32][rng.below(6)]
    };
    let count = if odd(rng) {
        -(rng.below(3) as i32)
    } else {
        1 + rng.below(4) as i32
    };
    let mut file = b"IDSP".to_vec();
    push(&mut file, &[version, rng.below(9) as i32]);
    if version == 2 {
        let mode = if odd(rng) { 4 } else { rng.below(4) };
        push(&mut file, &[mode as i32]);
    }
    file.extend(rng.bytes(12));
    push(&mut file, &[count]);
    file.extend(rng.bytes(4));
    push(&mut file, &[rng.below(3) as i32]);
    if version == 2 {
        let colors = if odd(rng) { rng.below(65_536) } else { 256 };
        file.extend((colors as u16).to_le_bytes());
        file.extend(rng.bytes(768));
    }
    let bytes_per_pixel = if version == 32 { 4 } else { 1 };
    for scene in 0..count {
        if rng.below(3) > 0 {
            push(&mut file, &[0]);
            push_picture(rng, &mut file, bytes_per_pixel);
            continue;
        }
        // Any number but 0 is a group. The last one has pictures, the others can be empty.
        let pictures = rng.below(5).max(usize::from(scene == count - 1));
        push(&mut file, &[1 + rng.below(2) as i32, pictures as i32]);
        for _ in 0..pictures {
            file.extend(some_interval(rng).to_le_bytes());
        }
        for _ in 0..pictures {
            push_picture(rng, &mut file, bytes_per_pixel);
        }
    }
    if version == 2 {
        // Something can follow the pictures.
        file.extend(rng.bytes(800));
    }
    file
}

#[test]
fn sprites_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(310);
    let mut errors = std::collections::BTreeMap::new();
    let mut seen = std::collections::BTreeMap::new();
    let (mut loaded, mut on_server) = (0, 0);
    for _ in 0..60_000 {
        let client = change_engine(&mut rng);
        let file = some_sprite(&mut rng);
        let name = some_name(&mut rng);
        let (error, text) = compare(&name, &file, false);
        if let Some(error) = error {
            let kind = [
                "wrong version",
                "Invalid #",
                "unexpected",
                "unknown",
                "interval",
            ]
            .into_iter()
            .find(|kind| error.contains(kind))
            .unwrap();
            *errors.entry(kind).or_insert(0) += 1;
            continue;
        }
        loaded += 1;
        on_server += usize::from(!client);
        for what in [
            "truncated",
            "\nmissing",
            "\nexternal",
            "\ninternal",
            "image 2",
            "image 3",
            "flags 40,",
            "flags 60,",
            "flags 5044,",
            "flags 5064,",
            "flags 5042,",
            "flags 5062,",
            "animated 0",
            "animated 1",
        ] {
            *seen.entry(what).or_insert(0) += usize::from(text.contains(what));
        }
    }
    println!("{loaded} {on_server} {errors:?} {seen:?}");
    // The comparison is only worth something if these happened.
    assert!(loaded > 40_000 && on_server > 5_000);
    assert_eq!(errors.len(), 5);
    assert!(errors.values().all(|&count| count > 200), "{errors:?}");
    assert!(seen.values().all(|&count| count > 200), "{seen:?}");
}

/// Pictures of all sizes, because pixels may be converted several at a time.
#[test]
fn sizes_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(311);
    // SAFETY: only one test runs at a time.
    unsafe {
        oracle_set_sprites(0, 0, false, 0);
        set_palette(&std::array::from_fn(|_| rng.bits() as u32));
    }
    for version in [1, 32] {
        for (width, height) in (1..70).flat_map(|w| [(w, 1), (w, 3)]) {
            let mut file = b"IDSP".to_vec();
            push(&mut file, &[version, 2, 0, 0, 0, 1, 0, 0]);
            push(&mut file, &[0, -width / 2, height / 2, width, height]);
            let bytes_per_pixel = if version == 32 { 4 } else { 1 };
            file.extend(rng.bytes((width * height * bytes_per_pixel) as usize));
            let (error, text) = compare(c"progs/size.spr", &file, false);
            assert!(error.is_none() && text.contains("internal progs/size.spr_0,"));
        }
    }
}

#[test]
fn quake2_sprites_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(312);
    let (mut loaded, mut failed, mut missing, mut found) = (0, 0, 0, 0);
    for _ in 0..40_000 {
        change_engine(&mut rng);
        let version = if rng.below(30) == 0 { rng.below(5) } else { 2 };
        let count = if rng.below(30) == 0 {
            -(rng.below(3) as i32)
        } else {
            1 + rng.below(6) as i32
        };
        let mut file = b"IDS2".to_vec();
        push(&mut file, &[version as i32, count]);
        for _ in 0..count {
            let [x, y, width, height] = some_place(&mut rng);
            push(&mut file, &[width, height, x, y]);
            // What follows the end of the name doesn't count.
            let mut name = rng.bytes(64);
            let length = rng.below(64);
            name[..length].fill_with(|| b"abc/_.%s"[rng.below(8)]);
            name[length] = 0;
            file.extend(name);
        }
        let name = some_name(&mut rng);
        let (error, text) = compare(&name, &file, true);
        failed += usize::from(error.is_some());
        loaded += usize::from(error.is_none());
        missing += text.matches("failed to load").count();
        found += text.matches("with image 2").count() + text.matches("with image 3").count();
    }
    println!("{loaded} {failed} {missing} {found}");
    assert!(loaded > 30_000 && failed > 1_000);
    assert!(missing > 10_000 && found > 10_000);
}
