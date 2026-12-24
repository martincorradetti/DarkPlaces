//! Replaces `csprogs.c`; declared in `csprogs.h`.
//!
//! The QuakeC program of the client: how it is loaded, what it gets to know from the
//! client, and what the client does with its entities.
//!
//! The program can stop with an error, which leaves with `longjmp`, and so can some
//! functions of the engine. So nothing here has a destructor or borrows anything of the
//! engine while they run. The program can also change most of what the client has.
//!
//! The physics engine ODE isn't supported. With it, the makefile uses the C file.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_ulong, c_void};
use core::ptr::{self, null, null_mut};

use dp_geometry::portals::Bounds;
use dp_math::angles;
use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_net::download::{COMMAND, DATA, HEADER, Part};
use dp_net::entity::FrameBlend;
use dp_net::message::Protocol;
use dp_physics::whole;
use dp_render::appearance::{Appearance, factor, request, tint};

use crate::client;
use crate::drawn::{Decals, Drawn};
use crate::engine::{
    self, Con_DPrint, Con_DPrintf, Con_Printf, Host_Error, MAX_INPUTLINE, Setting,
};
use crate::file::tempmempool;
use crate::message::Message;
use crate::model::Model;
use crate::program::{
    ARGUMENT, Builtin, Entity, Field, FramePart, Function, Global, Known, Program, RETURN,
    client_program,
};

/// `MAX_EDICTS`: how many entities the server can have, and the client's program.
const MAX_ENTITIES: c_int = 32768;
/// `MAX_SOUNDS`
const MAX_SOUNDS: usize = 4096;
/// `MAX_QPATH`: space for a name.
const NAME: usize = 128;
/// How much a line of text can have.
const LINE: usize = MAX_INPUTLINE as usize;
/// `NET_MAXMESSAGE`: the largest message.
const MESSAGE: usize = 65536;

/// `GAME_`: how players play together.
const GAME_COOP: c_int = 0;
const GAME_DEATHMATCH: c_int = 1;

/// `key_game` and `key_menu`: what keys are for.
const KEYS_FOR_GAME: c_int = 0;
const KEYS_FOR_MENU: c_int = 2;

/// `PRVM_OP_STATE` and `PRVM_CSQC_SIMPLE`, which are bits of [`Program::flag`]: whether the
/// program can use the instruction for animations, and whether it only draws on the screen.
const HAS_STATES: u32 = 1;
const IS_SIMPLE: u32 = 2;

/// `SOLID_BSP`: solid with the shape of its model.
const SOLID_MODEL: f32 = 4.0;

/// `CF_READONLY`: the user can't change a setting.
const READ_ONLY: u32 = 1 << 6;
/// `src_local`: a command that doesn't come from another computer.
const FROM_HERE: c_int = 1;

/// `sharedclient_t` in `rust/bridge_common.c`: what the client shares with its program.
#[repr(C)]
struct Shared {
    time: *const f64,
    /// The time of the computer.
    real_time: *const f64,
    /// For each entity of the server the number of the program's, or 0.
    numbers: *mut u16,
    /// Entities of the server: the player, the one from whose eyes the player sees, and the
    /// one that belongs to this client.
    player: *const c_int,
    viewer: *const c_int,
    own: *const c_int,
    max_clients: *const c_int,
    game_type: *const c_int,
    is_local: *const c_int,
    intermission: *const c_int,
    health: *const c_int,
    protocol: *const c_int,
    keys: *const c_int,
    shows_scores: *const bool,
    /// Whether the engine draws these.
    crosshair: *mut bool,
    status_bar: *mut bool,

    /// The last movement that the server knows about, and the next one.
    server_movement: *const u32,
    movement: *const u32,
    buttons: *const c_int,
    /// How far the player wants to go forward, to the side, and up.
    direction: *const Vec3,
    view_angles: *const Vec3,
    punch_angle: *const Vec3,
    punch_vector: *const Vec3,
    velocity: *const Vec3,
    on_ground: *const bool,
    in_water: *const bool,
    /// From where the program sees the world,
    origin: *mut Vec3,
    angles: *mut Vec3,
    /// and what the engine suggests.
    engine_origin: *const Vec3,
    engine_angles: *const Vec3,
    /// Entities of the server, `stride` bytes apart, with their place at `matrix`.
    entities: *const *const c_void,
    stride: usize,
    matrix: usize,

    /// How the program's entities are drawn.
    drawn: *const *mut Drawn,
    /// All that is drawn now.
    list: *const *mut *mut Drawn,
    count: *mut c_int,
    space: *const c_int,
    light_count: *mut c_int,
    /// Null, or the players' colors, `score_stride` bytes apart, starting at `score_colors`.
    scores: *const *const c_void,
    score_stride: usize,
    score_colors: usize,
    /// The size of the screen.
    width: *const c_int,
    height: *const c_int,
    /// `r_refdef_view_t`, and copies of it. All have `view_size` bytes.
    view: *mut u8,
    original_view: *mut u8,
    main_view: *mut u8,
    view_size: usize,

    /// The map: `world_t` and its size.
    world: *mut c_void,
    mins: *const Vec3,
    maxs: *const Vec3,
    map_name: *const c_char,
    map_title: *const c_char,
    map: *const *const Model,
    sounds: *const [c_char; NAME],

    /// The start of a line of text, and its length.
    text: *mut [u8; LINE],
    text_length: *mut usize,

    plays_demo: *const bool,
    records_demo: *const bool,
    /// The program from a demo, or null.
    program: *mut *mut u8,
    program_size: *mut i64,
    /// The program that was last written to a demo.
    recorded_size: *mut i64,
    recorded_crc: *mut c_int,
    private_size: usize,
}

/// `prvm_required_field_t`: a field or global variable that the engine uses.
#[repr(C)]
#[derive(Debug)]
pub struct Required {
    /// `etype_t`
    pub kind: c_int,
    /// Its name.
    pub name: *const c_char,
}

// SAFETY: nothing changes these.
unsafe impl Sync for Required {}

/// Makes a list of [`Required`] from the names for each type.
macro_rules! required {
    ($($kind:ident: $($name:ident)*;)*) => {
        &[$($(
            Required {
                kind: kind::$kind,
                name: concat!(stringify!($name), "\0").as_ptr().cast(),
            },
        )*)*]
    };
}

/// `etype_t`
#[allow(non_upper_case_globals, reason = "these are QuakeC's names")]
mod kind {
    use core::ffi::c_int;

    pub const string: c_int = 1;
    pub const float: c_int = 2;
    pub const vector: c_int = 3;
    pub const entity: c_int = 4;
    pub const function: c_int = 6;
}

/// The fields of entities that the engine uses, in the order of `prvm_offsets.h`.
pub static FIELDS: &[Required] = required! {
    entity: aiment chain enemy groundentity owner tag_entity;
    float: alpha bouncefactor bouncestop colormap clipgroup dphitcontentsmask drawmask
        effects entnum flags frame frame1time frame2 frame2time frame3 frame3time frame4
        frame4time gravity ideal_yaw idealpitch geomtype jointtype forcetype lerpfrac
        lerpfrac3 lerpfrac4 mass;
    vector: massofs;
    float: friction maxcontacts erp modelindex movetype nextthink pitch_speed pmove_flags
        renderflags scale;
    vector: modelscale_vec;
    float: shadertime skeletonindex skin solid tag_index userwavefunc_param0
        userwavefunc_param1 userwavefunc_param2 userwavefunc_param3 yaw_speed;
    function: blocked camera_transform predraw think touch use;
    string: classname message model netname;
    vector: absmax absmin angles avelocity colormod glowmod maxs mins movedir oldorigin
        origin size velocity modellight_ambient modellight_diffuse modellight_dir;
};

/// The global variables that the engine uses, in the order of `prvm_offsets.h`.
pub static GLOBALS: &[Required] = required! {
    entity: other self trace_ent world;
    float: clientcommandframe cltime coop deathmatch dmg_save dmg_take drawfont frametime
        gettaginfo_parent;
    vector: getlight_ambient getlight_diffuse getlight_dir;
    float: input_buttons input_timelength intermission maxclients movevar_accelerate
        movevar_airaccelerate movevar_entgravity movevar_friction movevar_gravity
        movevar_maxspeed movevar_spectatormaxspeed movevar_stopspeed movevar_wateraccelerate
        movevar_waterfriction particle_airfriction particle_alpha particle_alphafade
        particle_angle particle_blendmode particle_bounce particle_delaycollision
        particle_delayspawn particle_gravity particle_liquidfriction particle_orientation
        particle_originjitter particle_qualityreduction particle_size particle_sizeincrease
        particle_spin particle_stainalpha particle_stainsize particle_staintex
        particle_stretch particle_tex particle_time particle_type particle_velocityjitter
        particles_alphamax particles_alphamin particles_fade player_localentnum
        player_localnum require_spawnfunc_prefix sb_showscores servercommandframe
        serverdeltatime serverprevtime servertime time trace_allsolid trace_dphitcontents
        trace_dphitq3surfaceflags trace_dpstartcontents trace_fraction trace_inopen
        trace_inwater trace_networkentity trace_plane_dist trace_startsolid
        transparent_offset;
    string: gettaginfo_name mapname trace_dphittexturename;
    vector: dmg_origin drawfontscale gettaginfo_forward gettaginfo_offset gettaginfo_right
        gettaginfo_up input_angles input_movevalues particle_color1 particle_color2
        particle_staincolor1 particle_staincolor2 particles_colormax particles_colormin
        pmove_inwater pmove_maxs pmove_mins pmove_onground;
    float: pmove_waterjumptime pmove_jump_held;
    vector: pmove_org pmove_vel trace_endpos trace_plane_normal v_forward v_right v_up
        view_angles view_punchangle view_punchvector;
    float: sound_starttime;
};

/// The function that looks if a program has all that is needed.
type Check = unsafe extern "C" fn(program: *mut Program, file: *const c_char);

unsafe extern "C" {
    // The next two are in `rust/bridge_common.c`.
    fn Bridge_SharedClient() -> *const Shared;
    fn Bridge_SoundFromCenter(model: *const Model) -> bool;

    static mut csqc_progname: Setting;
    static mut csqc_progcrc: Setting;
    static mut csqc_progsize: Setting;
    static mut csqc_usedemoprogs: Setting;
    static mut csqc_lowres: Setting;
    static mut vid_conwidth: Setting;
    static mut vid_conheight: Setting;
    static mut cl_deathscoreboard: Setting;
    static mut cl_noplayershadow: Setting;
    static mut r_fullbright: Setting;
    /// The name of the game.
    static mut gamename: *const c_char;
    /// What programs can use.
    static vm_sv_extensions: [*const c_char; 0];
    /// The functions that the client's programs can call, and how many there are.
    static mut vm_cl_builtins: [Option<Builtin>; 0];
    static vm_cl_numbuiltins: c_int;
    /// The commands of the user.
    static mut cmd_local: *mut c_void;

    fn _Mem_AllocPool(
        name: *const c_char,
        flags: u32,
        parent: *mut c_void,
        file: *const c_char,
        line: c_int,
    ) -> *mut c_void;
    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
    fn CRC_Block(data: *const u8, size: usize) -> u16;
    fn Cvar_SetValueQuick(setting: *mut Setting, value: f32);
    /// Runs a command after those that wait.
    fn Cbuf_AddText(commands: *mut c_void, text: *const c_char);
    /// Runs a command at once.
    fn Cmd_ExecuteString(
        command: *mut c_void,
        text: *const c_char,
        length: usize,
        source: c_int,
        lock: bool,
    );
    /// Removes the commands that the program has added.
    fn Cmd_ClearCSQCCommands(command: *mut c_void);

    fn PRVM_Prog_Init(program: *mut Program, command: *mut c_void);
    fn PRVM_Prog_Load(
        program: *mut Program,
        file: *const c_char,
        data: *mut u8,
        size: i64,
        check: Check,
        field_count: c_int,
        fields: *const Required,
        global_count: c_int,
        globals: *const Required,
    );
    fn PRVM_Prog_Reset(program: *mut Program);
    fn PRVM_ED_FindFunction(program: *mut Program, name: *const c_char) -> *mut Function;
    fn PRVM_ED_Alloc(program: *mut Program) -> *mut Entity;
    /// The number of a text of the engine, which must stay where it is.
    fn PRVM_SetEngineString(program: *mut Program, text: *const c_char) -> c_int;
    /// Copies a text for the current call.
    fn PRVM_SetTempString(program: *mut Program, text: *const c_char, length: usize) -> c_int;
    fn PRVM_GarbageCollection(program: *mut Program);
    /// Gives a command to the program. Returns whether it knows the command.
    fn PRVM_ConsoleCommand(
        program: *mut Program,
        text: *const c_char,
        length: usize,
        function: *mut c_int,
        keep_self: bool,
        current: c_int,
        time: f64,
        error: *const c_char,
    ) -> bool;
    fn CLVM_init_cmd(program: *mut Program);
    fn CLVM_reset_cmd(program: *mut Program);
    fn CLVM_ExecuteProgram(program: *mut Program, function: c_int, error: *const c_char);

    fn VM_ClearTraceGlobals(program: *mut Program);
    /// Reads from an entity which animations are mixed.
    fn VM_GenerateFrameGroupBlend(
        program: *mut Program,
        animations: *mut [FrameBlend; 4],
        entity: *const Entity,
    );
    /// Finds out which frames that means.
    fn VM_FrameBlendFromFrameGroupBlend(
        frames: *mut [FramePart; 8],
        animations: *const [FrameBlend; 4],
        model: *const Model,
        time: f64,
    );
    fn VM_UpdateEdictSkeleton(
        program: *mut Program,
        entity: *mut Entity,
        model: *const Model,
        frames: *const [FramePart; 8],
    );
    fn VM_RemoveEdictSkeleton(program: *mut Program, entity: *mut Entity);

    fn CL_GetModelFromEdict(entity: *mut Entity) -> *mut Model;
    /// Where an entity or a part of it is. The last can be null. Returns 0 if there is such a
    /// part.
    fn CL_GetTagMatrix(
        program: *mut Program,
        matrix: *mut Matrix,
        entity: *mut Entity,
        tag: c_int,
        light_origin: *mut Vec3,
    ) -> c_int;
    fn CL_LinkEdict(entity: *mut Entity);
    /// Adds something to what is drawn now, or returns null.
    fn CL_NewTempEntity(time: f64) -> *mut Drawn;
    /// Makes space for an entity. The others get a new place.
    fn CL_ExpandCSQCRenderEntities(number: c_int);
    /// Sets the colors of shirt and pants, or removes them for -1.
    fn CL_SetEntityColormapColors(drawn: *mut Drawn, colors: c_int);
    /// Calculates its box and more.
    fn CL_UpdateRenderEntity(drawn: *mut Drawn);
    /// Leaves the game, with a reason in the manner of `printf`.
    fn CL_DisconnectEx(kicked: bool, reason: *const c_char, ...);
    /// Takes the start of the demo that is recorded, so that something can be put in front.
    fn CL_CutDemo(data: *mut *mut u8, size: *mut i64);
    fn CL_PasteDemo(data: *mut *mut u8, size: *mut i64);
    fn CL_WriteDemoMessage(message: *mut Message);

    fn CSQC_R_RecalcView();
    fn R_RenderView_UpdateViewVectors();
    fn R_TimeReport(name: *const c_char);
    fn R_DecalSystem_Reset(decals: *mut Decals);
    fn SCR_CenterPrint(text: *const c_char);
    fn Sbar_DeathmatchOverlay();

    fn World_UnlinkAll(world: *mut c_void);
    fn World_UnlinkEdict(entity: *mut Entity);
}

/// The client, and its program.
#[derive(Clone, Copy)]
struct Client {
    shared: &'static Shared,
    program: *mut Program,
}

impl Client {
    #[inline(always)]
    fn get() -> Self {
        Self {
            // SAFETY: it never changes. The parts of the client that it leads to do.
            shared: unsafe { &*Bridge_SharedClient() },
            program: client_program(),
        }
    }

    /// The same, if a program is loaded.
    #[inline(always)]
    fn loaded() -> Option<Self> {
        let client = Self::get();
        // SAFETY: always readable.
        unsafe { (*client.program).loaded }.then_some(client)
    }

    fn time(&self) -> f64 {
        // SAFETY: always readable.
        unsafe { *self.shared.time }
    }

    /// The number of the program's entity for one of the server, or 0.
    fn number(&self, entity: c_int) -> c_int {
        if (0..MAX_ENTITIES).contains(&entity) {
            // SAFETY: there are this many.
            unsafe { (*self.shared.numbers.add(entity as usize)).into() }
        } else {
            0
        }
    }

    /// The function of the program with this purpose, or 0.
    fn function(&self, known: Known) -> c_int {
        // SAFETY: always readable.
        unsafe { (*self.program).function_places[known as usize] }
    }

    /// Tells the program the time, and that it works for the player.
    ///
    /// # Safety
    ///
    /// The program must be loaded.
    unsafe fn begin(&self) {
        // SAFETY: the caller guarantees this.
        unsafe {
            Program::set_global(self.program, Global::Time, [self.time() as f32]);
            let player = self.number(*self.shared.player);
            Program::set_global_integer(self.program, Global::Current, player);
        }
    }

    /// Where the program finds an argument of a function. Each one has space for a vector.
    ///
    /// # Safety
    ///
    /// The program must be loaded, and `place` below 8.
    unsafe fn argument(&self, place: usize) -> *mut f32 {
        // SAFETY: the caller guarantees this.
        unsafe { (*self.program).globals.add(ARGUMENT + 3 * place) }
    }

    /// Sets the first arguments of a function, which are numbers.
    ///
    /// # Safety
    ///
    /// As for [`argument`](Self::argument).
    unsafe fn set_arguments<const N: usize>(&self, values: [f32; N]) {
        for (i, value) in values.into_iter().enumerate() {
            // SAFETY: the caller guarantees this.
            unsafe { self.argument(i).write(value) };
        }
    }

    /// Calls a function. The text is for the error if there is none.
    ///
    /// # Safety
    ///
    /// The program must be loaded. This may leave with `longjmp`.
    unsafe fn call(&self, function: c_int, missing: &'static CStr) {
        // SAFETY: the caller guarantees this.
        unsafe { ((*self.program).execute)(self.program, function, missing.as_ptr()) };
    }

    /// Whether the function that was called returned something other than 0.
    ///
    /// # Safety
    ///
    /// The program must be loaded.
    unsafe fn succeeded(&self) -> bool {
        // SAFETY: the caller guarantees this.
        unsafe { (*self.program).globals.add(RETURN).read() != 0.0 }
    }

    /// Calls a function for the player, with a text as its argument.
    ///
    /// # Safety
    ///
    /// As for [`call`](Self::call), and `text` must have this length.
    unsafe fn call_with_text(
        &self,
        function: Known,
        text: *const c_char,
        length: usize,
        missing: &'static CStr,
    ) {
        let program = self.program;
        // SAFETY: the caller guarantees this.
        unsafe {
            self.begin();
            let used = (*program).temporary_strings.size;
            let text = PRVM_SetTempString(program, text, length);
            self.argument(0).cast::<c_int>().write(text);
            self.call(self.function(function), missing);
            (*program).temporary_strings.size = used;
        }
    }

    /// Calls a function of an entity.
    ///
    /// # Safety
    ///
    /// As for [`call`](Self::call), and the program must have the entity.
    #[inline(always)]
    unsafe fn call_for(&self, entity: *mut Entity, field: Field, missing: &'static CStr) {
        let program = self.program;
        // SAFETY: the caller guarantees this.
        unsafe {
            let before = Program::global_integer(program, Global::Current);
            Program::set_global_integer(program, Global::Current, self.number_of(entity));
            self.call(Program::integer(program, entity, field), missing);
            Program::set_global_integer(program, Global::Current, before);
        }
    }

    /// The number of an entity of the program.
    #[inline(always)]
    fn number_of(&self, entity: *const Entity) -> c_int {
        // SAFETY: always readable.
        let first = unsafe { (*self.program).entities };
        let distance = (entity as isize).wrapping_sub(first as isize);
        (distance / size_of::<Entity>() as isize) as c_int
    }

    /// How an entity of the program is drawn, for which there must be space.
    #[inline(always)]
    fn drawn(&self, number: c_int) -> *mut Drawn {
        // SAFETY: always readable.
        unsafe { *self.shared.drawn }.wrapping_offset(number as isize)
    }

    /// Tells the program what can change with each frame.
    ///
    /// # Safety
    ///
    /// The program must be loaded, and the client in a game.
    unsafe fn set_globals(&self, frame_time: f64) {
        let Self { shared, program } = *self;
        // SAFETY: the caller guarantees this. The entity of the viewer exists.
        unsafe {
            let float = |global, value| Program::set_global(program, global, [value]);
            let vector = |global, value: *const Vec3| Program::set_global(program, global, *value);
            let flag = |x: bool| f32::from(u8::from(x));

            float(Global::Time, self.time() as f32);
            float(Global::ClientTime, *shared.real_time as f32);
            float(Global::FrameTime, frame_time as f32);
            float(Global::ServerCommandFrame, *shared.server_movement as f32);
            float(Global::ClientCommandFrame, *shared.movement as f32);
            vector(Global::InputAngles, shared.view_angles);
            float(Global::InputButtons, *shared.buttons as f32);
            vector(Global::InputMovement, shared.direction);
            *shared.origin = *shared.engine_origin;
            *shared.angles = *shared.engine_angles;

            let viewer = *shared.viewer as usize * shared.stride + shared.matrix;
            let matrix = (*shared.entities).byte_add(viewer).cast::<Matrix>();
            vector(Global::MoveOrigin, &(*matrix).column(3));
            vector(Global::MoveVelocity, shared.velocity);
            float(Global::MoveOnGround, flag(*shared.on_ground));
            float(Global::MoveInWater, flag(*shared.in_water));

            vector(Global::ViewAngles, shared.view_angles);
            vector(Global::ViewPunchAngle, shared.punch_angle);
            vector(Global::ViewPunchVector, shared.punch_vector);
            float(Global::MaxClients, *shared.max_clients as f32);
            float(Global::LocalEntity, *shared.viewer as f32);

            CSQC_R_RecalcView();
        }
    }
}

/// Removes what the last trace has found, so that a server can't find out what the client's
/// program knows.
///
/// # Safety
///
/// The client's program must be complete, if it is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_PreventInformationLeaks() {
    if let Some(Client { program, .. }) = Client::loaded() {
        // SAFETY: the caller guarantees this.
        unsafe {
            VM_ClearTraceGlobals(program);
            Program::set_global(program, Global::TraceNetworkEntity, [0.0]);
        }
    }
}

/// Looks if a program can draw something. Those without `CSQC_UpdateView` only draw on the
/// screen, and not the world.
unsafe extern "C" fn check_functions(program: *mut Program, file: *const c_char) {
    // SAFETY: the engine calls this with a program that is about to be loaded.
    unsafe {
        let has = |name: &CStr| !PRVM_ED_FindFunction(program, name.as_ptr()).is_null();
        if has(c"CSQC_UpdateView") {
            return;
        }
        if has(c"CSQC_DrawHud") {
            (*program).flag |= IS_SIMPLE;
        } else {
            ((*program).error)(
                c"%s: no CSQC_UpdateView (EXT_CSQC) or CSQC_DrawHud (CSQC_SIMPLE) function found in %s".as_ptr(),
                (*program).name,
                file,
            );
        }
    }
}

/// Tells the program how much damage the player got, and from where.
///
/// # Safety
///
/// `dmg_origin` must be readable, and the program complete, if it is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_UpdateDmgGlobals(
    dmg_take: c_int,
    dmg_save: c_int,
    dmg_origin: *const Vec3,
) {
    if let Some(Client { program, .. }) = Client::loaded() {
        // SAFETY: the caller guarantees this.
        unsafe {
            Program::set_global(program, Global::DamageTaken, [dmg_take as f32]);
            Program::set_global(program, Global::DamageSaved, [dmg_save as f32]);
            Program::set_global(program, Global::DamageOrigin, *dmg_origin);
        }
    }
}

/// Tells the program when the last two messages of the server came.
///
/// # Safety
///
/// The program must be complete, if it is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_UpdateNetworkTimes(newtime: f64, oldtime: f64) {
    if let Some(Client { program, .. }) = Client::loaded() {
        // SAFETY: the caller guarantees this.
        unsafe {
            let float = |global, value: f64| Program::set_global(program, global, [value as f32]);
            float(Global::ServerTime, newtime);
            float(Global::ServerPreviousTime, oldtime);
            float(Global::ServerDeltaTime, newtime - oldtime);
        }
    }
}

/// Lets an entity prepare for being drawn.
///
/// # Safety
///
/// The program must have the entity. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_Predraw(ed: *mut Entity) {
    let client = Client::get();
    // SAFETY: the caller guarantees this.
    unsafe {
        if Program::integer(client.program, ed, Field::PreDraw) != 0 {
            client.call_for(ed, Field::PreDraw, c"CSQC_Predraw: NULL function\n");
        }
    }
}

/// Calls the function of an entity that waits for a time, if that has come.
///
/// # Safety
///
/// The program must have the entity. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_Think(ed: *mut Entity) {
    let client = Client::get();
    let program = client.program;
    // SAFETY: the caller guarantees this.
    unsafe {
        if Program::integer(program, ed, Field::Think) == 0 {
            return;
        }
        let [next] = Program::floats(program, ed, Field::NextThink);
        if next != 0.0 && next <= Program::global_float(program, Global::Time) {
            Program::set_floats(program, ed, Field::NextThink, [0.0]);
            client.call_for(ed, Field::Think, c"CSQC_Think: NULL function\n");
        }
    }
}

/// Adds an entity to what is drawn now. With the number 0, it is a copy that doesn't
/// belong to the entity. Returns whether there is something to draw, and space for it.
///
/// # Safety
///
/// The program must have the entity, with this number, unless that is 0. This may leave with
/// `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_AddRenderEdict(ed: *mut Entity, edictnum: c_int) -> bool {
    let client = Client::get();
    let Client { shared, program } = client;
    // SAFETY: the caller guarantees this. The list has space for this many, and each
    // entity of the program has something in `drawn`.
    unsafe {
        let model = CL_GetModelFromEdict(ed);
        if model.is_null() {
            return false;
        }
        // Both ways give something without flags and effects.
        let drawn = if edictnum != 0 {
            let count = *shared.count;
            if count >= *shared.space {
                return false;
            }
            let drawn = client.drawn(edictnum);
            (*shared.list).offset(count as isize).write(drawn);
            *shared.count = count + 1;
            (*drawn).number = edictnum + MAX_ENTITIES;
            (*drawn).allows_decals = 1;
            (*drawn).flags = 0;
            drawn
        } else {
            CL_NewTempEntity(0.0)
        };
        if drawn.is_null() {
            return false;
        }

        let float = |field| {
            let [value] = Program::floats(program, ed, field);
            value
        };
        let vector = |field| -> Vec3 { Program::floats(program, ed, field) };

        let requests = whole(float(Field::RenderFlags));
        let effects = (*model).effects as c_int | whole(float(Field::Effects));
        let alpha = factor(float(Field::Alpha));
        (*drawn).wave_parameters = [
            float(Field::WaveParameter0),
            float(Field::WaveParameter1),
            float(Field::WaveParameter2),
            float(Field::WaveParameter3),
        ];
        (*drawn).model = model;
        (*drawn).skin = whole(float(Field::Skin));
        (*drawn).effects = effects;
        (*drawn).alpha = alpha;
        (*drawn).scale = factor(float(Field::Scale));
        (*drawn).color = tint(vector(Field::ColorMod));
        (*drawn).glow = tint(vector(Field::GlowMod));

        let mut light_origin = [0.0; 3];
        CL_GetTagMatrix(
            program,
            &raw mut (*drawn).matrix,
            ed,
            0,
            &raw mut light_origin,
        );
        (*drawn).light_origin = light_origin;

        let private = (*ed).private;
        let animations = &raw mut (*private).animations;
        let frames = &raw mut (*private).frames;
        VM_GenerateFrameGroupBlend(program, animations, ed);
        VM_FrameBlendFromFrameGroupBlend(frames, animations, model, client.time());
        VM_UpdateEdictSkeleton(program, ed, model, frames);

        // Programs that don't set this keep the time when the entity was made.
        let changed = float(Field::ShaderTime);
        if changed != 0.0 {
            (*drawn).changed = changed.into();
        }
        if requests & request::TRANSPARENT_OFFSET != 0 {
            (*drawn).transparent_offset = Program::global_float(program, Global::TransparentOffset);
        }
        if requests & request::CUSTOM_LIGHT != 0 {
            (*drawn).ambient_light = vector(Field::AmbientLight);
            (*drawn).diffuse_light = vector(Field::DiffuseLight);
            (*drawn).light_direction = vector(Field::LightDirection);
        }

        let colors = match whole(float(Field::ColorMap)) {
            ..=0 => -1,
            player if player <= *shared.max_clients && !(*shared.scores).is_null() => {
                let place = (player - 1) as usize * shared.score_stride + shared.score_colors;
                (*shared.scores).byte_add(place).cast::<c_int>().read()
            }
            colors => colors,
        };
        CL_SetEntityColormapColors(drawn, colors);

        let appearance = Appearance {
            requests,
            effects,
            alpha,
            all_bright: r_fullbright.integer != 0,
            exterior_shadows: *shared.intermission == 0
                && *shared.protocol != Protocol::NEHAHRAMOVIE.0
                && cl_noplayershadow.integer == 0,
        };
        (*drawn).flags = appearance.flags();

        (*drawn).animations = *animations;
        CL_UpdateRenderEntity(drawn);

        // The program has full control over the animation.
        (*drawn).frames = *frames;
        let skeleton = &raw const (*private).skeleton;
        let [_, bones] = *skeleton;
        (*drawn).skeleton = if bones != 0 { skeleton.cast() } else { null() };
    }
    true
}

/// Gives a key (`eventtype` 0 when it is pressed, 1 when it isn't anymore) or a movement of
/// the mouse (2 relative, 3 absolute) to the program. Returns whether it used that.
///
/// # Safety
///
/// The program must be complete, if it is loaded. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_InputEvent(eventtype: c_int, x: f32, y: f32) -> bool {
    let Some(client) = Client::loaded() else {
        return false;
    };
    let function = client.function(Known::InputEvent);
    if function == 0 {
        return false;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        client.begin();
        client.set_arguments([eventtype as f32, x, y]);
        client.call(function, c"QC function CSQC_InputEvent is missing");
        client.succeeded()
    }
}

/// Lets the program draw a frame. Returns whether there is one.
///
/// # Safety
///
/// The program must be complete, if it is loaded, and the client in a game. This may leave
/// with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_UpdateView(frametime: f64) -> bool {
    let Some(client) = Client::loaded() else {
        return false;
    };
    let Client { shared, program } = client;
    // SAFETY: the caller guarantees this. The three views have the same size.
    unsafe {
        R_TimeReport(c"pre-UpdateView".as_ptr());

        let copy = |from: *mut u8, to| ptr::copy_nonoverlapping(from, to, shared.view_size);
        copy(shared.view, shared.original_view);
        copy(shared.view, shared.main_view);
        client.begin();
        client.set_globals(frametime);
        // In case the program doesn't start with an empty scene, as it should.
        *shared.count = 0;
        *shared.light_count = 0;
        (*program).polygon_is_flat = false;
        PRVM_GarbageCollection(program);

        let [width, height] = if csqc_lowres.integer != 0 {
            [vid_conwidth.value, vid_conheight.value]
        } else {
            [*shared.width as f32, *shared.height as f32]
        };
        let has_keys = *shared.keys == KEYS_FOR_GAME;
        client.set_arguments([width, height, f32::from(u8::from(has_keys))]);
        client.call(
            client.function(Known::UpdateView),
            c"QC function CSQC_UpdateView is missing",
        );

        CL_VM_UpdateDmgGlobals(0, 0, &[0.0; 3]);
        // The program has changed the view, and drawing the scene didn't change it back.
        copy(shared.main_view, shared.view);
        R_RenderView_UpdateViewVectors();

        R_TimeReport(c"UpdateView".as_ptr());
    }
    true
}

/// Lets a program draw what is in front of the world, which the engine has drawn.
///
/// # Safety
///
/// The program must be loaded, and the client in a game. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_DrawHud(frametime: f64) {
    let client = Client::get();
    let shared = client.shared;
    // SAFETY: the caller guarantees this.
    unsafe {
        R_TimeReport(c"pre-DrawHud".as_ptr());

        client.begin();
        client.set_globals(frametime);
        PRVM_GarbageCollection(client.program);

        let set_arguments = || {
            let size = [vid_conwidth.integer, vid_conheight.integer, 0].map(|x| x as f32);
            client.argument(0).cast::<Vec3>().write(size);
            let shows_scores = f32::from(u8::from(*shared.shows_scores));
            client.argument(1).write(shows_scores);
        };
        set_arguments();
        client.call(
            client.function(Known::DrawHud),
            c"QC function CSQC_DrawHud is missing",
        );

        if client.function(Known::DrawScores) != 0 {
            set_arguments();
            if *shared.keys != KEYS_FOR_MENU {
                client.call(
                    client.function(Known::DrawScores),
                    c"QC function CSQC_DrawScores is missing",
                );
            }
        } else {
            let is_dead = *shared.health <= 0 && cl_deathscoreboard.integer != 0;
            if (*shared.shows_scores || is_dead) && *shared.is_local == 0 {
                Sbar_DeathmatchOverlay();
            }
        }

        R_TimeReport(c"DrawHud".as_ptr());
    }
}

/// Gives a command of the user to the program. Returns whether it knows the command.
///
/// # Safety
///
/// `text` must have this length. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_ConsoleCommand(text: *const c_char, textlen: usize) -> bool {
    let client = Client::get();
    let program = client.program;
    // SAFETY: the caller guarantees this.
    unsafe {
        PRVM_ConsoleCommand(
            program,
            text,
            textlen,
            &raw mut (*program).function_places[Known::ConsoleCommand as usize],
            false,
            client.number(*client.shared.player),
            client.time(),
            c"QC function CSQC_ConsoleCommand is missing".as_ptr(),
        )
    }
}

/// Lets the program read about an effect from the server's message. If it doesn't want to,
/// this returns false, and the message is where it was.
///
/// # Safety
///
/// There must be a message, and the program must be complete, if it is loaded. This may
/// leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_Parse_TempEntity() -> bool {
    let Some(client) = Client::loaded() else {
        return false;
    };
    let function = client.function(Known::ParseTempEntity);
    if function == 0 {
        return false;
    }
    let message = client::message();
    // SAFETY: the caller guarantees this.
    unsafe {
        let position = (*message).position;
        client.begin();
        client.call(function, c"QC function CSQC_Parse_TempEntity is missing");
        let succeeded = client.succeeded();
        if !succeeded {
            (*message).position = position;
            (*message).bad_read = false;
        }
        succeeded
    }
}

/// Runs a command from the server, or gives it to the program if that has a function for it.
/// Settings for the next program always work.
///
/// # Safety
///
/// `msg` must have this length and be terminated. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_Parse_StuffCmd(msg: *const c_char, msg_len: usize) {
    let client = Client::get();
    // SAFETY: the caller guarantees this. Nothing behind the terminator is read.
    unsafe {
        let is_setting = (0..4).all(|i| *msg.add(i) as u8 == b"csqc"[i]);
        if is_setting {
            // The user can't change these two, but this command can.
            let flags = csqc_progcrc.flags;
            csqc_progcrc.flags &= !READ_ONLY;
            csqc_progsize.flags &= !READ_ONLY;
            Cmd_ExecuteString(cmd_local, msg, msg_len, FROM_HERE, true);
            csqc_progsize.flags = flags;
            csqc_progcrc.flags = flags;
        } else if (*client.program).loaded && client.function(Known::ParseCommand) != 0 {
            let missing = c"QC function CSQC_Parse_StuffCmd is missing";
            client.call_with_text(Known::ParseCommand, msg, msg_len, missing);
        } else {
            Cbuf_AddText(cmd_local, msg);
        }
    }
}

/// Prints a text from the server, or gives it to the program if that has a function for it.
/// The program gets whole lines.
///
/// # Safety
///
/// `msg` must have this length and be terminated. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_AddPrintText(msg: *const c_char, msg_len: usize) {
    let client = Client::loaded().filter(|client| client.function(Known::ParsePrint) != 0);
    // SAFETY: the caller guarantees this. No more is copied than there is space for.
    unsafe {
        let Some(client) = client else {
            engine::Con_Print(msg);
            return;
        };
        let (text, used) = (client.shared.text, client.shared.text_length);
        let length = match isize::try_from(msg_len) {
            Ok(_) => msg_len,
            Err(_) => CStr::from_ptr(msg).count_bytes(),
        };
        let ends_line = length > 0 && matches!(*msg.add(length - 1) as u8, b'\n' | b'\r');
        let before = (*used).min(LINE - 1);
        // A line that is too long comes in parts.
        if ends_line || before + length + 1 < LINE {
            let size = (length + 1).min(LINE - before);
            let end = text.cast::<u8>().add(before);
            ptr::copy_nonoverlapping(msg.cast(), end, size);
            *used = (before + length).min(LINE - 1);
            (*text)[*used] = 0;
            if !ends_line {
                return;
            }
        }
        client.call_with_text(
            Known::ParsePrint,
            text.cast(),
            (*used).min(LINE - 1),
            c"QC function CSQC_Parse_Print is missing",
        );
        (*text)[0] = 0;
        *used = 0;
    }
}

/// Shows a text from the server in the middle of the screen, or gives it to the program if
/// that has a function for it.
///
/// # Safety
///
/// `msg` must have this length and be terminated. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_Parse_CenterPrint(msg: *const c_char, msg_len: usize) {
    let client = Client::loaded().filter(|client| client.function(Known::ParseCenterPrint) != 0);
    // SAFETY: the caller guarantees this.
    unsafe {
        match client {
            Some(client) => client.call_with_text(
                Known::ParseCenterPrint,
                msg,
                msg_len,
                c"QC function CSQC_Parse_CenterPrint is missing",
            ),
            None => SCR_CenterPrint(msg),
        }
    }
}

/// Tells the program whether the level is over.
///
/// # Safety
///
/// The program must be complete, if it is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_UpdateIntermissionState(intermission: c_int) {
    if let Some(Client { program, .. }) = Client::loaded() {
        let value = [intermission as f32];
        // SAFETY: the caller guarantees this.
        unsafe { Program::set_global(program, Global::ClientIntermission, value) };
    }
}

/// Tells the program whether the user wants to see the scores.
///
/// # Safety
///
/// The program must be complete, if it is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_UpdateShowingScoresState(showingscores: c_int) {
    if let Some(Client { program, .. }) = Client::loaded() {
        let value = [showingscores as f32];
        // SAFETY: the caller guarantees this.
        unsafe { Program::set_global(program, Global::ShowScores, value) };
    }
}

/// Tells the program about a sound from the server. Returns whether the engine needn't play
/// it.
///
/// # Safety
///
/// `pos` must be readable, and the program complete, if it is loaded. This may leave with
/// `longjmp`.
#[allow(clippy::too_many_arguments, reason = "the signature is C's")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_Event_Sound(
    sound_num: c_int,
    fvolume: f32,
    channel: c_int,
    attenuation: f32,
    ent: c_int,
    pos: *const Vec3,
    flags: c_int,
    speed: f32,
) -> bool {
    let Some(client) = Client::loaded() else {
        return false;
    };
    let function = client.function(Known::EventSound);
    if function == 0 {
        return false;
    }
    // SAFETY: the caller guarantees this. The place of the name is checked.
    unsafe {
        client.begin();
        client.set_arguments([ent as f32, channel as f32]);
        let name = match usize::try_from(sound_num) {
            Ok(number) if number < MAX_SOUNDS => client.shared.sounds.add(number).cast(),
            _ => c"".as_ptr(),
        };
        let length = CStr::from_ptr(name).count_bytes();
        let name = PRVM_SetTempString(client.program, name, length);
        client.argument(2).cast::<c_int>().write(name);
        client.argument(3).write(fvolume);
        client.argument(4).write(attenuation);
        client.argument(5).cast::<Vec3>().write(*pos);
        client.argument(6).write(speed * 100.0);
        client.argument(7).write(flags as f32);
        client.call(function, c"QC function CSQC_Event_Sound is missing");
        client.succeeded()
    }
}

/// Reads which entities the server sends to the program, and lets that read what is new about
/// them.
///
/// # Safety
///
/// There must be a message, and the program must be complete, if it is loaded. This may
/// leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CSQC_ReadEntities() {
    let client = Client::get();
    let program = client.program;
    // SAFETY: the caller guarantees this. There are as many numbers as 15 bits can have.
    unsafe {
        if !(*program).loaded {
            Host_Error(c"CSQC_ReadEntities: CSQC is not loaded".as_ptr());
        }
        let set_current = |number| Program::set_global_integer(program, Global::Current, number);
        let update = |is_new: bool| {
            client.set_arguments([f32::from(u8::from(is_new))]);
            client.call(
                client.function(Known::EntityUpdate),
                c"QC function CSQC_Ent_Update is missing",
            );
        };

        Program::set_global(program, Global::Time, [client.time() as f32]);
        // C has only 16 bits for this.
        let before = Program::global_integer(program, Global::Current) as u16;
        loop {
            let entry = client::read(|message| message.short()) as u16;
            if entry == 0 || (*client::message()).bad_read {
                break;
            }
            let number = entry & 0x7fff;
            let place = client.shared.numbers.add(number.into());
            let current = c_int::from(*place);
            set_current(current);
            if entry & 0x8000 != 0 {
                // It is normal that the server removes an entity more than once.
                if current != 0 {
                    client.call(
                        client.function(Known::EntityRemove),
                        c"QC function CSQC_Ent_Remove is missing",
                    );
                    *place = 0;
                }
            } else if current != 0 {
                update(false);
            } else {
                let spawn = client.function(Known::EntitySpawn);
                let new = if spawn == 0 {
                    let entity = PRVM_ED_Alloc(program);
                    Program::set_floats(program, entity, Field::EntNum, [number.into()]);
                    client.number_of(entity)
                } else {
                    client.set_arguments([number.into()]);
                    // So that nobody gets wrong ideas.
                    set_current(0);
                    client.call(spawn, c"QC function CSQC_Ent_Spawn is missing");
                    let returned = (*program).globals.add(RETURN).cast::<c_int>().read();
                    client.number_of(Program::entity(program, returned))
                };
                *place = new as u16;
                set_current((*place).into());
                update(true);
            }
        }
        set_current(before.into());
    }
}

/// Before the entities get a new place.
unsafe extern "C" fn before_growth(_: *mut Program) {
    // SAFETY: the world of the client always exists.
    unsafe { World_UnlinkAll(Client::get().shared.world) };
}

/// Puts the entities into the world again: all but the last, and with the first, which is the
/// world (bug 161 in `KNOWN_BUGS.md`).
unsafe extern "C" fn after_growth(program: *mut Program) {
    // SAFETY: the engine calls this with a complete program.
    unsafe {
        let mut number = 0;
        while number + 1 < (*program).entity_count {
            let entity = (*program).entities.offset(number as isize);
            if !(*entity).free {
                CL_LinkEdict(entity);
            }
            number += 1;
        }
    }
}

/// Prepares a new entity.
unsafe extern "C" fn prepare_entity(_: *mut Program, entity: *mut Entity) {
    let client = Client::get();
    let number = client.number_of(entity);
    // SAFETY: the engine calls this with an entity of the client's program, and makes space
    // for it. All zeros is valid.
    unsafe {
        CL_ExpandCSQCRenderEntities(number);
        let drawn = client.drawn(number);
        (*(*entity).private).moved = false;
        drawn.write_bytes(0, 1);
        (*drawn).changed = client.time();
    }
}

/// Clears an entity that isn't used anymore.
unsafe extern "C" fn free_entity(program: *mut Program, entity: *mut Entity) {
    let client = Client::get();
    let drawn = client.drawn(client.number_of(entity));
    // SAFETY: the engine calls this with an entity of the client's program. All zeros is
    // valid.
    unsafe {
        R_DecalSystem_Reset(&raw mut (*drawn).decals);
        drawn.write_bytes(0, 1);
        World_UnlinkEdict(entity);
        let size = usize::try_from((*program).entity_size).unwrap_or(0);
        (*entity).fields.write_bytes(0, size);
        VM_RemoveEdictSkeleton(program, entity);
    }
}

/// Prints how many entities there are.
unsafe extern "C" fn count_entities(program: *mut Program) {
    // SAFETY: the engine calls this with a complete program.
    unsafe {
        let [mut active, mut models, mut solid] = [0; 3];
        for number in 0..(*program).entity_count {
            let entity = Program::entity(program, number);
            if (*entity).free {
                continue;
            }
            active += 1;
            let [solidity] = Program::floats(program, entity, Field::Solid);
            solid += c_int::from(solidity != 0.0);
            models += c_int::from(Program::integer(program, entity, Field::Model) != 0);
        }
        Con_Printf(c"num_edicts:%3i\n".as_ptr(), (*program).entity_count);
        Con_Printf(c"active    :%3i\n".as_ptr(), active);
        Con_Printf(c"view      :%3i\n".as_ptr(), models);
        Con_Printf(c"touch     :%3i\n".as_ptr(), solid);
    }
}

/// The program can have every entity.
unsafe extern "C" fn wants_entity(_: *mut Program, _: *mut Entity) -> bool {
    true
}

/// Makes one of the messages, counted from 0, with which a demo or a client gets a file. The
/// first and the last are commands. Returns whether there is such a message.
///
/// # Safety
///
/// `filename` must be a string, `data` have `len` bytes, and `buf` be complete. This may leave
/// with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MakeDownloadPacket(
    filename: *const c_char,
    data: *mut u8,
    len: usize,
    crc: c_int,
    cnt: c_int,
    buf: *mut Message,
    protocol: c_int,
) -> bool {
    // Clients with this protocol don't have programs.
    if protocol == Protocol::QUAKEWORLD.0 {
        return false;
    }
    let mut text = [0; 1024];
    let to = text.as_mut_ptr();
    // SAFETY: the caller guarantees this, and the formats fit the arguments. A text that is
    // too long is cut off.
    unsafe {
        (*buf).size = 0;
        match Part::new(cnt, len, (*buf).capacity - HEADER) {
            None => return false,
            Some(Part::Data { start, size }) => {
                Message::append(buf, &[DATA]);
                Message::append(buf, &(start as i32).to_le_bytes());
                Message::append(buf, &(size as u16).to_le_bytes());
                engine::SZ_Write(buf.cast(), data.add(start), size as c_int);
                return true;
            }
            Some(Part::Start) => {
                let format = c"\ncl_downloadbegin %lu %s\n".as_ptr();
                engine::dpsnprintf(to, text.len(), format, len as c_ulong, filename);
            }
            Some(Part::End) => {
                let format = c"\ncl_downloadfinished %lu %d\n".as_ptr();
                engine::dpsnprintf(to, text.len(), format, len as c_ulong, crc);
            }
        }
        Message::append(buf, &[COMMAND]);
        Message::append(buf, CStr::from_ptr(to).to_bytes_with_nul());
    }
    true
}

/// A file with a program, in the memory of the engine.
#[derive(Clone, Copy)]
struct File {
    path: *const c_char,
    /// Null if there is no such file.
    data: *mut u8,
    size: i64,
}

impl File {
    /// # Safety
    ///
    /// `path` must be a string.
    unsafe fn load(path: *const c_char) -> Self {
        let mut size = 0;
        // SAFETY: the caller guarantees this.
        let data = unsafe { FS_LoadFile(path, tempmempool, true, &mut size) };
        Self { path, data, size }
    }

    /// # Safety
    ///
    /// The file must exist.
    unsafe fn crc(&self) -> c_int {
        // SAFETY: the caller guarantees this.
        unsafe { CRC_Block(self.data, self.size as usize).into() }
    }

    /// # Safety
    ///
    /// The file must exist, and nothing may use it afterwards.
    unsafe fn free(self) {
        // SAFETY: the caller guarantees this.
        unsafe { engine::free(self.data.cast(), c"csprogs.rs", line!()) };
    }
}

/// Bytes that stay where they are.
struct Space<const SIZE: usize>(UnsafeCell<[u8; SIZE]>);

// SAFETY: only the main thread uses them.
unsafe impl<const SIZE: usize> Sync for Space<SIZE> {}

/// Space for a message, which is too large for the stack.
static SPACE: Space<MESSAGE> = Space(UnsafeCell::new([0; MESSAGE]));
/// The name of the engine and the game, for the program.
static ENGINE: Space<1024> = Space(UnsafeCell::new([0; 1024]));

/// Puts the program at the start of the demo that is recorded, unless it is there already.
///
/// # Safety
///
/// The file must exist. This may leave with `longjmp`.
unsafe fn record(shared: &Shared, file: File, crc: c_int) {
    // SAFETY: the caller guarantees this, and only this uses the space.
    unsafe {
        if *shared.recorded_size == file.size && *shared.recorded_crc == crc {
            return;
        }
        let mut message = Message {
            may_overflow: false,
            overflowed: false,
            data: SPACE.0.get().cast(),
            capacity: MESSAGE as c_int,
            size: 0,
            position: 0,
            bad_read: false,
        };
        let message = &raw mut message;
        let (mut rest, mut rest_size) = (null_mut(), 0);
        CL_CutDemo(&raw mut rest, &raw mut rest_size);
        let mut number = 0;
        while MakeDownloadPacket(
            csqc_progname.string,
            file.data,
            file.size as usize,
            crc,
            number,
            message,
            *shared.protocol,
        ) {
            CL_WriteDemoMessage(message);
            number += 1;
        }
        CL_PasteDemo(&raw mut rest, &raw mut rest_size);

        *shared.recorded_size = file.size;
        *shared.recorded_crc = crc;
    }
}

/// Finds the program that the server or the demo wants: from the demo, from an earlier
/// download, or from the game.
///
/// # Safety
///
/// `path` must stay as long as the result is used.
unsafe fn find(
    shared: &Shared,
    path: &mut [c_char; 1024],
    required_size: c_int,
    required_crc: c_int,
) -> File {
    // SAFETY: the settings always have texts, and the formats fit the arguments.
    unsafe {
        if !*shared.plays_demo || csqc_usedemoprogs.integer != 0 {
            engine::dpsnprintf(
                path.as_mut_ptr(),
                path.len(),
                c"dlcache/%s.%i.%i".as_ptr(),
                csqc_progname.string,
                required_size,
                required_crc,
            );
            let path = path.as_ptr();
            let known = File {
                path,
                data: *shared.program,
                size: *shared.program_size,
            };
            if !known.data.is_null()
                && known.size == i64::from(required_size)
                && known.crc() == required_crc
            {
                Con_DPrintf(c"Using buffered \"%s\"\n".as_ptr(), path);
                *shared.program = null_mut();
                *shared.program_size = 0;
                return known;
            }
            Con_DPrintf(
                c"Not using buffered \"%s\" (buffered: %p, %d)\n".as_ptr(),
                path,
                known.data,
                known.size as c_int,
            );
            let file = File::load(path);
            if !file.data.is_null() {
                return file;
            }
        }
        File::load(csqc_progname.string)
    }
}

/// Loads and starts the program that the server or the demo wants, if any.
///
/// # Safety
///
/// The client must be about to enter a game. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_Init() {
    let client = Client::get();
    let Client { shared, program } = client;
    // SAFETY: the caller guarantees this. The program is loaded where that is needed.
    unsafe {
        // The next server may not want one.
        let required_crc = csqc_progcrc.integer;
        let required_size = csqc_progsize.integer;
        Cvar_SetValueQuick(&raw mut csqc_progcrc, -1.0);
        Cvar_SetValueQuick(&raw mut csqc_progsize, -1.0);
        if required_crc < 0 {
            return;
        }

        let mut path = [0; 1024];
        let file = find(shared, &mut path, required_size, required_crc);
        if file.data.is_null() {
            CL_DisconnectEx(
                false,
                c"^1CL_VM_Init: %s requires CSQC, but \"%s\" wasn't found\n".as_ptr(),
                if *shared.plays_demo {
                    c"demo"
                } else {
                    c"server"
                }
                .as_ptr(),
                csqc_progname.string,
            );
            return;
        }
        let crc = file.crc();
        if crc != required_crc || file.size != i64::from(required_size) {
            if *shared.plays_demo {
                // The demo may work anyway.
                Con_Printf(
                    c"^3Warning: Your %s is not the same version as the demo was recorded with (CRC/size are %i/%i but should be %i/%i)\n".as_ptr(),
                    csqc_progname.string,
                    crc,
                    file.size as c_int,
                    required_crc,
                    required_size,
                );
            } else {
                let size = file.size as c_int;
                file.free();
                CL_DisconnectEx(
                    false,
                    c"Your %s is not the same version as the server (CRC is %i/%i but should be %i/%i)\n".as_ptr(),
                    csqc_progname.string,
                    crc,
                    size,
                    required_crc,
                    required_size,
                );
                return;
            }
        }

        PRVM_Prog_Init(program, cmd_local);
        let (source, line) = (c"csprogs.rs".as_ptr(), line!() as c_int);
        (*program).pool = _Mem_AllocPool(csqc_progname.string, 0, null_mut(), source, line);
        (*program).name = c"client".as_ptr();
        (*program).entity_count = 1;
        (*program).max_entities = 512;
        (*program).entity_limit = MAX_ENTITIES;
        (*program).reserved_entities = 0;
        (*program).entity_private_size = shared.private_size as c_int;
        (*program).extensions = (&raw const vm_sv_extensions).cast();
        (*program).builtins = (&raw mut vm_cl_builtins).cast();
        (*program).builtin_count = vm_cl_numbuiltins;

        (*program).before_growth = Some(before_growth);
        (*program).after_growth = Some(after_growth);
        (*program).prepare_entity = Some(prepare_entity);
        (*program).free_entity = Some(free_entity);
        (*program).count_entities = Some(count_entities);
        (*program).wants_entity = Some(wants_entity);
        (*program).start = Some(CLVM_init_cmd);
        (*program).stop = Some(CLVM_reset_cmd);
        (*program).error = Host_Error;
        (*program).execute = CLVM_ExecuteProgram;

        PRVM_Prog_Load(
            program,
            file.path,
            file.data,
            file.size,
            check_functions,
            FIELDS.len() as c_int,
            FIELDS.as_ptr(),
            GLOBALS.len() as c_int,
            GLOBALS.as_ptr(),
        );
        if !(*program).loaded {
            file.free();
            Host_Error(c"CSQC %s failed to load\n".as_ptr(), file.path);
        }

        if *shared.records_demo {
            record(shared, file, crc);
        }
        file.free();

        let has = |field: Field| (*program).fields[field as usize] >= 0;
        if has(Field::NextThink)
            && has(Field::Frame)
            && has(Field::Think)
            && (*program).global_places[Global::Current as usize] >= 0
        {
            (*program).flag |= HAS_STATES;
        }

        let text = |text: *const c_char| PRVM_SetEngineString(program, text);
        Program::set_global(program, Global::Time, [client.time() as f32]);
        Program::set_global_integer(program, Global::Current, 0);
        Program::set_global_integer(program, Global::MapName, text(shared.map_name));
        let player = (*shared.own).wrapping_sub(1);
        Program::set_global(program, Global::LocalPlayer, [player as f32]);
        Program::set_global(program, Global::LocalEntity, [*shared.viewer as f32]);

        // The first entity is the world.
        let world = (*program).entities;
        Program::set_integer(program, world, Field::Message, text(shared.map_title));
        Program::set_floats(program, world, Field::Mins, *shared.mins);
        Program::set_floats(program, world, Field::Maxs, *shared.maxs);
        Program::set_floats(program, world, Field::AbsMin, *shared.mins);
        Program::set_floats(program, world, Field::AbsMax, *shared.maxs);
        Program::set_floats(program, world, Field::Solid, [SOLID_MODEL]);
        Program::set_floats(program, world, Field::ModelIndex, [1.0]);
        let model = (&raw const (**shared.map).name).cast();
        Program::set_integer(program, world, Field::Model, text(model));

        let start = client.function(Known::Init);
        if start != 0 {
            // Programs can recognize the engine even if the name of the game doesn't tell.
            let name = ENGINE.0.get();
            let format = c"DarkPlaces %s".as_ptr();
            engine::dpsnprintf(name.cast(), (*name).len(), format, gamename);
            client.argument(0).write(1.0);
            let name = text(name.cast());
            client.argument(1).cast::<c_int>().write(name);
            client.argument(2).write(1.0);
            client.call(start, c"QC function CSQC_Init is missing");
        }
        (*program).ready_time = *shared.real_time;

        *shared.crosshair = false;
        *shared.status_bar = false;

        if (*program).loaded {
            let is = |game| f32::from(u8::from(*shared.game_type == game));
            Program::set_global(program, Global::Coop, [is(GAME_COOP)]);
            Program::set_global(program, Global::Deathmatch, [is(GAME_DEATHMATCH)]);
        }
    }
}

/// Ends the program.
///
/// # Safety
///
/// The program must be complete, if it is loaded. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_ShutDown() {
    let client = Client::get();
    let program = client.program;
    // SAFETY: the caller guarantees this.
    unsafe {
        Cmd_ClearCSQCCommands(cmd_local);
        if (*program).loaded {
            Program::set_global(program, Global::Time, [client.time() as f32]);
            Program::set_global_integer(program, Global::Current, 0);
            let function = client.function(Known::Shutdown);
            if function != 0 {
                client.call(function, c"QC function CSQC_Shutdown is missing");
            }
        }
        PRVM_Prog_Reset(program);
        Con_DPrint(c"CSQC ^1unloaded\n".as_ptr());
    }
}

/// Writes where the sounds of an entity of the program come from, and returns whether it
/// still exists. Its number is counted from [`MAX_ENTITIES`].
///
/// # Safety
///
/// The program must be loaded, and `out` writable. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_GetEntitySoundOrigin(entnum: c_int, out: *mut Vec3) -> bool {
    let program = client_program();
    // SAFETY: the caller guarantees this. The matrix is written if the result is 0.
    unsafe {
        let entity = Program::entity(program, entnum.wrapping_sub(MAX_ENTITIES));
        if (*entity).free {
            return false;
        }
        let model = CL_GetModelFromEdict(entity);
        let mut origin: Vec3 = Program::floats(program, entity, Field::Origin);
        let mut matrix = Matrix::IDENTITY;
        if CL_GetTagMatrix(program, &raw mut matrix, entity, 0, null_mut()) == 0 {
            origin = matrix.column(3);
        }
        if !model.is_null() && Bridge_SoundFromCenter(model) {
            let [Bounds { mins, maxs }, ..] = (*model).bounds;
            origin = core::array::from_fn(|i| origin[i] + 0.5 * mins[i] + 0.5 * maxs[i]);
        }
        *out = origin;
        true
    }
}

/// Lets a camera change from where the world is seen that it shows. Returns whether the
/// entity is a camera. The last three can be null, only to find that out.
///
/// # Safety
///
/// The program must be loaded, and the pointers null or writable. This may leave with
/// `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_VM_TransformView(
    entnum: c_int,
    viewmatrix: *mut Matrix,
    clipplane: *mut [f32; 4],
    visorigin: *mut Vec3,
) -> bool {
    let client = Client::get();
    let program = client.program;
    // SAFETY: the caller guarantees this. A plane starts with its normal and distance.
    unsafe {
        let entity = Program::entity(program, entnum);
        if Program::integer(program, entity, Field::CameraTransform) == 0 {
            return false;
        }
        if viewmatrix.is_null() || clipplane.is_null() || visorigin.is_null() {
            return true;
        }
        let back = |v: Vec3| v.map(|x| -x);
        let vector = |global| -> Vec3 { Program::global_floats(program, global) };
        let set_vector = |global, value: Vec3| Program::set_global(program, global, value);

        let old = *viewmatrix;
        let [forward, left, up, origin] = [0, 1, 2, 3].map(|column| old.column(column));
        let angles = angles::from_directions(forward, Some(up), false);
        Program::set_global(program, Global::Time, [client.time() as f32]);
        Program::set_global_integer(program, Global::Current, entnum);
        client.argument(0).cast::<Vec3>().write(origin);
        client.argument(1).cast::<Vec3>().write(angles);
        set_vector(Global::Forward, forward);
        set_vector(Global::Right, back(left));
        set_vector(Global::Up, up);
        set_vector(Global::TraceEnd, origin);
        client.call(
            Program::integer(program, entity, Field::CameraTransform),
            c"QC function e.camera_transform is missing",
        );

        let origin = (*program).globals.add(RETURN).cast::<Vec3>().read();
        let axes = [
            vector(Global::Forward),
            back(vector(Global::Right)),
            vector(Global::Up),
        ];
        *visorigin = vector(Global::TraceEnd);
        // The function can't change these.
        let (inverse, _) = (*viewmatrix).inverse();
        let new = Matrix::from_axes(axes, origin);
        *viewmatrix = new;
        let [x, y, z, distance] = *clipplane;
        *clipplane = new.concat(&inverse).positive_plane([x, y, z], distance);
    }
    true
}

/// The entity from whose eyes the player sees: one of the program, counted from
/// [`MAX_ENTITIES`], or of the server.
#[unsafe(no_mangle)]
pub extern "C" fn CL_VM_GetViewEntity() -> c_int {
    let client = Client::get();
    // SAFETY: always readable.
    let viewer = unsafe { *client.shared.viewer };
    match client.number(viewer) {
        0 => viewer,
        number => number + MAX_ENTITIES,
    }
}
