//! `r_sky.c` against its Rust replacement: the same files, textures, messages and models. The
//! list of the renderer's parts is the real one of each version.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::r_modules::{R_Modules_NewMap, R_Modules_Shutdown, R_Modules_Start};
use dp_ffi::r_sky::*;
use dp_math::vector::Vec3;
use dp_oracle::r_lightning::{oracle_change_value, oracle_same_setting};
use dp_oracle::{Rng, console, r_modules::*, r_sky::*, sound::*};
use dp_render::sky::{MAX_NAME, NAMINGS, PLACES, file_name};

/// The sky is the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// A version of the file, and what it is used with.
struct Version {
    init: unsafe extern "C" fn(),
    begin: unsafe fn(),
    set: unsafe extern "C" fn(*const c_char) -> c_int,
    draw: unsafe extern "C" fn(),
    reset: unsafe fn(),
    start: unsafe extern "C" fn(),
    stop: unsafe extern "C" fn(),
    new_map: unsafe extern "C" fn(),
    /// `skyrenderlater`, `skyrendermasked` and `skyscissor`.
    variables: unsafe fn() -> (c_int, c_int, [c_int; 4]),
    /// What the renderer does: the first and the last.
    see: unsafe fn([c_int; 4]),
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_R_Sky_Init,
        // SAFETY: the caller of all of these has the lock.
        begin: || unsafe { c_R_SkyStartFrame() },
        set: c_R_SetSkyBox,
        draw: c_R_Sky,
        // SAFETY: as above.
        reset: || unsafe { c_R_ResetSkyBox() },
        start: c_R_Modules_Start,
        stop: c_R_Modules_Shutdown,
        new_map: c_R_Modules_NewMap,
        // SAFETY: as above.
        variables: || unsafe { (c_skyrenderlater, c_skyrendermasked, c_skyscissor) },
        // SAFETY: as above.
        see: |scissor| unsafe {
            c_skyrenderlater = 1;
            c_skyscissor = scissor;
        },
    },
    Version {
        init: R_Sky_Init,
        begin: || R_SkyStartFrame(),
        set: R_SetSkyBox,
        draw: R_Sky,
        reset: || R_ResetSkyBox(),
        start: R_Modules_Start,
        stop: R_Modules_Shutdown,
        new_map: R_Modules_NewMap,
        variables: || {
            (
                skyrenderlater.get(),
                skyrendermasked.get(),
                skyscissor.get(),
            )
        },
        see: |scissor| {
            skyrenderlater.set(1);
            skyscissor.set(scissor);
        },
    },
];

/// The settings of both versions: whether there is a sky, how fast both layers move, and
/// whether to draw only a part.
fn settings() -> [[*mut c_void; 4]; 2] {
    [
        [
            (&raw mut c_r_sky).cast(),
            (&raw mut c_r_skyscroll1).cast(),
            (&raw mut c_r_skyscroll2).cast(),
            (&raw mut c_r_sky_scissor).cast(),
        ],
        [&r_sky, &r_skyscroll1, &r_skyscroll2, &r_sky_scissor]
            .map(|setting| (&raw const *setting).cast_mut().cast()),
    ]
}

#[derive(Clone, Debug)]
struct Scene {
    time: f64,
    viewer: Vec3,
    far: f32,
    viewport: [c_int; 4],
    clouds: c_int,
    srgb: bool,
    compression: c_int,
}

#[derive(Clone, Debug)]
enum Action {
    Set(CString),
    /// The command with these words.
    Command(Vec<CString>),
    Reset,
    /// Draws a scene, in which surfaces have shown the sky in this part of the picture.
    Frame(Scene, [c_int; 4]),
    Setting(usize, f32),
    /// Names between line breaks.
    Files(CString, u32),
    Messages(bool),
    Restart,
    NewMap,
}

/// Does the actions with one version. Returns everything that was printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn run(number: usize, actions: &[Action]) -> String {
    let version = &VERSIONS[number];
    // SAFETY: the caller guarantees this. All strings are C strings.
    unsafe {
        let blocks = oracle_allocations();
        clear_modules();
        oracle_set_loading_messages(0);
        oracle_set_images(c"".as_ptr(), 0);
        oracle_set_sky(0.0, &[0.0; 3], 0.0, &[0; 4], -1, false, 0);
        (version.init)();
        (version.start)();
        for action in actions {
            match action {
                Action::Set(name) => {
                    let result = (version.set)(name.as_ptr());
                    Con_Print(if result != 0 { c"yes\n" } else { c"no\n" }.as_ptr());
                }
                Action::Command(words) => {
                    let words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
                    oracle_run_words(words.len() as c_int, words.as_ptr());
                }
                Action::Reset => (version.reset)(),
                Action::Frame(scene, scissor) => {
                    oracle_set_sky(
                        scene.time,
                        &scene.viewer,
                        scene.far,
                        &scene.viewport,
                        scene.clouds,
                        scene.srgb,
                        scene.compression,
                    );
                    (version.see)([7, 8, 9, 10]);
                    (version.begin)();
                    let after = format!("{:?}\n\0", (version.variables)());
                    Con_Print(after.as_ptr().cast());
                    (version.see)(*scissor);
                    (version.draw)();
                    let after = format!("{:?}\n\0", (version.variables)());
                    Con_Print(after.as_ptr().cast());
                }
                Action::Setting(setting, value) => {
                    oracle_change_value(settings()[number][*setting], *value);
                }
                Action::Files(names, seed) => oracle_set_images(names.as_ptr(), *seed),
                Action::Messages(on) => oracle_set_loading_messages((*on).into()),
                Action::Restart => {
                    (version.stop)();
                    (version.start)();
                }
                Action::NewMap => (version.new_map)(),
            }
        }
        (version.stop)();
        assert_eq!(oracle_allocations(), blocks);
        String::from_utf8_lossy(&console()).into_owned()
    }
}

/// Runs both versions, and returns what they printed if that is the same. A warning says
/// in which line of the source it is.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn compare(actions: &[Action]) -> String {
    // SAFETY: the caller guarantees this.
    let [c, rust] = [0, 1].map(|version| unsafe { run(version, actions) });
    let same = |c: &str, rust: &str| {
        let warning = |line: &str| line.starts_with("^3") && line.contains("R_SetSkyBox:");
        let end = |line: &str| line.split_once(": ").map(|(_, end)| end.to_owned());
        c == rust || warning(c) && warning(rust) && end(c) == end(rust)
    };
    let mut lines = c.lines().zip(rust.lines());
    let different = lines.find(|(c, rust)| !same(c, rust));
    assert_eq!(different, None, "{actions:?}");
    assert_eq!(c.lines().count(), rust.lines().count());
    rust
}

thread_local! {
    static LONG: Cell<usize> = const { Cell::new(0) };
}

fn sky_name(rng: &mut Rng) -> CString {
    let name: &[u8] = match rng.below(24) {
        0 => b"",
        1..8 => b"desert",
        8..14 => b"night_",
        14..18 => b"unit1_",
        18 => b"%s%n",
        19 => &[0xff, b'"', b'/', 0x80],
        20 => &[b'm'; MAX_NAME],
        21 => &[b'm'; MAX_NAME + 1],
        22 => &[b'l'; 1000],
        _ => &[b'x'; 1001],
    };
    if name.len() > MAX_NAME {
        LONG.set(LONG.get() + 1);
    }
    CString::new(name).unwrap()
}

/// Files for some names, with one or two ways to name them. Often some are missing.
fn files(rng: &mut Rng) -> Action {
    let mut names = vec![b'\n'];
    for _ in 0..rng.below(5) {
        let sky = sky_name(rng);
        let sky = sky.as_bytes();
        let sky = &sky[..sky.len().min(MAX_NAME)];
        let (naming, place, some) = (rng.below(3), rng.below(4), rng.below(3) == 0);
        for side in &NAMINGS[naming] {
            if some && rng.below(2) == 0 {
                continue;
            }
            let place = if rng.below(8) == 0 {
                rng.below(4)
            } else {
                place
            };
            let name = file_name(PLACES[place], sky, side);
            names.extend(name.iter().take_while(|&&byte| byte != 0));
            names.push(b'\n');
        }
    }
    Action::Files(CString::new(names).unwrap(), rng.bits() as u32)
}

fn frame(rng: &mut Rng) -> Action {
    let size = [10.0, 5000.0, 1e9][rng.below(3)];
    let mut area = || std::array::from_fn(|_| rng.below(500) as c_int - 50);
    let (viewport, mut scissor) = (area(), area());
    if rng.below(5) == 0 {
        scissor[2 + rng.below(2)] = 0;
    }
    let scene = Scene {
        time: rng.signed() * [1.0, 100.0, 1e6][rng.below(3)],
        viewer: std::array::from_fn(|_| (rng.signed() * size) as f32),
        far: match rng.below(10) {
            0 => 0.0,
            1 => f32::INFINITY,
            _ => (rng.signed().abs() * 40_000.0) as f32,
        },
        viewport,
        clouds: rng.below(4) as c_int - 1,
        srgb: rng.below(2) == 0,
        compression: rng.below(2) as c_int,
    };
    Action::Frame(scene, scissor)
}

fn setting(rng: &mut Rng) -> Action {
    match rng.below(4) {
        1 | 2 => {
            let value = [0.0, 1.0, -1.0, 8.0, 1e9][rng.below(5)];
            let any = (rng.signed() * 30.0) as f32;
            Action::Setting(
                1 + rng.below(2),
                if rng.below(2) == 0 { any } else { value },
            )
        }
        which => Action::Setting(which, (rng.below(4) != 0).into()),
    }
}

#[test]
fn settings_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: this thread has the lock.
    unsafe {
        clear_modules();
        c_R_Sky_Init();
        let c_text = console();
        R_Sky_Init();
        assert_eq!(console(), c_text);
        let [c, rust] = settings();
        for (c, rust) in c.into_iter().zip(rust) {
            assert!(oracle_same_setting(c, rust));
        }
    }
}

#[test]
fn skies_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(101);
    let mut seen = Vec::new();
    for _ in 0..20_000 {
        let mut actions = vec![files(&mut rng), Action::Messages(rng.below(2) == 0)];
        for _ in 0..2 + rng.below(20) {
            actions.push(match rng.below(32) {
                0 => Action::NewMap,
                1 | 2 => Action::Restart,
                3 => Action::Reset,
                4 => Action::Messages(rng.below(2) == 0),
                5 | 6 => files(&mut rng),
                7..10 => setting(&mut rng),
                10..15 => {
                    let mut words = vec![c"loadsky".to_owned()];
                    let more = [0, 1, 1, 1, 2][rng.below(5)];
                    words.extend((0..more).map(|_| sky_name(&mut rng)));
                    Action::Command(words)
                }
                15..20 => Action::Set(sky_name(&mut rng)),
                _ => frame(&mut rng),
            });
        }
        // SAFETY: this thread has the lock.
        seen.push(unsafe { compare(&actions) });
    }
    let count = |what: &str| seen.iter().filter(|text| text.contains(what)).count();
    for (what, at_least) in [
        ("draw image 0", 2_000),
        ("draw image 5", 2_000),
        ("draw image 6, 100a8", 5_000),
        ("draw image 7, 110aa", 3_000),
        ("draw image -1, 110aa", 3_000),
        ("free texture pool 1", 19_000),
        ("unloading skybox", 1_000),
        ("loading skybox \"desert_", 200),
        ("loading skybox \"gfx/env/", 200),
        ("sky name too long (1001, max is 1000)", 1_000),
        ("truncated to 127 bytes", 1_000),
        ("skybox set to desert", 500),
        ("current sky: ", 1_000),
        ("no skybox has been set", 1_000),
        ("skybox disabled", 200),
        ("failed to load skybox ", 3_000),
        ("usage", 3_000),
        (" nan", 1_000),
        ("purge image 3", 2_000),
        ("(0, 0, [0, 0, 0, 0])", 800),
        ("skyboxside4, 220, ", 1_000),
    ] {
        assert!(count(what) >= at_least, "{what}: {}", count(what));
    }
    assert!(LONG.get() > 5_000);
}

/// A sky with all six sides in every way to name them, and in every place.
#[test]
fn every_name_works() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(5);
    for (naming, sides) in NAMINGS.iter().enumerate() {
        for place in PLACES {
            let mut names = vec![b'\n'];
            for side in sides {
                let name = file_name(place, b"sky", side);
                names.extend(name.iter().take_while(|&&byte| byte != 0));
                names.push(b'\n');
            }
            let actions = [
                Action::Messages(true),
                Action::Files(CString::new(names).unwrap(), naming as u32),
                Action::Set(c"sky".to_owned()),
                frame(&mut rng),
            ];
            // SAFETY: this thread has the lock.
            let text = unsafe { compare(&actions) };
            assert_eq!(text.matches("internal skyboxside").count(), 6);
            let [before, between] = place;
            let last = sides[5].suffix;
            let message = format!("loading skybox \"{before}sky{between}{last}\"\nyes\n");
            assert!(text.contains(&message), "{text}");
        }
    }
}
