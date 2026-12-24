//! `cvar.c` against its Rust replacement: both get the same random calls, and everything that
//! they print, return and keep is compared.

use std::ffi::{CStr, CString, c_char, c_int, c_uint};
use std::fmt::Write;
use std::ptr;
use std::sync::Mutex;

use dp_ffi::cvar::{LAYOUT, Setting, Settings, cvars_all};
use dp_oracle::com_crc16::c_CRC_Block;
use dp_oracle::sv_save::oracle_written;
use dp_oracle::{Rng, console, cvar::*};

const CLIENT: c_uint = 1 << 0;
const SERVER: c_uint = 1 << 1;
const ARCHIVE: c_uint = 1 << 5;
const READONLY: c_uint = 1 << 6;
const NOTIFY: c_uint = 1 << 7;
const USERINFO: c_uint = 1 << 9;
const PERSISTENT: c_uint = 1 << 10;
const PRIVATE: c_uint = 1 << 11;
const ALLOCATED: c_uint = 1 << 31;
const ANY: c_uint = !0;

/// There is one list of settings for the engine, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// How many settings of the engine there are.
const OWN: usize = 14;

struct Side {
    f: Functions,
    settings: *mut Settings,
    version: c_int,
    /// Print. The second one also limits the value to 10, and makes others for 4.
    callbacks: [Callback; 2],
    own: Vec<*mut Setting>,
}

/// Prints a setting. `setting` has to be complete, also for the next ones.
unsafe extern "C" fn print(setting: *mut Setting) {
    // SAFETY: the caller has a complete setting.
    unsafe { oracle_print_setting(setting) };
}

unsafe fn limit(setting: *mut Setting, f: &Functions, settings: *mut Settings) {
    // SAFETY: the caller has a complete setting.
    unsafe {
        print(setting);
        if (*setting).value == 4.0 {
            // In front of this one, and behind it.
            // The name comes after the flags.
            let name = *setting.cast::<*const c_char>().add(1);
            let name = CStr::from_ptr(name).to_str().unwrap_or("x");
            for name in [format!(" {name}"), format!("{name}0")] {
                let name = CString::new(name).unwrap();
                (f.Cvar_Get)(settings, name.as_ptr(), c"6".as_ptr(), CLIENT, ptr::null());
            }
        }
        if (*setting).value > 10.0 {
            (f.Cvar_SetValueQuick)(setting, 10.0);
        }
    }
}

unsafe extern "C" fn limit_c(setting: *mut Setting) {
    // SAFETY: as for `limit`.
    unsafe { limit(setting, &C, &raw mut c_cvars_all) };
}

unsafe extern "C" fn limit_rust(setting: *mut Setting) {
    // SAFETY: as for `limit`.
    unsafe { limit(setting, &RUST, &raw mut cvars_all) };
}

fn sides() -> [Side; 2] {
    let sides = [
        Side {
            f: C,
            settings: &raw mut c_cvars_all,
            version: 0,
            callbacks: [print, limit_c],
            own: Vec::new(),
        },
        Side {
            f: RUST,
            settings: &raw mut cvars_all,
            version: 1,
            callbacks: [print, limit_rust],
            own: Vec::new(),
        },
    ];
    for side in &sides {
        // SAFETY: nothing else uses the list.
        unsafe { oracle_forget_settings(side.settings, side.version) };
    }
    // SAFETY: as above.
    unsafe { oracle_local_settings(CLIENT | SERVER) };
    sides
}

#[derive(Debug, Clone)]
struct Call {
    kind: usize,
    /// The number of a setting of the engine.
    own: usize,
    words: Vec<CString>,
    flags: c_uint,
    number: f32,
    /// Which programs are loaded, a server runs, it is quiet, and everything is printed.
    state: [c_uint; 4],
    choice: usize,
}

const KINDS: usize = 40;

/// The kind that registers a setting of the engine.
const REGISTER: usize = 0;

/// SAFETY: `text` must be a string or null.
unsafe fn show(text: *const c_char) -> String {
    if text.is_null() {
        return "null".to_owned();
    }
    // SAFETY: the caller has a string.
    unsafe { CStr::from_ptr(text) }
        .to_bytes()
        .escape_ascii()
        .to_string()
}

impl Side {
    /// The name of a returned setting, because the pointers differ.
    unsafe fn name(&self, setting: *mut Setting) -> String {
        if setting.is_null() {
            return "none".to_owned();
        }
        let before = console();
        assert!(before.is_empty());
        // SAFETY: it is a complete setting.
        unsafe { oracle_print_setting(setting) };
        String::from_utf8_lossy(&console()).into_owned()
    }

    /// Makes a call. Returns everything that can be seen of it.
    fn run(&self, call: &Call, links: bool) -> (String, String) {
        let Self { f, settings, .. } = self;
        let settings = *settings;
        let own = self.own[call.own];
        let pointers: Vec<_> = call.words.iter().map(|word| word.as_ptr()).collect();
        let [name, value, other] = [1, 2, 3].map(|i| pointers.get(i).map_or(c"".as_ptr(), |p| *p));
        let Call { flags, number, .. } = *call;
        let [loaded, active, quiet, verbose] = call.state;
        let mut out = String::new();
        // SAFETY: all settings and texts exist. Only settings that a call made are deleted, and
        // nothing keeps them.
        unsafe {
            oracle_setting_state(
                self.version,
                loaded,
                active != 0,
                quiet as c_int,
                verbose as c_int,
            );
            let before = oracle_allocations();
            let command = || {
                let count = pointers.len() as c_int;
                oracle_setting_command(settings, flags, count, pointers.as_ptr())
            };
            let mut printed = String::new();
            let mut returned = |setting: *mut Setting| {
                printed = String::from_utf8_lossy(&console()).into_owned();
                self.name(setting)
            };
            match call.kind {
                REGISTER | 1 | 2 => (f.Cvar_RegisterVariable)(own),
                3 => (f.Cvar_RegisterVirtual)(own, name),
                4 => {
                    let callback = [None, Some(self.callbacks[0]), Some(self.callbacks[1])];
                    let setting = if number < 0.0 { ptr::null_mut() } else { own };
                    (f.Cvar_RegisterCallback)(setting, callback[call.choice % 3]);
                }
                5 => {
                    let text = returned((f.Cvar_FindVar)(settings, name, flags));
                    out += &text;
                }
                6 => {
                    let text = returned((f.Cvar_FindVarAfter)(settings, name, flags));
                    out += &text;
                }
                7 => {
                    let value = (f.Cvar_VariableValueOr)(settings, name, number, flags);
                    write!(out, "{:x}", value.to_bits()).unwrap();
                }
                8 => {
                    let value = (f.Cvar_VariableValue)(settings, name, flags);
                    write!(out, "{:x}", value.to_bits()).unwrap();
                }
                9 => out += &show((f.Cvar_VariableStringOr)(settings, name, value, flags)),
                10 => out += &show((f.Cvar_VariableString)(settings, name, flags)),
                11 => out += &show((f.Cvar_VariableDefString)(settings, name, flags)),
                12 => out += &show((f.Cvar_VariableDescription)(settings, name, flags)),
                13 => out += &show((f.Cvar_CompleteVariable)(settings, name, flags)),
                14 => {
                    let count = (f.Cvar_CompleteCountPossible)(settings, name, flags);
                    write!(out, "{count}").unwrap();
                }
                15 | 16 if !call.words[1].is_empty() => {
                    let list = (f.Cvar_CompleteBuildList)(settings, name, flags);
                    let mut next = list;
                    while !(*next).is_null() {
                        out += &show(*next);
                        out.push(' ');
                        next = next.add(1);
                    }
                    _Mem_Free(list.cast(), c"".as_ptr(), 0);
                }
                17 => (f.Cvar_CompleteCvarPrint)(settings, name, flags),
                18 => (f.Cvar_UpdateAllAutoCvars)(settings),
                19 => (f.Cvar_Callback)(if number < 0.0 { ptr::null_mut() } else { own }),
                20 => (f.Cvar_SetQuick)(if number < -5.0 { ptr::null_mut() } else { own }, value),
                21 => (f.Cvar_SetValueQuick)(own, number),
                22 => (f.Cvar_Set)(settings, name, value),
                23 => (f.Cvar_SetValue)(settings, name, number),
                24 | 25 => {
                    let description = if number < 0.0 { ptr::null() } else { other };
                    let setting = (f.Cvar_Get)(settings, name, value, flags, description);
                    out += &returned(setting);
                }
                26 => {
                    let command = if number < 0.0 { ptr::null() } else { name };
                    write!(out, "{}", (f.Cvar_Readonly)(own, command)).unwrap();
                }
                27 | 28 => write!(out, "{}", (f.Cvar_Command)(command())).unwrap(),
                29 => (f.Cvar_UnlockDefaults)(command()),
                30 => (f.Cvar_LockDefaults_f)(command()),
                31 if call.choice % 4 == 0 => (f.Cvar_SaveInitState)(settings),
                32 if call.choice % 4 == 0 => (f.Cvar_RestoreInitState)(settings),
                33 => {
                    let reset = [
                        f.Cvar_ResetToDefaults_All_f,
                        f.Cvar_ResetToDefaults_NoSaveOnly_f,
                        f.Cvar_ResetToDefaults_SaveOnly_f,
                    ];
                    reset[call.choice % 3](command());
                }
                34 => {
                    (f.Cvar_WriteVariables)(settings, ptr::null_mut());
                    let mut length = 0;
                    let written = oracle_written(&mut length);
                    if length > 0 {
                        let written = std::slice::from_raw_parts(written, length);
                        out += &written.escape_ascii().to_string();
                    }
                }
                35 => (f.Cvar_List_f)(command()),
                36 => (f.Cvar_Set_f)(command()),
                37 => (f.Cvar_SetA_f)(command()),
                38 => (f.Cvar_Del_f)(command()),
                39 => {
                    let setting = (f.Cvar_FindVar)(settings, name, ANY);
                    if !setting.is_null() {
                        let definition = (call.choice % 9) as c_int - 1;
                        let program = call.own as c_int % 3;
                        oracle_use_setting(setting, program, definition, call.own as c_int);
                    }
                }
                _ => {}
            }
            write!(out, " {} blocks\n{printed}", oracle_allocations() - before).unwrap();
            out += &String::from_utf8_lossy(&console());
            oracle_print_settings(settings, self.version, links);
        }
        (out, String::from_utf8_lossy(&console()).into_owned())
    }

    fn is_registered(&self, own: usize, name: &CStr) -> bool {
        // SAFETY: the list is complete.
        self.own[own] == unsafe { (self.f.Cvar_FindVar)(self.settings, name.as_ptr(), ANY) }
    }

    /// Whether a setting that isn't the engine's has the name of one that is.
    fn is_taken(&self, name: &CStr) -> bool {
        // SAFETY: the list is complete.
        !unsafe { (self.f.Cvar_FindVar)(self.settings, name.as_ptr(), ALLOCATED) }.is_null()
    }
}

/// Names that share their hash, some that only differ in case, and others.
fn names() -> Vec<CString> {
    let mut names: Vec<CString> = [
        "a", "A", "ab", "aB", "abc", "sv_a", "sv_ab", "SV_AB", "sv_b", "cmdlist", "cmd", "r_x",
        "r_*", "r_xy", "z\u{e4}", "_a b", "g\"\\$",
    ]
    .map(|name| CString::new(name).unwrap())
    .into();
    // SAFETY: the size is right.
    let hash = |name: &str| unsafe { c_CRC_Block(name.as_ptr(), name.len()) };
    for start in ["a", "sv_ab"] {
        let wanted = hash(start);
        let equal = (0..)
            .map(|i| format!("a{i}"))
            .filter(|name| hash(name) == wanted);
        names.extend(equal.take(3).map(|name| CString::new(name).unwrap()));
    }
    names
}

fn value(rng: &mut Rng) -> CString {
    let fixed = [
        "",
        "0",
        "1",
        "1.5",
        "-3",
        "1 2 3",
        " 4\t5.25",
        "\n7 8 9 10",
        "abc",
        "1x 2y",
        "a\"b\\$c",
        "0x10",
        "+2",
        ".5",
        "11",
        "12",
        "1000000",
        "\x01^1red",
        "   ",
        "z\u{e4}",
    ];
    let text = match rng.below(4) {
        0 => format!("{}", rng.signed() * 20.0),
        1 => format!("{} {}", rng.below(30), rng.signed()),
        _ => fixed[rng.below(fixed.len())].to_owned(),
    };
    CString::new(text).unwrap()
}

fn some_flags(rng: &mut Rng) -> c_uint {
    let mut flags = [CLIENT, SERVER, CLIENT | SERVER][rng.below(3)];
    for flag in [ARCHIVE, READONLY, NOTIFY, USERINFO, PERSISTENT, PRIVATE] {
        if rng.below(5) == 0 {
            flags |= flag;
        }
    }
    flags
}

fn call(rng: &mut Rng, names: &[CString]) -> Call {
    let kind = rng.below(KINDS);
    let mut words = vec![names[rng.below(names.len())].clone()];
    let count = match rng.below(6) {
        0 => 1,
        1 => 2,
        2 | 3 => 3,
        _ => 4,
    };
    for i in 1..count.max(if kind < 27 || kind == 39 { 4 } else { 1 }) {
        let is_name = i == 1 || (kind == 38 && i < 4);
        words.push(match rng.below(12) {
            0 if is_name => c"".to_owned(),
            1 | 2 if is_name && kind != 36 && kind != 37 => {
                let parts = [
                    "s", "SV_", "a", "A", "r_", "?", "*b*", "a?", "sv_*", "*", "q",
                ];
                CString::new(parts[rng.below(parts.len())]).unwrap()
            }
            _ if is_name => names[rng.below(names.len())].clone(),
            _ => value(rng),
        });
    }
    Call {
        kind,
        own: rng.below(OWN),
        words,
        flags: match kind {
            5..=17 if rng.below(3) == 0 => ANY,
            24 | 25 => some_flags(rng),
            _ => [CLIENT | SERVER, SERVER, CLIENT, ARCHIVE][rng.below(3 + usize::from(kind < 18))],
        },
        number: match rng.below(3) {
            0 => rng.below(40) as f32 - 20.0,
            _ => (rng.signed() * 20.0) as f32,
        },
        state: [
            rng.below(8),
            rng.below(2),
            rng.below(3) / 2,
            rng.below(4) / 3,
        ]
        .map(|n| n as c_uint),
        choice: rng.below(36),
    }
}

/// Gives both versions the same settings of the engine.
fn prepare(rng: &mut Rng, names: &[CString], sides: &mut [Side; 2]) -> Vec<CString> {
    let own: Vec<_> = (0..OWN)
        .map(|_| {
            (
                some_flags(rng),
                names[rng.below(names.len())].clone(),
                value(rng),
            )
        })
        .collect();
    for side in sides {
        // SAFETY: nothing else uses the list, and these are strings.
        unsafe { oracle_forget_settings(side.settings, side.version) };
        side.own = own
            .iter()
            // SAFETY: the texts are strings that stay there.
            .map(|(flags, name, value)| unsafe {
                oracle_new_setting(*flags, name.as_ptr(), value.as_ptr())
            })
            .collect();
    }
    own.into_iter().map(|(_, name, _)| name).collect()
}

#[test]
fn layout_matches() {
    let mut expected = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_setting_layout(expected.as_mut_ptr()) };
    assert_eq!(LAYOUT, expected[..count]);
}

#[test]
fn random_calls_match() {
    let _turn = TURN.lock().unwrap();
    let names = names();
    let mut rng = Rng(62);
    let mut sides = sides();
    let mut most = 0;
    let mut replaced = 0;
    for sequence in 0..4000 {
        let own = prepare(&mut rng, &names, &mut sides);
        // SAFETY: only this test reads it now.
        unsafe { oracle_local_settings([CLIENT | SERVER, SERVER][rng.below(4) / 3]) };
        let length = 20 + rng.below(100);
        for step in 0..length {
            let call = call(&mut rng, &names);
            // A setting of the engine can replace another one with its name.
            let last = call.kind <= 2 && sides[0].is_taken(&own[call.own]);
            if last && rng.below(4) != 0 {
                continue;
            }
            // Only registered settings get other names.
            if call.kind == 3 && !sides[0].is_registered(call.own, &own[call.own]) {
                continue;
            }
            let links = !last && (step % 16 == 0 || step + 1 == length);
            let [c, rust] = [0, 1].map(|i| sides[i].run(&call, links));
            assert_eq!(rust.0, c.0, "{sequence} {step} {call:?}");
            assert_eq!(rust.1, c.1, "{sequence} {step} {call:?}");
            most = most.max(c.1.lines().count());
            if last {
                replaced += 1;
                break;
            }
        }
    }
    assert!(most > 15 && replaced > 100, "{most} {replaced}");
}

#[test]
fn long_texts_match() {
    let _turn = TURN.lock().unwrap();
    let names = names();
    let mut rng = Rng(63);
    let mut sides = sides();
    for _ in 0..30 {
        prepare(&mut rng, &names, &mut sides);
        for kind in [36, 37, 34, 27, 22, 34, 35, 30, 34] {
            let mut call = call(&mut rng, &names);
            call.kind = kind;
            let length = [900, 1022, 1023, 1024, 8191, 16382, 16383, 16384, 20000][rng.below(9)];
            let letter = b"a\"$"[rng.below(3)];
            let long = CString::new(vec![letter; length]).unwrap();
            let name = if rng.below(3) == 0 {
                &long
            } else {
                &names[rng.below(5)]
            };
            call.words = match kind {
                27 => vec![name.clone(), long.clone()],
                _ => vec![c"set".to_owned(), name.clone(), long.clone()],
            };
            call.flags = CLIENT | SERVER | ARCHIVE;
            let [c, rust] = [0, 1].map(|i| sides[i].run(&call, false));
            assert!(rust == c, "{kind} {length} {letter}");
        }
    }
}

/// Numbers that don't fit an `int`, which x86 turns into the smallest one.
#[test]
fn large_numbers_match() {
    let _turn = TURN.lock().unwrap();
    let names = names();
    let mut rng = Rng(64);
    let mut sides = sides();
    let own_names = prepare(&mut rng, &names, &mut sides);
    let numbers = [
        1e9,
        -1e9,
        16777216.0,
        2147483520.0,
        2147483648.0,
        -2147483648.0,
        -2147483904.0,
        1e10,
        -1e20,
        f32::MAX,
        f32::MIN,
        f32::MIN_POSITIVE,
        1e-45,
        1e-7,
        0.1,
        -0.0,
        0.5,
        1234567.9,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    let texts = [
        "1e40",
        "-1e40",
        "nan",
        "inf",
        "-inf",
        "2147483647",
        "2147483648",
        "1e10",
        "-1e-50",
    ];
    for (own, own_name) in own_names.iter().enumerate().take(OWN) {
        for &number in &numbers {
            for kind in [REGISTER, 21, 23, 7] {
                if kind == REGISTER && sides[0].is_taken(own_name) {
                    continue;
                }
                let mut call = call(&mut rng, &names);
                (call.kind, call.own, call.number) = (kind, own, number);
                let [c, rust] = [0, 1].map(|i| sides[i].run(&call, false));
                assert_eq!(rust, c, "{call:?}");
            }
        }
        for text in texts {
            for kind in [20, 24, 7] {
                let mut call = call(&mut rng, &names);
                (call.kind, call.own, call.number) = (kind, own, 1.0);
                call.words.truncate(2);
                call.words.resize(2, names[0].clone());
                call.words.push(CString::new(text).unwrap());
                let [c, rust] = [0, 1].map(|i| sides[i].run(&call, false));
                assert_eq!(rust, c, "{call:?}");
            }
        }
    }
}

/// Vectors of a program, whose numbers have any white space between them.
#[test]
fn vectors_match() {
    let _turn = TURN.lock().unwrap();
    let mut rng = Rng(65);
    let mut sides = sides();
    let names = [c"smoke".to_owned()];
    prepare(&mut rng, &names, &mut sides);
    let parts = [
        " ", " ", "\t", "\r", "\n", "\x0b", "1", "-2.5", "3e2", "x", "7", ".25", "+", "\"",
    ];
    let mut seen = 0;
    for step in 0..20_000 {
        let text: String = (0..rng.below(9))
            .map(|_| parts[rng.below(parts.len())])
            .collect();
        for (kind, choice) in [(24, 0), (39, 3)] {
            let mut call = call(&mut rng, &names);
            (call.kind, call.own, call.choice, call.number) = (kind, 0, choice, 1.0);
            call.state = [7, 0, 0, 0];
            call.words = vec![
                c"".to_owned(),
                names[0].clone(),
                CString::new(&*text).unwrap(),
            ];
            call.words.push(c"".to_owned());
            let [c, rust] = [0, 1].map(|i| sides[i].run(&call, false));
            assert_eq!(rust, c, "{step} {text:?}");
            seen += usize::from(c.1.contains(" 3f800000 c0200000 "));
        }
    }
    assert!(seen > 10, "{seen}");
}
