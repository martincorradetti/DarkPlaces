//! The settings of the virtual machine for QuakeC programs, and its commands.

#![allow(non_upper_case_globals, reason = "these are the names of the settings")]

use core::ffi::{CStr, c_char, c_uint, c_void};

use crate::engine::{OwnSetting, Setting};
use crate::prvm_edict::entities::*;

const BOTH: c_uint = Setting::CLIENT | Setting::SERVER;

/// The language of texts in programs, or "dump" to save them for translators.
#[unsafe(no_mangle)]
pub static prvm_language: OwnSetting = OwnSetting::new(BOTH | Setting::ARCHIVE, c"prvm_language", c"", c"when set, loads PROGSFILE.LANGUAGENAME.po and common.LANGUAGENAME.po for string translations; when set to dump, PROGSFILE.pot is written from the strings in the progs");

/// Whether to print each statement.
#[unsafe(no_mangle)]
pub static prvm_traceqc: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_traceqc",
    c"0",
    c"prints every QuakeC statement as it is executed (only for really thorough debugging!)",
);

/// Whether to count how often each statement is run.
#[unsafe(no_mangle)]
pub static prvm_statementprofiling: OwnSetting = OwnSetting::new(BOTH, c"prvm_statementprofiling", c"0", c"counts how many times each QuakeC statement has been executed, these counts are displayed in prvm_printfunction output (if enabled)");

/// Whether to measure how long functions take.
#[unsafe(no_mangle)]
pub static prvm_timeprofiling: OwnSetting = OwnSetting::new(BOTH, c"prvm_timeprofiling", c"0", c"counts how long each function has been executed, these counts are displayed in prvm_profile output (if enabled)");

/// What to report when it is reached for the first time.
#[unsafe(no_mangle)]
pub static prvm_coverage: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_coverage",
    c"0",
    c"report and count coverage events (1: per-function, 2: coverage() builtin, 4: per-statement)",
);

/// Whether warnings say where the program is.
#[unsafe(no_mangle)]
pub static prvm_backtraceforwarnings: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_backtraceforwarnings",
    c"0",
    c"print a backtrace for warnings too",
);

/// Whether to look for forgotten texts and entities when a program ends.
#[unsafe(no_mangle)]
pub static prvm_leaktest: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_leaktest",
    c"0",
    c"try to detect memory leaks in strings or entities",
);

/// Whether names of targets are uses of an entity.
#[unsafe(no_mangle)]
pub static prvm_leaktest_follow_targetname: OwnSetting = OwnSetting::new(BOTH, c"prvm_leaktest_follow_targetname", c"0", c"if set, target/targetname links are considered when leak testing; this should normally not be required, as entities created during startup - e.g. info_notnull - are never considered leaky");

/// Kinds of entities that are never forgotten.
#[unsafe(no_mangle)]
pub static prvm_leaktest_ignore_classnames: OwnSetting = OwnSetting::new(BOTH, c"prvm_leaktest_ignore_classnames", c"", c"classnames of entities to NOT leak check because they are found by find(world, classname, ...) but are actually spawned by QC code (NOT map entities)");

/// Whether to save the game when a program fails.
#[unsafe(no_mangle)]
pub static prvm_errordump: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_errordump",
    c"0",
    c"write a savegame on crash to crash-server.dmp",
);

/// The same when a program gets to a breakpoint.
#[unsafe(no_mangle)]
pub static prvm_breakpointdump: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_breakpointdump",
    c"0",
    c"write a savegame on breakpoint to breakpoint-server.dmp",
);

/// How long after the start entities can be used again at once.
#[unsafe(no_mangle)]
pub static prvm_reuseedicts_startuptime: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_reuseedicts_startuptime",
    c"2",
    c"allows immediate re-use of freed entity slots during start of new level (value in seconds)",
);

/// Whether entities are never used again in the same frame.
#[unsafe(no_mangle)]
pub static prvm_reuseedicts_neverinsameframe: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_reuseedicts_neverinsameframe",
    c"1",
    c"never allows re-use of freed entity slots during same frame",
);

/// Whether to look for unused texts.
#[unsafe(no_mangle)]
pub static prvm_garbagecollection_enable: OwnSetting = OwnSetting::new(BOTH, c"prvm_garbagecollection_enable", c"1", c"automatically scan for and free resources that are not referenced by the code being executed in the VM");

/// Whether to print which ones were found.
#[unsafe(no_mangle)]
pub static prvm_garbagecollection_notify: OwnSetting = OwnSetting::new(BOTH, c"prvm_garbagecollection_notify", c"0", c"print out a notification for each resource freed by garbage collection (set developer >= 1 to see these)");

/// How many variables and texts to look at in a second.
#[unsafe(no_mangle)]
pub static prvm_garbagecollection_scan_limit: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_garbagecollection_scan_limit",
    c"50000",
    c"scan this many fields or resources per second to free up unreferenced resources",
);

/// Whether to free unused texts.
#[unsafe(no_mangle)]
pub static prvm_garbagecollection_strings: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_garbagecollection_strings",
    c"1",
    c"automatically call strunzone() on strings that are not referenced",
);

/// Whether to print warnings about wrong texts.
#[unsafe(no_mangle)]
pub static prvm_stringdebug: OwnSetting = OwnSetting::new(
    BOTH,
    c"prvm_stringdebug",
    c"0",
    c"Print debug and warning messages related to strings",
);

/// Fields where a backslash is only a character.
#[unsafe(no_mangle)]
pub static sv_entfields_noescapes: OwnSetting = OwnSetting::new(Setting::SERVER, c"sv_entfields_noescapes", c"wad", c"Space-separated list of fields in which backslashes won't be parsed as escapes when loading entities from .bsp or .ent files. This is a workaround for buggy maps with unescaped backslashes used as path separators (only forward slashes are allowed in Quake VFS paths).");

/// Whether a division by 0 gives 0.
#[unsafe(no_mangle)]
pub static prvm_gameplayfix_div0is0: OwnSetting = OwnSetting::new(Setting::SERVER, c"prvm_gameplayfix_div0is0", c"0", c"When set to 1, floating point division by 0 will return zero instead of returning the IEEE standardized result (likely nan or inf). Other ways of getting non-finite values are not affected, and the warning will still print.");

/// `xcommand_t`: a function for a command.
type Command = unsafe extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn PRVM_Profile_f(cmd: *mut c_void);
    fn PRVM_ChildProfile_f(cmd: *mut c_void);
    fn PRVM_CallProfile_f(cmd: *mut c_void);
    fn PRVM_PrintFunction_f(cmd: *mut c_void);
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: Command,
        description: *const c_char,
    );
}

/// The commands of the console, with their functions and descriptions.
const COMMANDS: [(&CStr, Command, &CStr); 20] = [
(c"prvm_edict", PRVM_ED_PrintEdict_f, c"print all data about an entity number in the selected VM (server, client, menu)"),
(c"prvm_edicts", PRVM_ED_PrintEdicts_f, c"prints all data about all entities in the selected VM (server, client, menu)"),
(c"prvm_edictcount", PRVM_ED_Count_f, c"prints number of active entities in the selected VM (server, client, menu)"),
(c"prvm_profile", PRVM_Profile_f, c"prints execution statistics about the most used QuakeC functions in the selected VM (server, client, menu)"),
(c"prvm_childprofile", PRVM_ChildProfile_f, c"prints execution statistics about the most used QuakeC functions in the selected VM (server, client, menu), sorted by time taken in function with child calls"),
(c"prvm_callprofile", PRVM_CallProfile_f, c"prints execution statistics about the most time consuming QuakeC calls from the engine in the selected VM (server, client, menu)"),
(c"prvm_fields", PRVM_Fields_f, c"prints usage statistics on properties (how many entities have non-zero values) in the selected VM (server, client, menu)"),
(c"prvm_globals", PRVM_Globals_f, c"prints all global variables in the selected VM (server, client, menu)"),
(c"prvm_global", PRVM_Global_f, c"prints value of a specified global variable in the selected VM (server, client, menu)"),
(c"prvm_globalset", PRVM_GlobalSet_f, c"sets value of a specified global variable in the selected VM (server, client, menu)"),
(c"prvm_edictset", PRVM_ED_EdictSet_f, c"changes value of a specified property of a specified entity in the selected VM (server, client, menu)"),
(c"prvm_edictget", PRVM_ED_EdictGet_f, c"retrieves the value of a specified property of a specified entity in the selected VM (server, client menu) into a cvar or to the console"),
(c"prvm_globalget", PRVM_ED_GlobalGet_f, c"retrieves the value of a specified global variable in the selected VM (server, client menu) into a cvar or to the console"),
(c"prvm_printfunction", PRVM_PrintFunction_f, c"prints a disassembly (QuakeC instructions) of the specified function in the selected VM (server, client, menu)"),
(c"cl_cmd", PRVM_GameCommand_Client_f, c"calls the client QC function GameCommand with the supplied string as argument"),
(c"menu_cmd", PRVM_GameCommand_Menu_f, c"calls the menu QC function GameCommand with the supplied string as argument"),
(c"sv_cmd", PRVM_GameCommand_Server_f, c"calls the server QC function GameCommand with the supplied string as argument"),
(c"prvm_breakpoint", PRVM_Breakpoint_f, c"marks a statement or function as breakpoint (when this is executed, a stack trace is printed); to actually halt and investigate state, combine this with a gdb breakpoint on PRVM_Breakpoint, or with prvm_breakpointdump; run with just progs name to clear breakpoint"),
(c"prvm_globalwatchpoint", PRVM_GlobalWatchpoint_f, c"marks a global as watchpoint (when this is executed, a stack trace is printed); to actually halt and investigate state, combine this with a gdb breakpoint on PRVM_Breakpoint, or with prvm_breakpointdump; run with just progs name to clear watchpoint"),
(c"prvm_edictwatchpoint", PRVM_EdictWatchpoint_f, c"marks an entity field as watchpoint (when this is executed, a stack trace is printed); to actually halt and investigate state, combine this with a gdb breakpoint on PRVM_Breakpoint, or with prvm_breakpointdump; run with just progs name to clear watchpoint"),
];

/// Adds all commands and settings.
pub(super) fn register() {
    // SAFETY: the texts and functions stay where they are.
    unsafe {
        for (name, function, description) in COMMANDS {
            Cmd_AddCommand(BOTH, name.as_ptr(), function, description.as_ptr());
        }
    }
    let settings: [&'static OwnSetting; 20] = [
        &prvm_language,
        &prvm_traceqc,
        &prvm_statementprofiling,
        &prvm_timeprofiling,
        &prvm_coverage,
        &prvm_backtraceforwarnings,
        &prvm_leaktest,
        &prvm_leaktest_follow_targetname,
        &prvm_leaktest_ignore_classnames,
        &prvm_errordump,
        &prvm_breakpointdump,
        &prvm_reuseedicts_startuptime,
        &prvm_reuseedicts_neverinsameframe,
        &prvm_garbagecollection_enable,
        &prvm_garbagecollection_notify,
        &prvm_garbagecollection_scan_limit,
        &prvm_garbagecollection_strings,
        &prvm_stringdebug,
        &sv_entfields_noescapes,
        &prvm_gameplayfix_div0is0,
    ];
    for setting in settings {
        setting.register();
    }
}
