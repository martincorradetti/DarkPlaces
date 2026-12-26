//! Replaces the functions of `prvm_edict.c` that load a QuakeC program and forget it again, that
//! make space for its entities, and that look for what it doesn't use anymore; declared in
//! `progsvm.h`. Also has the settings of the virtual machine, and its commands.
//!
//! What is in the files is described in `dp-script`.

#![cfg_attr(feature = "oracle", allow(non_snake_case))]

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_ushort, c_void};
use core::mem::MaybeUninit;
use core::ptr;

use dp_physics::whole;
use dp_script::lines::Lines;
use dp_script::program::{
    self as script, Definition, File, Function as ScriptFunction, Invalid, Missing, Oddity,
    Sections, Statement as ScriptStatement, Width, instruction, kind,
};
use dp_script::translation::{self, Translations};
use dp_text::setting;

use super::entities::{
    PRVM_ED_FindFieldOffset, PRVM_ED_FindFunctionOffset, PRVM_ED_FindGlobalOffset,
    PRVM_UpdateBreakpoints,
};
use super::strings::PRVM_SetEngineString;
use crate::engine::{self, Setting};
use crate::file::Contents;
use crate::program::{
    ExpandableArray, Function, PRVM_GetString, Private, Program, Statement, client_program,
    server_program,
};
use crate::raw;

mod cleanup;
mod settings;

pub use cleanup::{PRVM_GarbageCollection, PRVM_LeakTest};
pub use settings::*;

/// `CF_PRIVATE`: programs can't read the setting.
const PRIVATE: c_uint = 1 << 11;
/// `PRVM_CSQC_SIMPLE`: the client's program only draws things on top of the screen.
const SIMPLE: c_uint = 2;

/// What a function returns has three numbers, also if there is only one variable left for it.
const SPARE: usize = 2;
/// How many entities are added when there are too few.
const MORE_ENTITIES: c_int = 256;
/// How many lists of texts are allocated at once.
const TEXT_LISTS: c_int = 64;

/// `prvm_required_field_t`: a field or global variable that the engine uses.
#[repr(C)]
#[derive(Debug)]
pub struct Required {
    /// `etype_t`
    pub kind: c_int,
    /// Its name.
    pub name: *const c_char,
}

/// A variable for C.
#[repr(transparent)]
#[derive(Debug)]
pub struct Shared<T>(UnsafeCell<T>);

// SAFETY: only the main thread, or the thread of the server while the main one waits, uses these.
unsafe impl<T> Sync for Shared<T> {}

/// All programs. Nothing is invalid in cleared memory, except for the functions, which C sets
/// before it uses them.
#[unsafe(no_mangle)]
pub static prvm_prog_list: Shared<MaybeUninit<[Program; 3]>> =
    Shared(UnsafeCell::new(MaybeUninit::zeroed()));
/// How many numbers a variable of each type has.
#[unsafe(no_mangle)]
pub static prvm_type_size: Shared<[c_int; 8]> = Shared(UnsafeCell::new([
    1,
    1,
    1,
    3,
    1,
    1,
    1,
    (size_of::<usize>() / 4) as c_int,
]));
/// Where C reads and writes a variable that doesn't exist.
#[unsafe(no_mangle)]
pub static prvm_badvalue: Shared<[f32; 3]> = Shared(UnsafeCell::new([0.0; 3]));
/// Whether a program that runs for too long is stopped.
#[unsafe(no_mangle)]
pub static prvm_runawaycheck: Shared<bool> = Shared(UnsafeCell::new(true));

/// `loaderview_t` in `rust/bridge_common.c`: what the engine knows about a program.
#[repr(C)]
struct View {
    time: f64,
    /// How long the last frame of the server or client was.
    frame_time: f64,
    /// All settings, and which kinds the program can use. Null for a program without a console.
    settings: *mut Settings,
    visible: c_uint,
    /// What programs for the menu can use, or null if there is no menu.
    menu_extensions: *const *const c_char,
}

/// The start of `cvar_state_t`.
#[repr(C)]
struct Settings {
    first: *mut Setting,
}

/// Called when a program is loaded, to check that it has all functions.
type Check = unsafe extern "C" fn(*mut Program, *const c_char);

unsafe extern "C" {
    static mut csqc_progname: Setting;
    static mut vm_sv_extensions: [*const c_char; 1];

    fn Bridge_Loader(program: *mut Program) -> View;

    fn Host_LockSession();
    fn Crypto_LoadKeys();
    fn Sys_DirtyTime() -> f64;
    fn CRC_Block(data: *const u8, size: usize) -> c_ushort;
    fn _Mem_FreePool(pool: *mut *mut c_void, file: *const c_char, line: c_int);
    fn Mem_ExpandableArray_NewArray(
        array: *mut ExpandableArray,
        pool: *mut c_void,
        size: usize,
        count: c_int,
    );
    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
    fn FS_StripExtension(path: *const c_char, stem: *mut c_char, size: usize);
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    fn FS_Printf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    fn FS_Close(file: *mut c_void) -> c_int;
    fn Cvar_FindVar(settings: *mut c_void, name: *const c_char, flags: c_uint) -> *mut Setting;
    fn Cvar_Get(
        settings: *mut c_void,
        name: *const c_char,
        value: *const c_char,
        flags: c_uint,
        description: *const c_char,
    ) -> *mut Setting;

    fn PRVM_Init_Exec(program: *mut Program);
}

/// Makes a list of names.
macro_rules! names {
    ($($name:ident)*) => {
        [$(
            // SAFETY: names have no zeros, except for the one at the end.
            unsafe { CStr::from_bytes_with_nul_unchecked(concat!(stringify!($name), "\0").as_bytes()) },
        )*]
    };
}

/// The fields that the engine knows, in the order of `prvm_offsets.h`.
static FIELDS: [&CStr; 195] = names! { SendEntity SendFlags Version absmax absmin aiment alpha ammo_cells ammo_cells1 ammo_lava_nails ammo_multi_rockets ammo_nails ammo_nails1 ammo_plasma ammo_rockets ammo_rockets1 ammo_shells ammo_shells1 angles armortype armorvalue avelocity blocked bouncefactor bouncestop button0 button1 button2 button3 button4 button5 button6 button7 button8 button9 button10 button11 button12 button13 button14 button15 button16 buttonchat buttonuse camera_transform chain classname clientcamera clientcolors clientstatus clipgroup color colormap colormod contentstransition crypto_encryptmethod crypto_idfp crypto_idfp_signed crypto_keyfp crypto_mykeyfp crypto_signmethod currentammo cursor_active cursor_screen cursor_trace_endpos cursor_trace_ent cursor_trace_start customizeentityforclient deadflag disableclientprediction discardabledemo dmg_inflictor dmg_save dmg_take dphitcontentsmask drawmask drawonlytoclient effects enemy entnum exteriormodeltoclient fixangle flags frags frame frame1time frame2 frame2time frame3 frame3time frame4 frame4time fullbright glow_color glow_size glow_trail glowmod goalentity gravity groundentity health ideal_yaw idealpitch impulse items items2 geomtype jointtype forcetype lerpfrac lerpfrac3 lerpfrac4 light_lev ltime mass massofs friction maxcontacts erp max_health maxs message mins model modelflags modelindex movedir movement movetype movetypesteplandevent netaddress netname nextthink nodrawtoclient noise noise1 noise2 noise3 oldorigin origin owner pflags ping ping_movementloss ping_packetloss pitch_speed playermodel playerskin pmodel pmove_flags predraw punchangle punchvector renderamt renderflags scale modelscale_vec sendcomplexanimation shadertime size skeletonindex skin solid sounds spawnflags style tag_entity tag_index takedamage target targetname team teleport_time think touch traileffectnum use userwavefunc_param0 userwavefunc_param1 userwavefunc_param2 userwavefunc_param3 v_angle velocity modellight_ambient modellight_diffuse modellight_dir view_ofs viewmodelforclient viewzoom waterlevel watertype weapon weaponframe weaponmodel yaw_speed };

/// The global variables, in the same way.
static GLOBALS: [&CStr; 138] = names! { SV_InitCmd clientcommandframe cltime coop deathmatch dmg_origin dmg_save dmg_take drawfont drawfontscale force_retouch found_secrets frametime gettaginfo_forward gettaginfo_name gettaginfo_offset gettaginfo_parent gettaginfo_right gettaginfo_up getlight_ambient getlight_diffuse getlight_dir input_angles input_buttons input_movevalues input_timelength intermission intermission_running killed_monsters mapname maxclients movevar_accelerate movevar_airaccelerate movevar_entgravity movevar_friction movevar_gravity movevar_maxspeed movevar_spectatormaxspeed movevar_stopspeed movevar_wateraccelerate movevar_waterfriction msg_entity other parm1 parm2 parm3 parm4 parm5 parm6 parm7 parm8 parm9 parm10 parm11 parm12 parm13 parm14 parm15 parm16 particle_airfriction particle_alpha particle_alphafade particle_angle particle_blendmode particle_bounce particle_color1 particle_color2 particle_delaycollision particle_delayspawn particle_gravity particle_liquidfriction particle_orientation particle_originjitter particle_qualityreduction particle_size particle_sizeincrease particle_spin particle_stainalpha particle_staincolor1 particle_staincolor2 particle_stainsize particle_staintex particle_stretch particle_tex particle_time particle_type particle_velocityjitter particles_alphamax particles_alphamin particles_fade particles_colormax particles_colormin player_localentnum player_localnum pmove_inwater pmove_maxs pmove_mins pmove_onground pmove_waterjumptime pmove_jump_held pmove_org pmove_vel require_spawnfunc_prefix sb_showscores self servercommandframe serverdeltatime serverflags serverprevtime servertime teamplay time total_monsters total_secrets trace_allsolid trace_dphitcontents trace_dphitq3surfaceflags trace_dphittexturename trace_dpstartcontents trace_endpos trace_ent trace_fraction trace_inopen trace_inwater trace_networkentity trace_plane_dist trace_plane_normal trace_startsolid transparent_offset v_forward v_right v_up view_angles view_punchangle view_punchvector world worldstatus sound_starttime };

/// The functions, in the same way.
static FUNCTIONS: [&CStr; 47] = names! { CSQC_ConsoleCommand CSQC_Ent_Remove CSQC_Ent_Spawn CSQC_Ent_Update CSQC_Event CSQC_Event_Sound CSQC_Init CSQC_InputEvent CSQC_Parse_CenterPrint CSQC_Parse_Print CSQC_Parse_StuffCmd CSQC_Parse_TempEntity CSQC_Shutdown CSQC_UpdateView CSQC_DrawHud CSQC_DrawScores ClientConnect ClientDisconnect ClientKill ConsoleCmd EndFrame GameCommand PlayerPostThink PlayerPreThink PutClientInServer RestoreGame SV_ChangeTeam SV_OnEntityNoSpawnFunction SV_OnEntityPostSpawnFunction SV_OnEntityPreSpawnFunction SV_ParseClientCommand SV_PausedTic SV_PlayerPhysics SV_Shutdown SetChangeParms SetNewParms StartFrame URI_Get_Callback m_draw m_init m_keydown m_keyup m_newmap m_gethostcachecategory m_shutdown m_toggle main };

/// Stops the program with a message, and leaves with `longjmp`.
macro_rules! stop {
    ($program:expr, $format:expr $(, $argument:expr)*) => {
        ((*$program).error)($format.as_ptr() $(, $argument)*)
    };
}

/// The name of the function in messages, as C has it.
const LOAD: *const c_char = c"PRVM_Prog_Load".as_ptr();

/// Allocates cleared memory for a program.
///
/// # Safety
///
/// The program must have its memory pool.
unsafe fn allocate<T>(program: *mut Program, count: usize, line: u32) -> *mut T {
    let size = count * size_of::<T>();
    // SAFETY: the caller guarantees this.
    unsafe { engine::allocate((*program).pool, size, c"prvm_edict/loader.rs", line).cast() }
}

/// Tells all entities where their fields are, and what the engine knows about them.
///
/// # Safety
///
/// `program` must have space for `max_entities` entities.
unsafe fn connect_entities(program: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let private_size = (*program).entity_private_size as usize;
        let private = (*program).entity_private.cast::<u8>();
        for number in 0..(*program).max_entities as usize {
            let entity = (*program).entities.add(number);
            (*entity).private = private.add(number * private_size).cast::<Private>();
            let fields = number * (*program).entity_size as usize;
            (*entity).fields = (*program).entity_fields.add(fields);
        }
    }
}

/// Allocates the entities.
///
/// # Safety
///
/// The program must be loaded except for this, and its limit be enough for the entities that are
/// always in use.
unsafe fn allocate_entities(program: *mut Program) {
    /// The size of `prvm_edict_private_t`, the start of [`Private`].
    const LEAST: c_int = (2 * size_of::<usize>()) as c_int;
    // SAFETY: the caller guarantees this.
    unsafe {
        let least = 1 + (*program).reserved_entities;
        let limit = (*program).entity_limit;
        (*program).max_entities = (*program).max_entities.min(limit).max(least);
        let most = (*program).max_entities;
        (*program).entity_count = (*program).entity_count.min(most).max(least);
        (*program).entity_private_size = (*program).entity_private_size.max(LEAST);
        (*program).entity_area = (*program).entity_size * most;

        let private_size = most as usize * (*program).entity_private_size as usize;
        (*program).entities = allocate(program, limit as usize, line!());
        (*program).entity_private = allocate::<u8>(program, private_size, line!()).cast();
        (*program).entity_fields = allocate(program, (*program).entity_area as usize, line!());
        connect_entities(program);
    }
}

/// Makes space for more entities, unless there are as many as there can be. All of them move.
///
/// # Safety
///
/// `prog` must be loaded.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_MEM_IncreaseEdicts(prog: *mut Program) {
    const FILE: &CStr = c"prvm_edict/loader.rs";
    // SAFETY: the caller guarantees this.
    unsafe {
        if (*prog).max_entities >= (*prog).entity_limit {
            return;
        }
        if let Some(prepare) = (*prog).before_growth {
            prepare(prog);
        }
        (*prog).max_entities = ((*prog).max_entities + MORE_ENTITIES).min((*prog).entity_limit);
        (*prog).entity_area = (*prog).entity_size * (*prog).max_entities;

        let size = (*prog).entity_area as usize * size_of::<f32>();
        let fields = (*prog).entity_fields.cast();
        let fields = engine::reallocate((*prog).pool, fields, size, FILE, line!());
        (*prog).entity_fields = fields.cast();
        let size = (*prog).max_entities as usize * (*prog).entity_private_size as usize;
        let private = (*prog).entity_private;
        (*prog).entity_private = engine::reallocate((*prog).pool, private, size, FILE, line!());
        connect_entities(prog);
        if let Some(finish) = (*prog).after_growth {
            finish(prog);
        }
    }
}

/// Stops the program because of an entity that doesn't exist. Doesn't return.
///
/// # Safety
///
/// `prog` must be a program, and `filename` a string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_EDICT_NUM_ERROR(
    prog: *mut Program,
    n: c_uint,
    filename: *const c_char,
    fileline: c_int,
) -> c_uint {
    // SAFETY: the caller guarantees this, and the format fits the values.
    unsafe {
        stop!(
            prog,
            c"PRVM_EDICT_NUM: %s: bad number %i (called at %s:%i)",
            (*prog).name,
            n,
            filename,
            fileline
        )
    }
}

/// Forgets a program with everything that belongs to it.
///
/// # Safety
///
/// `prog` must be a program, or cleared memory.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_Prog_Reset(prog: *mut Program) {
    const FILE: &CStr = c"prvm_edict/loader.rs";
    // SAFETY: the caller guarantees this. The translations belong to the pool.
    unsafe {
        if (*prog).loaded {
            if (*prog).temporary_strings.size != 0 {
                engine::free((*prog).temporary_strings.data.cast(), FILE, line!());
            }
            (*prog).temporary_strings.size = 0;
            PRVM_LeakTest(prog);
            if let Some(stop) = (*prog).stop {
                stop(prog);
            }
            _Mem_FreePool(&raw mut (*prog).pool, FILE.as_ptr(), line!() as c_int);
        }
        prog.write_bytes(0, 1);
        (*prog).break_statement = -1;
    }
}

/// Prepares a program that is about to be loaded.
///
/// # Safety
///
/// As for [`PRVM_Prog_Reset`], and `cmd` must be a command interpreter (`cmd_state_t`).
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_Prog_Init(prog: *mut Program, cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        PRVM_Prog_Reset(prog);
        (*prog).tests_leaks = settings::prvm_leaktest.integer() != 0;
        (*prog).console = cmd;
    }
}

/// Prints a list that ends with a null pointer.
///
/// # Safety
///
/// `names` must be such a list.
unsafe fn print_extensions(title: &CStr, mut names: *const *const c_char) {
    // SAFETY: the caller guarantees this.
    unsafe {
        engine::Con_DPrintf(title.as_ptr());
        while !(*names).is_null() {
            engine::Con_DPrintf(c" %s".as_ptr(), *names);
            names = names.add(1);
        }
        engine::Con_DPrintf(c"\n".as_ptr());
    }
}

/// Adds the commands and settings when the engine starts.
///
/// # Safety
///
/// Only once, and before any program is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Init() {
    settings::register();
    // SAFETY: nothing uses the variable now. The engine has the lists.
    unsafe {
        *prvm_runawaycheck.0.get() = engine::Sys_CheckParm(c"-norunaway".as_ptr()) == 0;
        let title = c"\nQuakeC extensions for server and client:";
        print_extensions(title, (&raw const vm_sv_extensions).cast());
        let menu = Bridge_Loader(server_program()).menu_extensions;
        if !menu.is_null() {
            print_extensions(c"\nQuakeC extensions for menu:", menu);
        }
    }
}

/// Reads the version of a file, and returns how its numbers are saved. Leaves with `longjmp` if
/// the engine can't use it.
///
/// # Safety
///
/// `program` must be a program, and `name` the name of the file.
unsafe fn read_version(program: *mut Program, name: *const c_char, file: &File<'_>) -> Width {
    let version = file.version();
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        if version == script::VERSION {
            return Width::Short;
        }
        if version != script::EXTENDED {
            stop!(
                program,
                c"%s: %s has wrong version number (%i should be %i)",
                (*program).name,
                name,
                version,
                script::VERSION
            );
        }
        let Some(width) = file.width() else {
            stop!(
                program,
                c"%s: %s targets unknown engine",
                (*program).name,
                name
            );
        };
        engine::Con_Printf(
            c"^3WARNING: %s: %s targets FTEQW, for which support is incomplete. Proceed at your own risk.\n".as_ptr(),
            (*program).name,
            name,
        );
        if file.is_unsupported() {
            stop!(
                program,
                c"%s: %s uses unsupported features.",
                (*program).name,
                name
            );
        }
        width
    }
}

/// Allocates space for everything in a file, and copies the texts.
///
/// # Safety
///
/// `program` must have its memory pool, but nothing else. The lists must have these lengths.
unsafe fn allocate_lists(
    program: *mut Program,
    strings: &[u8],
    more_globals: usize,
    more_fields: usize,
    more_values: usize,
) {
    // SAFETY: the caller guarantees this. The counts were checked.
    unsafe {
        let globals = (*program).global_definition_count as usize;
        let fields = (*program).field_definition_count as usize;
        let statements = (*program).statement_count as usize;
        // With a zero at the end.
        let missing = usize::from(strings.last().is_some_and(|&byte| byte != 0));
        (*program).strings = allocate(program, strings.len() + missing, line!());
        if !strings.is_empty() {
            let copy = (*program).strings.cast();
            ptr::copy_nonoverlapping(strings.as_ptr(), copy, strings.len());
        }
        (*program).strings_size = strings.len() as c_int;
        (*program).known_count = 0;
        (*program).known_capacity = 0;
        (*program).known_strings = ptr::null_mut();
        (*program).known_flags = ptr::null_mut();
        let lists = &raw mut (*program).string_buffers;
        Mem_ExpandableArray_NewArray(
            lists,
            (*program).pool,
            size_of::<crate::text_list::TextList>(),
            TEXT_LISTS,
        );

        let definitions = allocate::<Definition>(program, globals + more_globals, line!());
        (*program).global_definitions = definitions.cast();
        let values = (*program).global_count as usize + more_values + SPARE;
        (*program).globals = allocate(program, values, line!());
        let definitions = allocate::<Definition>(program, fields + more_fields, line!());
        (*program).field_definitions = definitions.cast();
        (*program).statements = allocate(program, statements, line!());
        (*program).statement_counts = allocate(program, statements, line!());
        (*program).explicit_profile = allocate(program, statements, line!());
        (*program).functions = allocate(program, (*program).function_count as usize, line!());
    }
}

/// Copies the functions.
///
/// # Safety
///
/// [`allocate_lists`] must have made space for them. Leaves with `longjmp` if one has a wrong
/// place.
unsafe fn copy_functions(program: *mut Program, functions: impl Iterator<Item = ScriptFunction>) {
    // SAFETY: the caller guarantees this.
    unsafe {
        for (number, function) in functions.enumerate() {
            let copy = (*program).functions.add(number);
            write_function(copy, &function);
            if function.first_statement >= (*program).statement_count {
                stop!(
                    program,
                    c"%s: out of bounds function statement (function %d) in %s",
                    LOAD,
                    number as c_int,
                    (*program).name
                );
            }
        }
    }
}

/// Sets what a file knows about a function. The rest stays 0.
///
/// # Safety
///
/// `function` must be valid.
unsafe fn write_function(function: *mut Function, from: &ScriptFunction) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*function).first_statement = from.first_statement;
        (*function).first_local = from.first_local;
        (*function).name = from.name;
        (*function).file = from.file;
        (*function).parameter_count = from.parameter_count;
        (*function).locals = from.locals;
        (*function).parameter_sizes = from.parameter_sizes;
    }
}

/// Copies the names of global variables or fields, and adds those that the engine needs. Returns
/// how many names there are, and how many numbers.
///
/// # Safety
///
/// `copy` must have space for all, and `required` contain valid names. There must be space for
/// `spare` more numbers.
unsafe fn copy_definitions(
    program: *mut Program,
    copy: *mut Definition,
    definitions: impl Iterator<Item = Definition>,
    required: &[Required],
    count: c_int,
    spare: usize,
) -> (c_int, c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let all = count as usize + space(required) + spare;
        let mut names = 0;
        for definition in definitions {
            copy.add(names).write(definition.fitting(all));
            names += 1;
        }
        let mut place = count as c_uint;
        for variable in required {
            let kind = variable.kind as c_uint;
            let name = PRVM_SetEngineString(program, variable.name);
            copy.add(names).write(Definition { kind, place, name });
            names += 1;
            place += script::size(kind) as c_uint;
        }
        (names as c_int, place as c_int)
    }
}

/// How many numbers these variables have.
fn space(required: &[Required]) -> usize {
    (required.iter())
        .map(|x| script::size(x.kind as c_uint))
        .sum()
}

/// Copies the statements and checks where they go to and what they use.
///
/// # Safety
///
/// Functions and global variables must be there already. Leaves with `longjmp` if something is
/// wrong.
unsafe fn copy_statements(
    program: *mut Program,
    file: *const c_char,
    statements: impl Iterator<Item = ScriptStatement>,
) {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        let count = (*program).statement_count;
        let globals = (*program).sizes_in_file[7];
        let functions = (*program).sizes_in_file[5];
        let name = (*program).name;
        let mut has_warned = false;
        let mut can_end = false;
        for (place, statement) in statements.enumerate() {
            let place = place as c_int;
            let first = statement.operands[0];
            if statement.operation == instruction::CALL0 && (0..globals).contains(&first) {
                let function = (*program)
                    .globals
                    .add(first as usize)
                    .cast::<c_int>()
                    .read();
                if (0..functions).contains(&function) {
                    let function = (*program).functions.add(function as usize);
                    // `coverage()`, a function of the engine.
                    (*program).explicit_count += c_int::from((*function).first_statement == -642);
                }
            }
            let (checked, oddity) = match statement.check(place, count, globals) {
                Ok(checked) => checked,
                Err(Invalid::Branch) => {
                    stop!(
                        program,
                        c"%s: out of bounds IF/IFNOT (statement %d) in %s",
                        LOAD,
                        place,
                        name
                    )
                }
                Err(Invalid::Goto) => {
                    stop!(
                        program,
                        c"%s: out of bounds GOTO (statement %d) in %s",
                        LOAD,
                        place,
                        name
                    )
                }
                Err(Invalid::Global) => {
                    stop!(
                        program,
                        c"%s: out of bounds global index (statement %d)",
                        LOAD,
                        place
                    )
                }
                Err(Invalid::GlobalOfFewer) => {
                    stop!(
                        program,
                        c"%s: out of bounds global index (statement %d) in %s",
                        LOAD,
                        place,
                        name
                    )
                }
            };
            match oddity {
                None => {}
                Some(Oddity::Unknown) => engine::Con_DPrintf(
                    c"%s: unknown opcode %d at statement %d in %s\n".as_ptr(),
                    LOAD,
                    statement.operation,
                    place,
                    name,
                ),
                Some(Oddity::Binary) => engine::Con_DPrintf(
                    c"%s: unexpected offset on binary opcode in %s\n".as_ptr(),
                    LOAD,
                    name,
                ),
                Some(Oddity::Unary) => engine::Con_DPrintf(
                    c"%s: unexpected offset on unary opcode in %s\n".as_ptr(),
                    LOAD,
                    name,
                ),
                Some(Oddity::Call) => engine::Con_DPrintf(
                    c"%s: unexpected offset on call opcode in %s. Hexen2 format is not supported\n"
                        .as_ptr(),
                    LOAD,
                    name,
                ),
            }
            (*program).statements.add(place as usize).write(Statement {
                op: checked.operation as c_uint,
                operands: checked.operands,
            });
            can_end = checked.ends();
            if statement.is_deprecated() && !has_warned {
                engine::Con_Printf(
                    c"^3WARNING: %s: %s uses deprecated OP_G* instructions, which are unlikely to be used correctly. Proceed at your own risk.\n".as_ptr(),
                    name,
                    file,
                );
                has_warned = true;
            }
        }
        if count < 1 {
            stop!(program, c"%s: empty program in %s", LOAD, name);
        }
        if !can_end {
            stop!(
                program,
                c"%s: program may fall off the edge (does not end with RETURN, GOTO or DONE) in %s",
                LOAD,
                name
            );
        }
    }
}

/// Copies numbers into memory that belongs to the program.
///
/// # Safety
///
/// The program must have its memory pool.
unsafe fn copy_numbers(
    program: *mut Program,
    count: usize,
    numbers: impl Iterator<Item = i32>,
) -> *mut c_int {
    // SAFETY: the caller guarantees this.
    unsafe {
        let copy = allocate::<c_int>(program, count, line!());
        for (place, number) in numbers.take(count).enumerate() {
            copy.add(place).write(number);
        }
        copy
    }
}

/// Loads the lines of the statements, if there is a file with them.
///
/// # Safety
///
/// Everything of the program itself must be loaded, and `name` be the name of its file.
unsafe fn load_lines(program: *mut Program, name: *const c_char) {
    // SAFETY: the caller guarantees this. The text always ends with a zero.
    unsafe {
        let mut path = [0; 512];
        FS_StripExtension(name, path.as_mut_ptr(), path.len());
        let (function, line) = (c"PRVM_LoadLNO".as_ptr(), line!());
        engine::dp__strlcat(
            path.as_mut_ptr(),
            c".lno".as_ptr(),
            path.len(),
            function,
            line,
        );
        let Some(file) = Contents::load(path.as_ptr()) else {
            return;
        };
        let counts = [3, 7, 4, 2].map(|place| (*program).sizes_in_file[place] as usize);
        let Some(lines) = Lines::new(file.bytes(), counts) else {
            return;
        };
        let count = counts[3];
        (*program).lines = copy_numbers(program, count, lines.lines());
        if let Some(columns) = lines.columns() {
            (*program).columns = copy_numbers(program, count, columns);
        }
    }
}

/// The name of a global variable.
///
/// # Safety
///
/// `program` must have its texts. They must stay where they are while this is in use.
unsafe fn name_of<'a>(program: *mut Program, definition: &Definition) -> &'a CStr {
    // SAFETY: the caller guarantees this.
    unsafe { CStr::from_ptr(PRVM_GetString(program, definition.name)) }
}

/// Translates the texts in global variables, or saves them for translators, if the user wants
/// this.
///
/// # Safety
///
/// Everything of the program itself must be loaded, and `name` be the name of its file.
unsafe fn translate(program: *mut Program, name: *const c_char) {
    // SAFETY: the caller guarantees this. The loader has checked the places, and the formats fit
    // the values.
    unsafe {
        let language = settings::prvm_language.string();
        if *language == 0 {
            return;
        }
        let name = if program == client_program() {
            csqc_progname.string
        } else {
            name
        };
        let count = (*program).global_definition_count as usize;
        let definitions = raw::slice((*program).global_definitions.cast::<Definition>(), count);
        let is_text = |x: &Definition| x.plain_kind() == kind::STRING;
        let begins =
            |x: &Definition, start: &[u8]| name_of(program, x).to_bytes().starts_with(start);
        // Programs of clients say which texts to translate, or none and then most are.
        let all = program == client_program()
            && !(definitions.iter()).any(|x| begins(x, b"dotranslate_") && is_text(x));
        let is_wanted = |x: &Definition| {
            let is_wanted = if all {
                !begins(x, b"notranslate_")
            } else {
                begins(x, b"dotranslate_")
            };
            is_wanted && is_text(x)
        };
        let place = |x: &Definition| (*program).globals.add(x.place as usize).cast::<c_int>();
        let mut path = [0; 1024];

        if CStr::from_ptr(language) == c"dump" {
            engine::dpsnprintf(path.as_mut_ptr(), path.len(), c"%s.pot".as_ptr(), name);
            let file = FS_OpenRealFile(path.as_ptr(), c"w".as_ptr(), false);
            engine::Con_Printf(c"Dumping to %s.pot\n".as_ptr(), name);
            if file.is_null() {
                return;
            }
            for definition in definitions.iter().filter(|x| is_wanted(x)) {
                let text = CStr::from_ptr(PRVM_GetString(program, *place(definition)));
                if !text.is_empty() {
                    let mut text = translation::escape(text.to_bytes());
                    text.push(0);
                    let format = c"msgid \"%s\"\nmsgstr \"\"\n\n".as_ptr();
                    FS_Printf(file, format, text.as_ptr());
                }
            }
            FS_Close(file);
            return;
        }

        // What the program has itself comes last, and so counts more.
        let mut translations = Translations::default();
        let mut read = |path: *const c_char| {
            if let Some(file) = Contents::load_quietly(path) {
                translations.read(file.bytes());
            }
        };
        engine::dpsnprintf(
            path.as_mut_ptr(),
            path.len(),
            c"common.%s.po".as_ptr(),
            language,
        );
        read(path.as_ptr());
        engine::dpsnprintf(
            path.as_mut_ptr(),
            path.len(),
            c"%s.%s.po".as_ptr(),
            name,
            language,
        );
        read(path.as_ptr());
        if translations.is_empty() {
            return;
        }
        // The same translation always has the same number.
        let mut copies = vec![ptr::null_mut::<c_char>(); translations.len()];
        for definition in definitions.iter().filter(|x| is_wanted(x)) {
            let place = place(definition);
            let text = CStr::from_ptr(PRVM_GetString(program, *place)).to_bytes();
            if text.is_empty() {
                continue;
            }
            let Some((number, text)) = translations.find(text) else {
                continue;
            };
            let copy = &mut copies[number];
            if copy.is_null() {
                *copy = allocate(program, text.len() + 1, line!());
                ptr::copy_nonoverlapping(text.as_ptr(), copy.cast(), text.len());
            }
            *place = PRVM_SetEngineString(program, *copy);
        }
    }
}

/// Writes a number as text, with as many digits as it needs. Returns how many these are.
///
/// # Safety
///
/// `text` must have space for `size` bytes, which have to be enough.
unsafe fn write_number(text: *mut c_char, size: usize, number: f32) -> c_int {
    // SAFETY: the caller guarantees this, and the format fits the values.
    unsafe {
        for digits in 7..=9 {
            engine::dpsnprintf(text, size, c"%.*g".as_ptr(), digits, f64::from(number));
            if engine::atof(text) as f32 == number {
                return digits;
            }
        }
        9
    }
}

/// The value of a global variable as text for a new setting, or `None` if it has another type.
///
/// # Safety
///
/// `value` must be the place of the variable. The text may be in `buffer`.
unsafe fn describe(
    program: *mut Program,
    kind: u32,
    value: *const f32,
    buffer: &mut [c_char; 128],
) -> Option<*const c_char> {
    let (text, size) = (buffer.as_mut_ptr(), buffer.len());
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        match kind {
            kind::FLOAT => {
                let number = *value;
                if whole(number) as f32 == number {
                    engine::dpsnprintf(text, size, c"%i".as_ptr(), whole(number));
                } else {
                    write_number(text, size, number);
                }
            }
            kind::VECTOR => {
                let [x, y, z] = *value.cast::<[f32; 3]>();
                let digits = [x, y, z].map(|x| write_number(text, size, x));
                engine::dpsnprintf(
                    text,
                    size,
                    c"%.*g %.*g %.*g".as_ptr(),
                    digits[0],
                    f64::from(x),
                    digits[1],
                    f64::from(y),
                    digits[2],
                    f64::from(z),
                );
            }
            kind::STRING => return Some(PRVM_GetString(program, *value.cast())),
            _ => return None,
        }
    }
    Some(text)
}

/// Gives a global variable the value of its setting. Returns the number of the text if it has
/// one, or an error if it has another type.
///
/// # Safety
///
/// `value` must be the place of the variable, and `setting` a setting.
unsafe fn read_setting(
    program: *mut Program,
    kind: u32,
    value: *mut f32,
    setting: *mut Setting,
) -> Result<Option<c_int>, ()> {
    // SAFETY: the caller guarantees this.
    unsafe {
        match kind {
            kind::FLOAT => *value = (*setting).value,
            kind::VECTOR => {
                let text = (*setting).string;
                let mut vector = [0.0; 3];
                for (x, start) in vector.iter_mut().zip(setting::words(raw::text(text))) {
                    *x = engine::atof(text.add(start)) as f32;
                }
                value.cast::<[f32; 3]>().write(vector);
            }
            kind::STRING => {
                let text = PRVM_SetEngineString(program, (*setting).string);
                value.cast::<c_int>().write(text);
                return Ok(Some(text));
            }
            _ => return Err(()),
        }
    }
    Ok(None)
}

/// Connects global variables whose names begin with `autocvar_` with the settings of the same
/// name. If there is none, this makes one with the value of the variable.
///
/// # Safety
///
/// Everything of the program itself must be loaded. Leaves with `longjmp` if a setting can't be
/// made.
unsafe fn connect_settings(program: *mut Program) {
    // SAFETY: the caller guarantees this. The loader has checked the places, and the formats fit
    // the values.
    unsafe {
        let View {
            settings, visible, ..
        } = Bridge_Loader(program);
        let index = program.offset_from(server_program()) as usize;
        let mut setting = (*settings).first;
        while !setting.is_null() {
            (*setting).definitions[index] = -1;
            setting = (*setting).next;
        }

        let count = (*program).global_definition_count;
        let definition = |place: c_int| {
            *(*program)
                .global_definitions
                .cast::<Definition>()
                .add(place as usize)
        };
        let mut buffer = [0; 128];
        let mut next = 0;
        while next < count {
            let mut place = next;
            next += 1;
            let name = name_of(program, &definition(place));
            let Some(short) = name.to_bytes().strip_prefix(b"autocvar_") else {
                continue;
            };
            // Parts of vectors.
            if let [.., b'_', b'x' | b'y' | b'z'] = name.to_bytes() {
                continue;
            }
            let short = short.as_ptr().cast::<c_char>();
            let kind = definition(place).plain_kind();
            let value = (*program).globals.add(definition(place).place as usize);
            let invalid = c"%s: invalid type of autocvar global %s in %s\n";
            let mut setting = Cvar_FindVar(settings.cast(), short, visible);
            if setting.is_null() {
                engine::Con_DPrintf(
                    c"%s: no cvar for autocvar global %s in %s, creating...\n".as_ptr(),
                    LOAD,
                    name.as_ptr(),
                    (*program).name,
                );
                let Some(text) = describe(program, kind, value, &mut buffer) else {
                    engine::Con_Printf(invalid.as_ptr(), LOAD, name.as_ptr(), (*program).name);
                    continue;
                };
                if kind == kind::VECTOR && count > 3 {
                    // As in C, this goes on after the fourth variable.
                    place = 3;
                    next = 4;
                }
                setting = Cvar_Get(settings.cast(), short, text, visible, ptr::null());
                if setting.is_null() {
                    stop!(
                        program,
                        c"%s: could not create cvar for autocvar global %s in %s",
                        LOAD,
                        name.as_ptr(),
                        (*program).name
                    );
                }
                if definition(place).plain_kind() == kind::STRING {
                    let text = PRVM_SetEngineString(program, (*setting).string);
                    value.cast::<c_int>().write(text);
                    (*setting).texts[index] = text;
                }
            } else if (*setting).flags & PRIVATE == 0 {
                match read_setting(program, kind, value, setting) {
                    Ok(None) => {}
                    Ok(Some(text)) => (*setting).texts[index] = text,
                    Err(()) => {
                        engine::Con_Printf(invalid.as_ptr(), LOAD, name.as_ptr(), (*program).name);
                        continue;
                    }
                }
            } else {
                engine::Con_Printf(
                    c"%s: private cvar for autocvar global %s in %s\n".as_ptr(),
                    LOAD,
                    name.as_ptr(),
                    (*program).name,
                );
                continue;
            }
            (*setting).definitions[index] = place;
        }
    }
}

/// Finds everything that the engine knows by its name.
///
/// # Safety
///
/// Everything of the program itself must be loaded.
unsafe fn find_known(program: *mut Program) {
    // SAFETY: the caller guarantees this. The lists in the program have the same lengths.
    unsafe {
        for (place, name) in FIELDS.iter().enumerate() {
            (*program).fields[place] = PRVM_ED_FindFieldOffset(program, name.as_ptr());
        }
        for (place, name) in GLOBALS.iter().enumerate() {
            (*program).global_places[place] = PRVM_ED_FindGlobalOffset(program, name.as_ptr());
        }
        for (place, name) in FUNCTIONS.iter().enumerate() {
            let function = PRVM_ED_FindFunctionOffset(program, name.as_ptr());
            (*program).function_places[place] = function as c_int;
        }
    }
}

/// The message if not even the entities that are always in use fit into memory.
const TOO_LARGE: &CStr = c"%s: too many fields for the entities in %s";

/// Lowers the limit for entities, so that the numbers of all of them can be counted.
///
/// # Safety
///
/// `program` must have its names. Leaves with `longjmp` if there is no space for the entities that
/// are always in use.
unsafe fn limit_entities(program: *mut Program) {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        let space = (1 << 31) - i64::from((*program).global_count.max(1));
        let limit = space / i64::from((*program).entity_size);
        if i64::from((*program).entity_limit) > limit {
            engine::Con_Printf(
                c"%s: reducing maximum entity count to %d to avoid address overflow in %s\n"
                    .as_ptr(),
                LOAD,
                limit as c_int,
                (*program).name,
            );
            (*program).entity_limit = limit as c_int;
        }
        if (*program).entity_limit <= (*program).reserved_entities {
            stop!(program, TOO_LARGE, LOAD, (*program).name);
        }
    }
}

/// Loads a program, either from a file or from `data`, and adds the fields and global variables
/// that the engine needs.
///
/// # Safety
///
/// `prog` must be prepared with [`PRVM_Prog_Init`], a memory pool and its functions. `data` must be
/// null or have `size` bytes, and the lists the lengths given with them. If the engine can't use the
/// program, this leaves with `longjmp`.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_Prog_Load(
    prog: *mut Program,
    filename: *const c_char,
    data: *mut u8,
    mut size: i64,
    check: Check,
    numrequiredfields: c_int,
    required_field: *const Required,
    numrequiredglobals: c_int,
    required_global: *const Required,
) {
    // SAFETY: the caller guarantees this. Nothing here has a destructor when something can leave
    // with `longjmp`, and the formats fit the values.
    unsafe {
        let name = (*prog).name;
        if (*prog).loaded {
            stop!(
                prog,
                c"%s: there is already a %s program loaded!",
                LOAD,
                name
            );
        }
        // All programs can use the name of the session and the keys.
        Host_LockSession();
        Crypto_LoadKeys();

        let contents = if data.is_null() {
            FS_LoadFile(filename, (*prog).pool, false, &mut size)
        } else {
            data
        };
        let bytes = raw::slice(contents, usize::try_from(size).unwrap_or(0));
        let Some(file) = File::new(bytes) else {
            stop!(
                prog,
                c"%s: couldn't load \"%s\" for %s",
                LOAD,
                filename,
                name
            );
        };
        (*prog).profile_time = Sys_DirtyTime();
        (*prog).load_time = Bridge_Loader(prog).time;
        let required_fields = raw::slice(required_field, numrequiredfields.max(0) as usize);
        let required_globals = raw::slice(required_global, numrequiredglobals.max(0) as usize);
        (*prog).crc = CRC_Block(bytes.as_ptr(), bytes.len());
        let (version, checksum) = (file.version(), file.checksum());
        (*prog).sizes_in_file = [version, checksum, 0, 0, 0, 0, 0, 0, 0];
        let width = read_version(prog, filename, &file);

        let counts = file.counts();
        let [
            statements,
            globals,
            fields,
            functions,
            strings,
            values,
            entity_size,
        ] = counts;
        (*prog).sizes_in_file = [
            version,
            checksum,
            statements,
            globals,
            fields,
            functions,
            strings,
            values,
            entity_size,
        ];
        (*prog).statement_count = statements;
        (*prog).global_definition_count = globals;
        (*prog).field_definition_count = fields;
        (*prog).function_count = functions;
        (*prog).string_count = strings;
        (*prog).global_count = values;
        (*prog).entity_size = entity_size;
        let sections: Sections<'_> = match file.sections(width) {
            Ok(sections) => sections,
            Err(Missing::Strings) => {
                stop!(prog, c"%s: %s strings go past end of file", name, filename)
            }
            Err(Missing::Other) => {
                stop!(
                    prog,
                    c"%s: %s has parts that go past end of file",
                    name,
                    filename
                )
            }
        };
        let entity_space = i32::try_from(space(required_fields)).ok();
        if entity_space
            .and_then(|x| x.checked_add(entity_size))
            .is_none()
        {
            stop!(prog, TOO_LARGE, LOAD, name);
        }
        allocate_lists(
            prog,
            sections.strings,
            required_globals.len(),
            required_fields.len(),
            space(required_globals),
        );
        copy_functions(prog, sections.functions());

        let copy = (*prog).global_definitions.cast();
        ((*prog).global_definition_count, (*prog).global_count) = copy_definitions(
            prog,
            copy,
            sections.globals(),
            required_globals,
            values,
            SPARE,
        );
        if sections.fields().any(|x| x.kind & kind::SAVED != 0) {
            let format = c"%s: prog->fielddefs[i].type & DEF_SAVEGLOBAL in %s";
            ((*prog).error)(format.as_ptr(), LOAD, name);
        }
        let copy = (*prog).field_definitions.cast();
        ((*prog).field_definition_count, (*prog).entity_size) = copy_definitions(
            prog,
            copy,
            sections.fields(),
            required_fields,
            entity_size,
            0,
        );
        // Definitions that don't fit are at the start.
        (*prog).entity_size = (*prog).entity_size.max(1);

        for (place, value) in sections.values().enumerate() {
            (*prog).globals.cast::<c_int>().add(place).write(value);
        }
        copy_statements(prog, filename, sections.statements());
        if data.is_null() {
            engine::free(contents.cast(), c"prvm_edict/loader.rs", line!());
        }

        (*prog).flag = 0;
        check(prog, filename);
        load_lines(prog, filename);
        PRVM_Init_Exec(prog);
        translate(prog, filename);
        connect_settings(prog);
        (*prog).loaded = true;
        PRVM_UpdateBreakpoints(prog);
        find_known(prog);
        limit_entities(prog);
        if let Some(start) = (*prog).start {
            start(prog);
        }
        allocate_entities(prog);

        let kind = match (*prog).flag & SIMPLE {
            _ if prog != client_program() => c"",
            0 => c" EXT_CSQC",
            _ => c" CSQC_SIMPLE",
        };
        engine::Con_Printf(
            c"%s: program loaded (crc %i, size %iK)%s\n".as_ptr(),
            name,
            c_int::from((*prog).crc),
            (size / 1024) as c_int,
            kind.as_ptr(),
        );
        // Later events can change it.
        (*prog).ready_time = Bridge_Loader(prog).time;
    }
}
