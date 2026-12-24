//! `r_explosion.c` against its Rust replacement: the same texture, traces, polygons and
//! random numbers. The queue of the renderer is the real one of each version.

use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::meshqueue::{R_MeshQueue_BeginScene, R_MeshQueue_RenderTransparent};
use dp_ffi::r_explosion::*;
use dp_ffi::r_modules::{R_Modules_NewMap, R_Modules_Shutdown, R_Modules_Start};
use dp_math::vector::{Vec3, normalize};
use dp_oracle::fractalnoise::{rand, srand};
use dp_oracle::r_lightning::{oracle_change_value, oracle_same_setting};
use dp_oracle::{Rng, console, meshqueue::*, r_explosion::*, r_modules::*};

/// Settings, explosions and random numbers are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// A version of the file, and what it is used with.
struct Version {
    init: unsafe extern "C" fn(),
    explode: unsafe extern "C" fn(*const Vec3),
    begin: unsafe extern "C" fn(),
    move_all: unsafe extern "C" fn(),
    draw: unsafe extern "C" fn(),
    start: unsafe extern "C" fn(),
    stop: unsafe extern "C" fn(),
    new_map: unsafe extern "C" fn(),
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_R_Explosion_Init,
        explode: c_R_NewExplosion,
        begin: c_R_MeshQueue_BeginScene,
        move_all: c_R_DrawExplosions,
        draw: c_R_MeshQueue_RenderTransparent,
        start: c_R_Modules_Start,
        stop: c_R_Modules_Shutdown,
        new_map: c_R_Modules_NewMap,
    },
    Version {
        init: R_Explosion_Init,
        explode: R_NewExplosion,
        begin: R_MeshQueue_BeginScene,
        move_all: R_DrawExplosions,
        draw: R_MeshQueue_RenderTransparent,
        start: R_Modules_Start,
        stop: R_Modules_Shutdown,
        new_map: R_Modules_NewMap,
    },
];

#[derive(Clone, Copy, Debug)]
enum Action {
    Explode(Vec3),
    /// Goes on for some seconds, and draws a frame from this place.
    Frame(f64, Vec3),
    Clip(bool),
    Draw(bool),
    Style([f32; 5]),
    /// Walls, how many there are, and after how many traces the frame is abandoned.
    Walls([[f32; 4]; 4], c_int, c_int),
    Restart,
    NewMap,
}

thread_local! {
    /// The function and the place for `explode`, which can't have a parameter.
    static EXPLOSION: Cell<(usize, Vec3)> = const { Cell::new((0, [0.0; 3])) };
}

unsafe extern "C" fn explode() {
    let (version, place) = EXPLOSION.get();
    // SAFETY: the caller has the lock.
    unsafe { (VERSIONS[version].explode)(&place) };
}

/// Does the actions with one version, and returns everything that was printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn run(number: usize, seed: u32, start: f64, actions: &[Action]) -> String {
    let version = &VERSIONS[number];
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = |function| {
            if oracle_catch_call(function) {
                Con_Print(c"left\n".as_ptr());
            }
            oracle_print_traces();
        };
        clear_modules();
        oracle_set_sorting(0, 1024, 0, 8192);
        oracle_set_walls([[0.0; 4]; 4].as_ptr(), 0, 0, 16.0);
        oracle_set_explosions(&[0.5, 1.5, 0.0, 16.0, 128.0]);
        srand(seed);
        (version.init)();
        let draw = oracle_last_setting();
        (version.start)();
        (version.new_map)();
        let mut time = start;
        oracle_set_renderer(time, 0.0, 0.0, 1.0, 0x404);
        for (step, action) in actions.iter().enumerate() {
            match *action {
                Action::Explode(place) => {
                    EXPLOSION.set((number, place));
                    call(explode);
                }
                Action::Frame(passed, viewer) => {
                    time += passed;
                    let i = step as f32;
                    let back = 0x404 + step as c_int % 2;
                    oracle_set_renderer(time, i, -2.0 * i, 1.0 + i / 7.0, back);
                    oracle_set_view(&viewer, &[1.0, 0.0, 0.0]);
                    (version.begin)();
                    call(version.move_all);
                    (version.draw)();
                }
                Action::Clip(on) => oracle_change_value(clip_settings()[number], on.into()),
                Action::Draw(on) => oracle_change_value(draw, on.into()),
                Action::Style(values) => oracle_set_explosions(&values),
                Action::Walls(walls, count, patience) => {
                    oracle_set_walls(walls.as_ptr(), count, patience, 16.0 + step as f32);
                }
                Action::Restart => {
                    (version.stop)();
                    (version.start)();
                }
                Action::NewMap => (version.new_map)(),
            }
        }
        format!("{}random {}", String::from_utf8(console()).unwrap(), rand())
    }
}

/// `r_explosionclip` of both versions.
fn clip_settings() -> [*mut c_void; 2] {
    [
        (&raw mut c_r_explosionclip).cast(),
        (&raw const r_explosionclip).cast_mut().cast(),
    ]
}

fn place(rng: &mut Rng, size: f64) -> Vec3 {
    std::array::from_fn(|_| (rng.signed() * size) as f32)
}

fn style(rng: &mut Rng) -> Action {
    let mut value = |usual: f32| match rng.below(8) {
        0 => 0.0,
        1 => -usual,
        2..5 => usual,
        _ => (rng.signed() * 2.0) as f32 * usual,
    };
    Action::Style([
        value(0.5),
        value(1.5),
        value(0.3),
        value(16.0),
        value(128.0),
    ])
}

/// Walls around the origin, which some explosions are behind.
fn walls(rng: &mut Rng) -> Action {
    let patience = if rng.below(4) == 0 {
        1 + rng.below(400)
    } else {
        0
    };
    let walls = std::array::from_fn(|_| {
        let [x, y, z] = if rng.below(2) == 0 {
            let mut normal = [0.0; 3];
            normal[rng.below(3)] = if rng.below(2) == 0 { 1.0 } else { -1.0 };
            normal
        } else {
            normalize(place(rng, 1.0)).0
        };
        [x, y, z, (rng.signed() * 60.0 - 40.0) as f32]
    });
    Action::Walls(walls, rng.below(5) as c_int, patience as c_int)
}

#[test]
fn settings_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: this thread has the lock.
    unsafe {
        clear_modules();
        c_R_Explosion_Init();
        let c = oracle_last_setting();
        R_Explosion_Init();
        assert!(oracle_same_setting(c, oracle_last_setting()));
        let [c, rust] = clip_settings();
        assert!(oracle_same_setting(c, rust));
    }
    console();
}

#[test]
fn explosions_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(83);
    let mut seen = Vec::new();
    for case in 0..2_500 {
        // Sometimes there are more explosions than there is space for.
        let many = rng.below(30) == 0;
        let mut actions = Vec::new();
        for _ in 0..if many { 100 } else { 1 + rng.below(40) } {
            actions.push(match rng.below(if many { 200 } else { 30 }) {
                0 => Action::NewMap,
                1 => Action::Restart,
                2 => Action::Draw(rng.below(3) > 0),
                3 | 4 => Action::Clip(rng.below(3) > 0),
                5..8 => style(&mut rng),
                8..11 => walls(&mut rng),
                11..20 => {
                    let passed = rng.signed().abs() * [0.02, 0.1, 0.3, 2.0][rng.below(4)];
                    Action::Frame(passed, place(&mut rng, 500.0))
                }
                _ => Action::Explode(place(&mut rng, 50.0)),
            });
        }
        // So that the last explosions are seen too.
        actions.extend([0.0, 0.05].map(|passed| Action::Frame(passed, [200.0, 0.0, 0.0])));
        let (seed, start) = (rng.bits() as u32, rng.signed().abs() * 1e5);
        // SAFETY: this thread has the lock.
        let [c, rust] = [0, 1].map(|version| unsafe { run(version, seed, start, &actions) });
        let different = c.lines().zip(rust.lines()).find(|(c, rust)| c != rust);
        assert_eq!(different, None, "case {case}: {actions:?}");
        assert_eq!(c.len(), rust.len());
        seen.push((c, many));
    }
    let count = |what: &str| seen.iter().filter(|(text, _)| text.contains(what)).count();
    for (what, at_least) in [
        ("shader with texture 1", 1_800),
        ("free texture pool 1", 1_000),
        (" traces", 1_800),
        ("left", 500),
        (" nan", 20),
        ("81 vertices", 1_800),
    ] {
        assert!(count(what) >= at_least, "{what}: {}", count(what));
    }
    let drawn = |text: &str| text.matches("81 vertices").count();
    let total: usize = seen.iter().map(|(text, _)| drawn(text)).sum();
    assert!(total > 25_000, "{total}");
    // All places were taken at the same time.
    let full = seen.iter().filter(|(text, many)| {
        *many
            && text
                .split("shader")
                .any(|frame| drawn(frame) == MAX_EXPLOSIONS)
    });
    assert!(full.count() > 10);
}

/// Explosions as the engine makes them, between walls: some corners hit them and slide.
#[test]
fn corners_slide_along_walls() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let floor = [
        [0.0, 0.0, 1.0, -30.0],
        [0.6, 0.0, 0.8, -40.0],
        [0.0; 4],
        [0.0; 4],
    ];
    let mut actions = vec![Action::Walls(floor, 2, 0), Action::Explode([0.0; 3])];
    actions.extend([Action::Frame(0.03, [100.0; 3]); 12]);
    // SAFETY: this thread has the lock.
    let [c, rust] = [0, 1].map(|version| unsafe { run(version, 1, 10.0, &actions) });
    assert_eq!(rust, c);
    actions[0] = Action::Clip(false);
    // SAFETY: as above.
    let without = unsafe { run(1, 1, 10.0, &actions) };
    assert_ne!(rust, without);
    assert_eq!(c.matches("81 vertices").count(), 12);
}

/// In the frame in which the last of its light goes, an explosion still moves, but it isn't
/// drawn.
#[test]
fn the_last_frame_is_dark() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let actions = [
        Action::Style([0.5, 1.0, 0.0, 16.0, 128.0]),
        Action::Explode([0.0; 3]),
        Action::Frame(0.25, [100.0; 3]),
        Action::Frame(0.25, [100.0; 3]),
    ];
    // SAFETY: this thread has the lock.
    let [c, rust] = [0, 1].map(|version| unsafe { run(version, 1, 10.0, &actions) });
    assert_eq!(rust, c);
    assert_eq!(c.matches("81 vertices").count(), 1);
    assert_eq!(c.matches(" traces").count(), 3);
}
