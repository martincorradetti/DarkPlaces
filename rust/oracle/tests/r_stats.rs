//! `r_stats.c` against its Rust replacement: the same text, graphs, messages and data.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::r_stats::*;
use dp_math::vector::Vec3;
use dp_oracle::r_lightning::{oracle_change_value, oracle_same_setting};
use dp_oracle::{Rng, console, r_stats::*, sound::oracle_allocations};
use dp_render::stats::{COUNT, NAMES, Statistics, place};

/// The statistics are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

/// A version of the file.
struct Version {
    report: unsafe extern "C" fn(*const c_char),
    begin: unsafe extern "C" fn(),
    end: unsafe extern "C" fn(),
    is_active: unsafe fn() -> bool,
}

const VERSIONS: [Version; 2] = [
    Version {
        report: c_R_TimeReport,
        begin: c_R_TimeReport_BeginFrame,
        end: c_R_TimeReport_EndFrame,
        // SAFETY: the caller has the lock.
        is_active: || unsafe { c_r_timereport_active != 0 },
    },
    Version {
        report: R_TimeReport,
        begin: R_TimeReport_BeginFrame,
        end: R_TimeReport_EndFrame,
        is_active: || r_timereport_active.get(),
    },
];

/// The number of settings that aren't names of statistics.
const NUMBERS: usize = 9;
const GRAPH: usize = 0;
const LENGTH: usize = 1;

/// The settings of both versions: numbers, and then the names of statistics.
fn settings() -> [Vec<*mut c_void>; 2] {
    let mut c: Vec<*mut c_void> = vec![
        (&raw mut c_r_speeds_graph).cast(),
        (&raw mut c_r_speeds_graph_length).cast(),
        (&raw mut c_r_speeds_graph_seconds).cast(),
        (&raw mut c_r_speeds_graph_x).cast(),
        (&raw mut c_r_speeds_graph_y).cast(),
        (&raw mut c_r_speeds_graph_width).cast(),
        (&raw mut c_r_speeds_graph_height).cast(),
        (&raw mut c_r_speeds_graph_maxtimedelta).cast(),
        (&raw mut c_r_speeds_graph_maxdefault).cast(),
    ];
    // SAFETY: there are 8 settings behind each other.
    c.extend((0..8).map(|i| unsafe {
        let first = (&raw mut c_r_speeds_graph_filter).cast::<c_void>();
        first.byte_add(i * oracle_setting_size())
    }));
    let rust = [
        &r_speeds_graph,
        &r_speeds_graph_length,
        &r_speeds_graph_seconds,
        &r_speeds_graph_x,
        &r_speeds_graph_y,
        &r_speeds_graph_width,
        &r_speeds_graph_height,
        &r_speeds_graph_maxtimedelta,
        &r_speeds_graph_maxdefault,
    ];
    let rust = rust.into_iter().chain(&r_speeds_graph_filter);
    let rust = rust.map(|setting| (&raw const *setting).cast_mut().cast());
    [c, rust.collect()]
}

/// The start values of the numbers.
const DEFAULTS: [f32; NUMBERS] = [0.0, 1024.0, 2.0, 0.0, 0.0, 256.0, 128.0, 16667.0, 100.0];

#[derive(Clone, Debug)]
struct Scene {
    /// Since the last one, in seconds.
    passed: f64,
    time: f64,
    viewer: Vec3,
    forward: Vec3,
    quality: f32,
    brightness: f32,
    particles: c_int,
    location: Option<CString>,
    leaf: c_int,
}

#[derive(Clone, Debug)]
enum Action {
    Begin,
    Report(CString),
    /// What the renderer has counted is random.
    End(Scene, u64),
    /// Everything about the screen.
    Screen(c_int, [f32; 2], c_int),
    Number(usize, f32),
    Name(usize, Option<CString>),
}

/// How many microseconds and other things there are. Sums of these fit into an `int`.
fn statistics(seed: u64) -> Statistics {
    let mut rng = Rng(seed);
    let most = [10.0, 1e4, 1e9][rng.below(3)];
    let lowest = if rng.below(4) == 0 { -1.0 } else { 0.0 };
    std::array::from_fn(|_| (rng.signed().max(lowest) * most) as c_int)
}

/// Does the actions with one version. Returns everything that was printed.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn run(number: usize, seed: u32, actions: &[Action]) -> String {
    let version = &VERSIONS[number];
    let settings = &settings()[number];
    // SAFETY: the caller guarantees this. All strings are C strings that are there until the
    // names are set again.
    unsafe {
        let blocks = oracle_allocations();
        let mut realtime = 100.0;
        oracle_forget_ranges();
        oracle_set_clock(1000.0, seed);
        oracle_set_screen(0, 640.0, 480.0, 24);
        for (&setting, value) in settings.iter().zip(DEFAULTS) {
            oracle_change_value(setting, value);
        }
        for (i, &setting) in settings[NUMBERS..].iter().enumerate() {
            oracle_change_text(setting, NAMES[i * 7].as_ptr());
        }
        let nowhere = [0.0; 3];
        oracle_set_scene(
            realtime,
            0.0,
            &nowhere,
            &nowhere,
            1.0,
            1.0,
            0,
            std::ptr::null(),
            -3,
        );
        (version.end)();
        for action in actions {
            match action {
                Action::Begin => (version.begin)(),
                Action::Report(name) => (version.report)(name.as_ptr()),
                Action::End(scene, seed) => {
                    realtime += scene.passed;
                    let location = scene.location.as_deref();
                    oracle_set_scene(
                        realtime,
                        scene.time,
                        &scene.viewer,
                        &scene.forward,
                        scene.quality,
                        scene.brightness,
                        scene.particles,
                        location.map_or(std::ptr::null(), CStr::as_ptr),
                        scene.leaf,
                    );
                    oracle_set_statistics(&statistics(*seed));
                    (version.end)();
                    oracle_print_lines();
                    oracle_print_graph();
                }
                Action::Screen(speeds, [width, height], lines) => {
                    oracle_set_screen(*speeds, *width, *height, *lines);
                }
                Action::Number(setting, value) => oracle_change_value(settings[*setting], *value),
                Action::Name(color, name) => {
                    let name = name.as_deref().map_or(std::ptr::null(), CStr::as_ptr);
                    oracle_change_text(settings[NUMBERS + color], name);
                }
            }
            let text = format!("active {}\n\0", (version.is_active)());
            dp_oracle::r_modules::Con_Print(text.as_ptr().cast());
        }
        // Without a graph, there is no memory in use.
        oracle_change_value(settings[GRAPH], 0.0);
        (version.end)();
        oracle_print_graph();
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
unsafe fn compare(seed: u32, actions: &[Action]) -> String {
    // SAFETY: the caller guarantees this.
    let [c, rust] = [0, 1].map(|version| unsafe { run(version, seed, actions) });
    let same = |c: &str, rust: &str| {
        let warning = |line: &str| line.starts_with("^3") && line.contains("R_TimeReport:");
        let end = |line: &str| line.split_once(": ").map(|(_, end)| end.to_owned());
        c == rust || warning(c) && warning(rust) && end(c) == end(rust)
    };
    let mut lines = c.lines().zip(rust.lines());
    let different = lines.find(|(c, rust)| !same(c, rust));
    assert_eq!(different, None, "{actions:?}");
    assert_eq!(c.lines().count(), rust.lines().count());
    rust
}

fn scene(rng: &mut Rng) -> Scene {
    let size = [10.0, 5000.0, 1e9][rng.below(3)];
    Scene {
        passed: match rng.below(10) {
            0 => 0.0,
            1 => 2.0 * rng.signed(),
            _ => 0.03 * rng.signed().abs(),
        },
        time: rng.signed().abs() * 1e5,
        viewer: std::array::from_fn(|_| (rng.signed() * size) as f32),
        forward: std::array::from_fn(|_| rng.signed() as f32),
        quality: rng.signed().abs() as f32,
        brightness: (rng.signed().abs() * 3.0) as f32,
        particles: rng.below(100_000) as c_int,
        location: match rng.below(30) {
            0 => Some(CString::new(vec![b'l'; 6000]).unwrap()),
            1..5 => Some(c"the ^1red\nroom %s".to_owned()),
            5..10 => Some(c"".to_owned()),
            _ => None,
        },
        leaf: rng.below(7) as c_int - 3,
    }
}

/// Reports with names of up to so many characters.
fn report(rng: &mut Rng, longest: usize) -> Action {
    let length = rng.below(longest + 1);
    let name: Vec<u8> = (0..length).map(|_| b' ' + rng.below(95) as u8).collect();
    Action::Report(CString::new(name).unwrap())
}

fn number(rng: &mut Rng) -> Action {
    let setting = rng.below(NUMBERS);
    let any = rng.signed();
    let values: &[f64] = match setting {
        GRAPH => &[0.0, 1.0, 1.0, 1.0, 2.0],
        LENGTH => &[-5.0, 3.0, 4.0, 5.0, 33.0, 100.0, 1024.0, 10_000.0],
        2 => &[
            0.0, 0.05, 0.095, 0.1, 1.0, 2.5, 7.0, 120.0, 120.005, 500.0, -1.0,
        ],
        3 | 4 => &[-20.0, -0.0, 0.0, 10.5, 600.0, 1000.0, 300.0 * any],
        5 | 6 => &[0.0, 128.0, 256.0, 640.0, 1000.0, -50.0, 200.0 * any],
        7 => &[0.0, 16667.0, 1000.0, 1e6, -10.0],
        _ => &[0.0, 1.0, 100.0, 1e6, -10.0],
    };
    Action::Number(setting, values[rng.below(values.len())] as f32)
}

fn name(rng: &mut Rng) -> Action {
    let name = match rng.below(10) {
        0 => None,
        1 => Some(c"".to_owned()),
        2 => Some(c"nothing".to_owned()),
        3 => Some(c"LIGHTS".to_owned()),
        4 => Some(c"lights_".to_owned()),
        5 => Some(c"timedelta".to_owned()),
        _ => Some(NAMES[rng.below(COUNT)].to_owned()),
    };
    Action::Name(rng.below(8), name)
}

#[test]
fn settings_and_names_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    unsafe extern "C" {
        fn Cvar_RegisterVariable(setting: *mut c_void);
    }
    let [c, rust] = settings();
    // SAFETY: this thread has the lock, all are C strings, and the settings stay there.
    unsafe {
        assert_eq!(oracle_count_statistics() as usize, COUNT);
        for (c, rust) in c_r_stat_name.into_iter().zip(NAMES) {
            assert_eq!(CStr::from_ptr(c), rust);
        }
        for (c, rust) in c.into_iter().zip(rust) {
            // The text is what other tests have changed.
            oracle_change_text(c, c"5".as_ptr());
            oracle_change_text(rust, c"5".as_ptr());
            Cvar_RegisterVariable(c);
            Cvar_RegisterVariable(rust);
            assert!(oracle_same_setting(c, rust));
        }
    }
    assert_eq!(place(c"photoncache_cached"), 31);
    assert_eq!(place(c"photoncache_traced"), 32);
}

/// The start values of the settings, which other tests change. So this runs in a process
/// of its own.
#[test]
fn start_values_match() {
    if std::env::var_os("R_STATS_START").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "start_values_match"])
            .env("R_STATS_START", "1")
            .stdout(std::process::Stdio::null())
            .status();
        assert!(status.unwrap().success());
        return;
    }
    unsafe extern "C" {
        fn Cvar_RegisterVariable(setting: *mut c_void);
    }
    let [c, rust] = settings();
    for (c, rust) in c.into_iter().zip(rust) {
        // SAFETY: no other test runs, and the settings stay there.
        unsafe {
            Cvar_RegisterVariable(c);
            Cvar_RegisterVariable(rust);
            assert!(oracle_same_setting(c, rust));
        }
    }
}

#[test]
fn reports_match() {
    const CASES: usize = 4_000;
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(127);
    let mut seen = Vec::new();
    for case in 0..CASES {
        let screen = |rng: &mut Rng| {
            let speeds = [0, 1, 2, 2, 3][rng.below(5)];
            let size = [[640.0, 480.0], [320.0, 200.0], [2000.5, 1000.5]][rng.below(3)];
            Action::Screen(speeds, size, rng.below(3) as c_int * 24)
        };
        let mut actions = vec![screen(&mut rng), Action::Begin];
        actions.push(Action::Number(LENGTH, [4.0, 50.0, 150.0][rng.below(3)]));
        actions.push(Action::Number(GRAPH, (rng.below(3) > 0).into()));
        for _ in 0..rng.below(40) {
            actions.push(match rng.below(20) {
                0 => Action::Begin,
                1 => screen(&mut rng),
                2 | 3 => number(&mut rng),
                4 => name(&mut rng),
                5..12 => Action::End(scene(&mut rng), rng.bits()),
                // All are as long as the longest one of all cases, so they grow slowly.
                _ => report(&mut rng, 300 * case / CASES),
            });
        }
        if rng.below(8) == 0 {
            // More than fits.
            actions.extend((0..60).map(|_| report(&mut rng, 100)));
        }
        actions.push(Action::End(scene(&mut rng), rng.bits()));
        // SAFETY: this thread has the lock.
        seen.push(unsafe { compare(rng.bits() as u32, &actions) });
    }
    let count = |what: &str| seen.iter().filter(|text| text.contains(what)).count();
    for (what, at_least) in [
        ("time delta Location: ", 2_000),
        ("cl.time", 3_000),
        ("   -1 viewleaf", 2_000),
        (
            "    3 viewleaf  103 cluster 13 area  23 brushes   6 surfaces(     87 triangles)",
            1_000,
        ),
        ("text \"room %s", 1_000),
        ("R_TimeReport:", 200),
        ("finish", 1_500),
        (" lines: ", 2_000),
        // All 8 graphs of 50 frames.
        ("392 lines: ", 100),
        ("graph of 4, last 0", 100),
        ("to 0.100000", 150),
        ("to 8192.000000", 50),
        (" nan", 20),
        ("graph of 8192", 40),
        ("graph of 0", CASES),
        ("0 counted, forced 0", CASES),
        (" :timedelta", 2_000),
        ("active true", 2_000),
        ("active false", 2_000),
    ] {
        assert!(count(what) >= at_least, "{what}: {}", count(what));
    }
}
