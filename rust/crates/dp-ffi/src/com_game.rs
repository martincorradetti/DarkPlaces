//! Replaces `com_game.c`; declared in `com_game.h`.
//!
//! Which game the engine is running. Other files read the variables here directly, and
//! `fs.c` also writes to [`com_modname`].

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint};
use core::ptr;

use dp_text::game::{GAMES, Game, Mode, from_directories, from_keyword, from_program};

use crate::engine::{self, Con_Printf, Sys_CheckParm, Sys_Error, argument};
use crate::raw;

/// `MAX_OSPATH`, the space for a path. The oracle compares this with the header.
const MAX_OSPATH: usize = if cfg!(windows) {
    260
} else if cfg!(any(
    target_vendor = "apple",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
)) {
    1024
} else {
    4096
};

/// `MAX_GAMEDIRS`, the most directories that can be in use.
pub const MAX_DIRECTORIES: usize = 17;
/// `MAX_QPATH`, the space for the name of one.
pub const MAX_QPATH: usize = 128;
/// `GAMEDIRS_SUCCESS`: there are new directories.
pub const SUCCESS: c_int = 1;

/// A variable that C code can also use.
#[repr(transparent)]
pub struct Variable<T>(UnsafeCell<T>);

// SAFETY: the engine only changes these while nothing else uses them, and what they point
// to is never gone.
unsafe impl<T> Sync for Variable<T> {}

impl<T: Copy> Variable<T> {
    const fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    fn set(&self, value: T) {
        // SAFETY: always valid, and see above.
        unsafe { *self.0.get() = value };
    }

    /// The value.
    pub fn get(&self) -> T {
        // SAFETY: as above.
        unsafe { *self.0.get() }
    }
}

macro_rules! variables {
    ($($(#[$comment:meta])* $name:ident: $type:ty = $value:expr;)*) => {
        $(
            $(#[$comment])*
            #[unsafe(no_mangle)]
            pub static $name: Variable<$type> = Variable::new($value);
        )*
    };
}

variables! {
    /// The game.
    gamemode: Mode = Mode::Normal;
    /// Its name.
    gamename: *const c_char = ptr::null();
    /// Its name for lists of servers, which can't contain spaces.
    gamenetworkfiltername: *const c_char = ptr::null();
    /// The directory of its files.
    gamedirname1: *const c_char = ptr::null();
    /// The directory of files that replace some of those, or null.
    gamedirname2: *const c_char = ptr::null();
    /// How the names of screenshots start.
    gamescreenshotname: *const c_char = ptr::null();
    /// The directory for the files of a user.
    gameuserdirname: *const c_char = ptr::null();
    /// The directory of the mod, for other computers.
    com_modname: [c_char; MAX_OSPATH] = [0; MAX_OSPATH];
    /// The game that the program was started for.
    com_startupgamemode: Mode = Mode::Normal;
    /// Its group, which can't change.
    com_startupgamegroup: Mode = Mode::Normal;
}

/// [`gamenetworkfiltername`], if it had spaces.
static NETWORK_NAME: Variable<[c_char; 64]> = Variable::new([0; 64]);

unsafe extern "C" {
    /// The directories in use. The main one is the last.
    static mut fs_numgamedirs: c_int;
    static mut fs_gamedirs: [[c_char; MAX_QPATH]; MAX_DIRECTORIES];
    /// Changes the directories to those of the game, and then these. The last two are
    /// whether they have to exist, and whether to give up if one can't be used.
    fn FS_SetGameDirs(
        count: c_int,
        directories: *const *const c_char,
        fail_missing: bool,
        abort: bool,
    ) -> c_int;
    /// Puts the name of the game in the text that describes the engine.
    fn Host_UpdateVersion();
    /// The game that the engine was built for (`FORCEGAME`), or null. In
    /// `rust/bridge_common.c`.
    fn Bridge_ForcedGame() -> *const c_char;
}

/// Finds out which game to run, from the arguments of the program or its name.
///
/// # Safety
///
/// Only the main thread may call this, when the arguments are known.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn COM_InitGameType() {
    let is_selected = |game: &&Game| {
        // SAFETY: a C string.
        unsafe { Sys_CheckParm(game.option.as_ptr()) != 0 }
    };
    let selected = GAMES.iter().rev().find(is_selected);
    let game = selected.unwrap_or_else(|| {
        // SAFETY: the caller guarantees the arguments, which are C strings or null.
        unsafe {
            let forced = Bridge_ForcedGame();
            if forced.is_null() {
                from_program(raw::text(*engine::sys.arguments), MAX_OSPATH - 1)
            } else {
                from_keyword(raw::text(forced))
            }
        }
    });
    com_startupgamemode.set(game.mode);
    com_startupgamegroup.set(game.group);
    set_game(game);
}

/// Finds out which game of the same group fits to some directories, and changes to both.
/// The last directory is the main one. `init` is for the start of the program, when a mod
/// that was selected stays, even if the directories don't belong to it.
///
/// Returns an `addgamedirs_t`.
///
/// # Safety
///
/// Only the main thread may call this. `gamedirs` must have `numgamedirs` C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn COM_ChangeGameTypeForGameDirs(
    numgamedirs: c_uint,
    gamedirs: *const *const c_char,
    failmissing: bool,
    init: bool,
) -> c_int {
    let default = init.then(|| com_startupgamemode.get());
    // SAFETY: the caller guarantees this. Nothing changes the directories meanwhile.
    let game = unsafe {
        let directories = raw::slice(gamedirs, raw::length(numgamedirs as c_int)).iter();
        let directories = directories.map(|&directory| raw::text(directory));
        from_directories(com_startupgamegroup.get(), default, directories)
    };
    let Some(game) = game else {
        // SAFETY: a plain message.
        unsafe { Sys_Error(c"BUG: failed to find the base game!".as_ptr()) }
    };
    set_game(game);

    // SAFETY: the caller guarantees the directories. The formats fit to the values, which
    // are all C strings.
    unsafe {
        let result = FS_SetGameDirs(numgamedirs as c_int, gamedirs, failmissing, !init);
        if result == SUCCESS {
            print_game();
            Host_UpdateVersion();
        }
        result
    }
}

/// Prints the game and its directories, those that aren't its own in another color.
///
/// # Safety
///
/// There must be a game and directories.
unsafe fn print_game() {
    // SAFETY: the caller guarantees this. The number of directories is right.
    unsafe {
        let several = fs_numgamedirs > 1;
        let word = if several { c"gamedirs" } else { c"gamedir" };
        Con_Printf(
            c"Game is %s using %s".as_ptr(),
            gamename.get(),
            word.as_ptr(),
        );
        let directories = (&raw const fs_gamedirs).cast::<[c_char; MAX_QPATH]>();
        for i in 0..raw::length(fs_numgamedirs) {
            let directory = directories.add(i).cast();
            let is = |own: &Variable<*const c_char>| {
                !own.get().is_null()
                    && raw::text(directory).eq_ignore_ascii_case(raw::text(own.get()))
            };
            let color = if is(&gamedirname1) || is(&gamedirname2) {
                c"^9"
            } else {
                c"^7"
            };
            Con_Printf(c" %s%s".as_ptr(), color.as_ptr(), directory);
        }
        Con_Printf(c"\n".as_ptr());
        Con_Printf(
            c"gamename for server filtering: %s\n".as_ptr(),
            gamenetworkfiltername.get(),
        );
    }
}

/// Sets all variables for a game. If it is the one that the program was started for, some
/// arguments of the program take precedence.
fn set_game(game: &Game) {
    let started = game.mode == com_startupgamemode.get();
    let custom = |option| if started { argument(option) } else { None };
    let or = |custom: Option<*const c_char>, usual: &CStr| custom.unwrap_or(usual.as_ptr());

    let name = custom(c"-customgamename");
    let network_name = custom(c"-customgamenetworkfiltername").or(name);
    let mod_directory = custom(c"-customgamedirname2").or(game.mod_directory.map(CStr::as_ptr));
    // SAFETY: a C string.
    let mod_directory = mod_directory.filter(|&directory| unsafe { *directory != 0 });

    gamemode.set(game.mode);
    gamename.set(or(name, game.name));
    gamedirname1.set(or(custom(c"-customgamedirname1"), game.directory));
    gamedirname2.set(mod_directory.unwrap_or(ptr::null()));
    let screenshot_name = custom(c"-customgamescreenshotname");
    gamescreenshotname.set(or(screenshot_name, game.screenshot_name));
    gameuserdirname.set(or(custom(c"-customgameuserdirname"), game.user_directory));
    // SAFETY: a C string that is never gone.
    let network_name = unsafe { without_spaces(or(network_name, game.network_name)) };
    gamenetworkfiltername.set(network_name);
}

/// Replaces the spaces of a name, because they would separate the parts of requests to the
/// servers that have the lists. Shortens the name if it has any and is too long.
///
/// # Safety
///
/// `name` must be a C string that is never gone.
unsafe fn without_spaces(name: *const c_char) -> *const c_char {
    // SAFETY: the caller guarantees the string. Nothing else uses the buffer, and its size
    // is right.
    unsafe {
        if !raw::text(name).contains(&b' ') {
            return name;
        }
        let buffer = NETWORK_NAME.0.get();
        engine::dp__strlcpy(
            buffer.cast(),
            name,
            size_of_val(&*buffer),
            c"COM_SetGameType".as_ptr(),
            line!(),
        );
        for byte in &mut *buffer {
            if *byte == b' ' as c_char {
                *byte = b'_' as c_char;
            }
        }
        buffer.cast()
    }
}
