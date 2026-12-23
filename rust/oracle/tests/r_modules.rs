//! `r_modules.c` against its Rust replacement: what is called and printed, in which order.
//!
//! The functions of the modules use the list themselves, and sometimes abandon the frame.

use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::r_modules::*;
use dp_oracle::meshqueue::{Host_Error, oracle_catch_call};
use dp_oracle::{Rng, console, r_modules::*};

/// The lists are the same for all threads.
static LISTS: Mutex<()> = Mutex::new(());

type Register = unsafe extern "C" fn(
    *const std::ffi::c_char,
    Callback,
    Callback,
    Callback,
    Option<Callback>,
    Option<Callback>,
);

/// A version of the file.
struct Version {
    register: Register,
    init: Callback,
    /// Start, shut down, new map, device lost, device restored, and the command.
    actions: [Callback; 6],
}

const VERSIONS: [Version; 2] = [
    Version {
        register: c_R_RegisterModule,
        init: c_R_Modules_Init,
        actions: [
            c_R_Modules_Start,
            c_R_Modules_Shutdown,
            c_R_Modules_NewMap,
            c_R_Modules_DeviceLost,
            c_R_Modules_DeviceRestored,
            oracle_run_command,
        ],
    },
    Version {
        register: R_RegisterModule,
        init: R_Modules_Init,
        actions: [
            R_Modules_Start,
            R_Modules_Shutdown,
            R_Modules_NewMap,
            R_Modules_DeviceLost,
            R_Modules_DeviceRestored,
            oracle_run_command,
        ],
    },
];

/// More than there is space for. Some are the start of others.
const NAMES: [&CStr; 26] = [
    c"GL_Main",
    c"GL_Backend",
    c"GL_Draw",
    c"GL",
    c"",
    c"sbar",
    c"Sbar",
    c"R_Sky",
    c"R_Textures",
    c"R_Shadow",
    c"R_Particles",
    c"Palette",
    c"Models",
    c"a",
    c"b",
    c"c",
    c"d",
    c"e",
    c"f",
    c"g",
    c"h",
    c"i",
    c"100%s",
    c"k",
    c"l",
    c"m",
];

/// What the functions of the modules do. Only numbers, because those may leave with
/// `longjmp`.
#[derive(Clone, Copy, Default)]
struct Script {
    version: usize,
    random: u64,
    /// How often a function still does something.
    surprises: usize,
}

thread_local! {
    static SCRIPT: Cell<Script> = const { Cell::new(Script { version: 0, random: 0, surprises: 0 }) };
}

/// The next random number of the script.
fn chance(bound: usize) -> usize {
    let mut script = SCRIPT.get();
    let mut rng = Rng(script.random);
    let result = rng.below(bound);
    script.random = rng.0;
    SCRIPT.set(script);
    result
}

unsafe extern "C" fn callback<const KIND: usize, const NUMBER: usize>() {
    let kind = [c"start ", c"shutdown ", c"new map ", c"lost ", c"restored "][KIND];
    let number = [c"0\n", c"1\n", c"2\n", c"3\n"][NUMBER];
    // SAFETY: C strings. Nothing here has a destructor.
    unsafe {
        Con_Print(kind.as_ptr());
        Con_Print(number.as_ptr());
    }
    let mut script = SCRIPT.get();
    if script.surprises == 0 || chance(4) > 0 {
        return;
    }
    script = SCRIPT.get();
    script.surprises -= 1;
    SCRIPT.set(script);
    let version = &VERSIONS[script.version];
    // SAFETY: this thread has the lock.
    unsafe {
        match chance(10) {
            0..4 => register(version),
            9 => Host_Error(c"test".as_ptr()),
            action => version.actions[action - 4](),
        }
    }
}

/// The functions of a kind.
const fn callbacks<const KIND: usize>() -> [Callback; 4] {
    [
        callback::<KIND, 0>,
        callback::<KIND, 1>,
        callback::<KIND, 2>,
        callback::<KIND, 3>,
    ]
}

/// Adds a random module.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn register(version: &Version) {
    let name = NAMES[chance(NAMES.len())];
    let [start, shutdown, new_map] = [callbacks::<0>(), callbacks::<1>(), callbacks::<2>()]
        .map(|functions| functions[chance(4)]);
    let [lost, restored] = [callbacks::<3>(), callbacks::<4>()]
        .map(|functions| (chance(3) > 0).then_some(functions[chance(4)]));
    // SAFETY: the names are never gone, and the functions can be called at any time.
    unsafe { (version.register)(name.as_ptr(), start, shutdown, new_map, lost, restored) };
}

unsafe extern "C" fn register_one() {
    // SAFETY: the caller has the lock.
    unsafe { register(&VERSIONS[SCRIPT.get().version]) };
}

#[test]
fn modules_match() {
    let _lock = LISTS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(81);
    let mut seen = Vec::new();
    for case in 0..100_000 {
        let steps: Vec<_> = (0..1 + rng.below(60)).map(|_| rng.below(20)).collect();
        let script = Script {
            version: 0,
            random: rng.bits(),
            surprises: [0, 0, 1, 5, 20][rng.below(5)],
        };
        // SAFETY: this thread has the lock.
        unsafe { clear_modules() };
        let [c, rust] = [0, 1].map(|version| {
            SCRIPT.set(Script { version, ..script });
            let functions = &VERSIONS[version];
            // SAFETY: this thread has the lock. The last steps show what is in the list.
            unsafe {
                (functions.init)();
                for &step in steps.iter().chain(&[6, 6, 8, 9, 10, 7, 11]) {
                    let function = match step {
                        6..12 => functions.actions[step - 6],
                        _ => register_one,
                    };
                    if oracle_catch_call(function) {
                        Con_Print(c"left\n".as_ptr());
                    }
                }
            }
            String::from_utf8(console()).unwrap()
        });
        assert_eq!(rust, c, "case {case}: {steps:?}");
        seen.push(c);
    }
    for (what, at_least) in [
        ("registered twice", 50_000),
        ("ran out of renderer module slots (20)", 5_000),
        ("already active", 90_000),
        ("command r_restart for 1: restarts renderer", 100_000),
        ("lost ", 80_000),
        ("restored ", 80_000),
        ("Stopping render module \"100%s\"", 20_000),
        ("start 1\ndebug: Stopping", 1_000),
        ("start 1\nleft", 1_000),
        ("shutdown 1\nleft", 1_000),
    ] {
        let count = seen.iter().filter(|text| text.contains(what)).count();
        assert!(count >= at_least, "{what}: {count}");
    }
}

/// The limit itself, without anything random.
#[test]
fn the_last_place_can_be_used() {
    let _lock = LISTS.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: this thread has the lock.
    unsafe { clear_modules() };
    let [c, rust] = [0, 1].map(|version| {
        let version = &VERSIONS[version];
        for name in &NAMES[..MAX_MODULES] {
            // SAFETY: this thread has the lock.
            unsafe {
                let [start, stop, new_map] = [callbacks::<0>(), callbacks::<1>(), callbacks::<2>()];
                (version.register)(name.as_ptr(), start[0], stop[0], new_map[0], None, None);
                // The same name at another place in memory.
                let copy: CString = (*name).into();
                (version.register)(copy.as_ptr(), start[1], stop[1], new_map[1], None, None);
            }
        }
        // SAFETY: as above.
        unsafe {
            (version.actions[0])();
            (version.actions[1])();
        }
        String::from_utf8(console()).unwrap()
    });
    assert_eq!(rust, c);
    assert_eq!(c.matches("Starting").count(), MAX_MODULES);
    assert_eq!(c.matches("registered twice").count(), MAX_MODULES);
}

#[test]
fn the_command_needs_no_argument() {
    let _lock = LISTS.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: this thread has the lock.
    unsafe {
        clear_modules();
        R_Modules_Restart_f(null_mut());
    }
    assert_eq!(
        console(),
        b"start video\nRestarting renderer\nloading, startup 0\n"
    );
}
