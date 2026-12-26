//! Bindings to the original C functions, renamed with a `c_` prefix, and the
//! random input generator shared by the comparison tests and benchmarks.

#![allow(non_snake_case)]

use core::ffi::{c_char, c_int, c_uint, c_void};

pub mod hulls;
pub mod maps;
pub mod models;
pub mod places;
pub mod quake3;
pub mod scripts;
pub mod skeletons;
pub mod solids;
pub mod updates;

/// `bih.c`
pub mod bih {
    use super::*;
    use dp_ffi::bih::Bih;
    use dp_geometry::bih::{Leaf, Node};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_BIH_Build(
            bih: *mut Bih,
            numleafs: c_int,
            leafs: *mut Leaf,
            maxnodes: c_int,
            nodes: *mut Node,
            order: *mut c_int,
            scratch: *mut c_int,
        ) -> c_int;
        pub fn c_BIH_GetTriangleListForBox(
            bih: *const Bih,
            max: c_int,
            items: *mut c_int,
            surfaces: *mut c_int,
            mins: *const f32,
            maxs: *const f32,
        ) -> c_int;
    }
}

/// `cap_avi.c`, and a video that it writes.
pub mod cap_avi {
    use super::*;
    use dp_ffi::cap_avi::SoundFrame;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SCR_CaptureVideo_Avi_BeginVideo();

        /// Prepares a video. It is written to a file with space for `left` bytes, of which the
        /// first `kept` can be read later.
        pub fn oracle_prepare_video(
            name: *const c_char,
            width: c_int,
            height: c_int,
            framerate: f64,
            framestep: c_int,
            soundrate: c_int,
            screenwidth: c_int,
            screenheight: c_int,
            pixelheight: f32,
            version: *const c_char,
            pipe: bool,
            left: i64,
            kept: usize,
        );
        pub fn oracle_set_colors(scale: *const Scale, range: *const Range);
        pub fn oracle_add_picture(count: c_int, picture: *mut u8);
        pub fn oracle_add_sound(frames: *const SoundFrame, count: usize);
        pub fn oracle_end_video();
        /// Prints what the version has changed.
        pub fn oracle_print_video();
        pub fn oracle_free_video();
        fn oracle_operations(count: *mut usize) -> *const [i64; 4];
        /// The start of the file.
        pub fn oracle_video_data() -> *const u8;
        pub fn oracle_recording_layout(out: *mut usize) -> usize;
    }

    /// All that was done with the file: writing (0) or going somewhere (1), where, how many
    /// bytes, and their hash.
    ///
    /// # Safety
    ///
    /// Only one thread may use the video, and this until it does something else with it.
    pub unsafe fn operations<'a>() -> &'a [[i64; 4]] {
        let mut count = 0;
        // SAFETY: there are so many.
        unsafe {
            let first = oracle_operations(&mut count);
            std::slice::from_raw_parts(first, count)
        }
    }

    /// See [`dp_image::avi::Conversion`].
    pub type Scale = [[[i16; 256]; 3]; 3];
    /// See [`dp_image::avi::Conversion`].
    pub type Range = [[u8; 256]; 3];

    /// Tables for colors as the engine makes them, for this `scr_screenshot_gammaboost`.
    pub fn colors(gamma: f64) -> (Box<Scale>, Box<Range>) {
        let mut scale = Box::new([[[0; 256]; 3]; 3]);
        let mut range = Box::new([[0; 256]; 3]);
        const FACTORS: [[f64; 3]; 3] = [
            [0.299, 0.587, 0.114],
            [-0.169, -0.332, 0.5],
            [0.5, -0.419, -0.0813],
        ];
        for i in 0..256 {
            let light = (i as f64 / 255.0).powf(1.0 / gamma) * 255.0;
            for (scale, factors) in scale.iter_mut().zip(FACTORS) {
                for (scale, factor) in scale.iter_mut().zip(factors) {
                    scale[i] = (light * factor) as i16;
                }
            }
            for (range, most) in range.iter_mut().zip([236, 240, 240]) {
                range[i] = (16 + i * (most - 16) / 256) as u8;
            }
        }
        (scale, range)
    }
}

/// `collision.c`
pub mod collision {
    use super::*;
    use dp_collision::brush::Face;
    use dp_ffi::collision::{ColBoxBrush, ColBrush, Surface, Trace};
    use dp_ffi::model::Model;
    use dp_math::{matrix::Matrix, vector::Vec3};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Collision_Init();
        pub fn c_Collision_NewBrushFromPlanes(
            mempool: *mut c_void,
            numoriginalplanes: c_int,
            originalplanes: *const Face<Surface>,
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
            hasaabbplanes: c_int,
        ) -> *mut ColBrush;
        pub fn c_Collision_BrushForBox(
            boxbrush: *mut ColBoxBrush,
            mins: *const Vec3,
            maxs: *const Vec3,
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
        );
        pub fn c_Collision_TraceBrushBrushFloat(
            trace: *mut Trace,
            trace_start: *const ColBrush,
            trace_end: *const ColBrush,
            other_start: *const ColBrush,
            other_end: *const ColBrush,
        );
        pub fn c_Collision_TraceLineBrushFloat(
            trace: *mut Trace,
            linestart: *const Vec3,
            lineend: *const Vec3,
            other_start: *const ColBrush,
            other_end: *const ColBrush,
        );
        pub fn c_Collision_TracePointBrushFloat(
            trace: *mut Trace,
            linestart: *const Vec3,
            other_start: *const ColBrush,
        );
        pub fn c_Collision_TraceBrushTriangleFloat(
            trace: *mut Trace,
            thisbrush_start: *const ColBrush,
            thisbrush_end: *const ColBrush,
            v0: *const Vec3,
            v1: *const Vec3,
            v2: *const Vec3,
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
        );
        pub fn c_Collision_TraceLineTriangleFloat(
            trace: *mut Trace,
            linestart: *const Vec3,
            lineend: *const Vec3,
            point0: *const Vec3,
            point1: *const Vec3,
            point2: *const Vec3,
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
        );
        pub fn c_Collision_TraceBrushTriangleMeshFloat(
            trace: *mut Trace,
            thisbrush_start: *const ColBrush,
            thisbrush_end: *const ColBrush,
            numtriangles: c_int,
            element3i: *const [c_int; 3],
            vertex3f: *const Vec3,
            stride: c_int,
            bbox6f: *const [Vec3; 2],
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
            segmentmins: *const Vec3,
            segmentmaxs: *const Vec3,
        );
        pub fn c_Collision_TraceLineTriangleMeshFloat(
            trace: *mut Trace,
            linestart: *const Vec3,
            lineend: *const Vec3,
            numtriangles: c_int,
            element3i: *const [c_int; 3],
            vertex3f: *const Vec3,
            stride: c_int,
            bbox6f: *const [Vec3; 2],
            supercontents: c_int,
            q3surfaceflags: c_int,
            texture: Surface,
            segmentmins: *const Vec3,
            segmentmaxs: *const Vec3,
        );
        pub fn c_Collision_Cache_Reset(resetlimits: bool);
        pub fn c_Collision_Cache_NewFrame();
        pub fn c_Collision_Cache_ClipLineToGenericEntitySurfaces(
            trace: *mut Trace,
            model: *mut Model,
            matrix: *const Matrix,
            inversematrix: *const Matrix,
            start: *const Vec3,
            end: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Collision_Cache_ClipLineToWorldSurfaces(
            trace: *mut Trace,
            model: *mut Model,
            start: *const Vec3,
            end: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Collision_ClipToGenericEntity(
            trace: *mut Trace,
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            bodymins: *const Vec3,
            bodymaxs: *const Vec3,
            bodysupercontents: c_int,
            matrix: *const Matrix,
            inversematrix: *const Matrix,
            tstart: *const Vec3,
            mins: *const Vec3,
            maxs: *const Vec3,
            tend: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
        );
        pub fn c_Collision_ClipToWorld(
            trace: *mut Trace,
            model: *mut Model,
            tstart: *const Vec3,
            mins: *const Vec3,
            maxs: *const Vec3,
            tend: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
        );
        pub fn c_Collision_ClipLineToGenericEntity(
            trace: *mut Trace,
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            bodymins: *const Vec3,
            bodymaxs: *const Vec3,
            bodysupercontents: c_int,
            matrix: *const Matrix,
            inversematrix: *const Matrix,
            tstart: *const Vec3,
            tend: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
            hitsurfaces: bool,
        );
        pub fn c_Collision_ClipLineToWorld(
            trace: *mut Trace,
            model: *mut Model,
            tstart: *const Vec3,
            tend: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
            hitsurfaces: bool,
        );
        pub fn c_Collision_ClipPointToGenericEntity(
            trace: *mut Trace,
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            bodymins: *const Vec3,
            bodymaxs: *const Vec3,
            bodysupercontents: c_int,
            matrix: *const Matrix,
            inversematrix: *const Matrix,
            start: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Collision_ClipPointToWorld(
            trace: *mut Trace,
            model: *mut Model,
            start: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Collision_CombineTraces(
            cliptrace: *mut Trace,
            trace: *const Trace,
            touch: *mut c_void,
            isbmodel: bool,
        );
        static c_collision_impactnudge: c_void;
        static c_collision_extendmovelength: c_void;
        static c_collision_extendtraceboxlength: c_void;
        static c_collision_extendtracelinelength: c_void;
        static c_collision_debug_tracelineasbox: c_void;
        static c_collision_cache: c_void;
        static c_collision_triangle_bevelsides: c_void;
        static c_collision_triangle_axialsides: c_void;
        static c_collision_bih_fullrecursion: c_void;
        /// Like `oracle_model_layout`.
        pub fn oracle_collision_layout(out: *mut usize) -> usize;
        /// Changes `developer_extra`, for both versions.
        pub fn oracle_set_checks(value: c_int);
        /// How many traces were in the cache and how many weren't since the last call,
        /// of both versions together.
        pub fn oracle_cache_counts(out: *mut c_int);
    }

    /// Each setting of the C and the Rust version. [`Collision_Init`] registers them in
    /// a different order.
    ///
    /// [`Collision_Init`]: dp_ffi::collision::Collision_Init
    pub fn settings() -> [[*mut c_void; 2]; 9] {
        use dp_ffi::collision::*;
        [
            [
                (&raw const c_collision_impactnudge).cast_mut(),
                (&raw const collision_impactnudge).cast_mut().cast(),
            ],
            [
                (&raw const c_collision_extendmovelength).cast_mut(),
                (&raw const collision_extendmovelength).cast_mut().cast(),
            ],
            [
                (&raw const c_collision_extendtraceboxlength).cast_mut(),
                (&raw const collision_extendtraceboxlength)
                    .cast_mut()
                    .cast(),
            ],
            [
                (&raw const c_collision_extendtracelinelength).cast_mut(),
                (&raw const collision_extendtracelinelength)
                    .cast_mut()
                    .cast(),
            ],
            [
                (&raw const c_collision_debug_tracelineasbox).cast_mut(),
                (&raw const collision_debug_tracelineasbox)
                    .cast_mut()
                    .cast(),
            ],
            [
                (&raw const c_collision_cache).cast_mut(),
                (&raw const collision_cache).cast_mut().cast(),
            ],
            [
                (&raw const c_collision_triangle_bevelsides).cast_mut(),
                (&raw const collision_triangle_bevelsides).cast_mut().cast(),
            ],
            [
                (&raw const c_collision_triangle_axialsides).cast_mut(),
                (&raw const collision_triangle_axialsides).cast_mut().cast(),
            ],
            [
                (&raw const c_collision_bih_fullrecursion).cast_mut(),
                (&raw const collision_bih_fullrecursion).cast_mut().cast(),
            ],
        ]
    }
}

/// `com_crc16.c`
pub mod com_crc16 {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CRC_Block(data: *const u8, size: usize) -> u16;
        pub fn c_CRC_Block_CaseInsensitive(data: *const u8, size: usize) -> u16;
        pub fn c_COM_BlockSequenceCRCByteQW(base: *mut u8, length: c_int, sequence: c_int) -> u8;
    }
}

/// `com_ents.c`
pub mod com_ents {
    use super::*;
    use dp_ffi::com_ents::Database;
    use dp_net::history::Frame;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrame_AllocDatabase(pool: *mut c_void) -> *mut Database;
        pub fn c_EntityFrame_FreeDatabase(d: *mut Database);
        pub fn c_EntityFrame_ClearDatabase(d: *mut Database);
        pub fn c_EntityFrame_Clear(f: *mut Frame, eye: *const [f32; 3], number: c_int);
        pub fn c_EntityFrame_AckFrame(d: *mut Database, number: c_int);
        pub fn c_EntityFrame_FetchFrame(d: *mut Database, number: c_int, f: *mut Frame);
        /// `sizeof` and `offsetof` values from the C headers, in the order that the
        /// test lists them. Returns how many there are.
        pub fn oracle_entity_layout(out: *mut usize) -> usize;
    }
}

/// `com_ents4.c`
pub mod com_ents4 {
    use super::*;
    use dp_ffi::com_ents4::Database;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrame4_AllocDatabase(pool: *mut c_void) -> *mut Database;
        pub fn c_EntityFrame4_FreeDatabase(d: *mut Database);
        pub fn c_EntityFrame4_ResetDatabase(d: *mut Database);
        pub fn c_EntityFrame4_GetReferenceEntity(d: *mut Database, n: c_int) -> *mut EntityState;
        pub fn c_EntityFrame4_AddCommitEntity(d: *mut Database, s: *const EntityState);
        pub fn c_EntityFrame4_AckFrame(d: *mut Database, frame: c_int, server: c_int) -> c_int;
        /// The original table in `protocol.c`.
        pub static c_defaultstate: EntityState;
        /// Sets `developer_networkentities`, for all threads.
        pub fn oracle_set_verbosity(value: c_int);
        /// Makes a commit the current one, as the engine does before adding to it.
        pub fn oracle_begin_commit(d: *mut Database, commit: c_int, frame: c_int);
        /// The commits with changes, as a bit each.
        pub fn oracle_commits(d: *const Database) -> u64;
        /// `sizeof(entityframe4_database_t)`.
        pub fn oracle_database4_size() -> usize;
        /// How many blocks this thread has allocated and not freed.
        pub fn oracle_allocations() -> c_int;
        /// A memory pool whose memory is cleared.
        pub fn oracle_pool() -> *mut c_void;
    }
}

/// `com_game.c`
pub mod com_game {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_COM_InitGameType();
        pub fn c_COM_ChangeGameTypeForGameDirs(
            numgamedirs: c_uint,
            gamedirs: *const *const c_char,
            failmissing: bool,
            init: bool,
        ) -> c_int;

        /// The same functions in a build with `FORCEGAME`.
        pub fn forced_COM_InitGameType();
        pub fn forced_COM_ChangeGameTypeForGameDirs(
            numgamedirs: c_uint,
            gamedirs: *const *const c_char,
            failmissing: bool,
            init: bool,
        ) -> c_int;
        /// The value of `FORCEGAME`. If it is null, there is none for the replacement.
        pub static mut oracle_forced_game: *const c_char;

        /// The size of [`dp_ffi::com_game::com_modname`] and other numbers that Rust knows.
        /// Returns how many.
        pub fn oracle_game_layout(out: *mut usize) -> usize;
        /// Which version runs next: the original, the one with `FORCEGAME` or the
        /// replacement. When it changes the directories, that prints everything unless
        /// `quiet` is set, and the result is an `addgamedirs_t`.
        pub fn oracle_game_version(version: c_int, result: c_int, quiet: bool);
        /// Prints the variables of the version.
        pub fn oracle_print_game();
    }
}

/// `com_infostring.c`
pub mod com_infostring {
    use std::ffi::c_char;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_InfoString_GetValue(
            buffer: *const c_char,
            key: *const c_char,
            value: *mut c_char,
            size: usize,
        ) -> usize;
        pub fn c_InfoString_SetValue(
            buffer: *mut c_char,
            size: usize,
            key: *const c_char,
            value: *const c_char,
        );
        pub fn c_InfoString_Print(buffer: *mut c_char);
    }
}

/// `com_msg.c`
pub mod com_msg {
    use super::*;
    use dp_ffi::com_msg::Message;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_BuffBigFloat(buffer: *const [u8; 4]) -> f32;
        pub fn c_BuffBigLong(buffer: *const [u8; 4]) -> c_int;
        pub fn c_BuffBigShort(buffer: *const [u8; 2]) -> i16;
        pub fn c_StoreBigLong(buffer: *mut [u8; 4], i: u32);
        pub fn c_StoreBigShort(buffer: *mut [u8; 2], i: u16);
        pub fn c_BuffLittleFloat(buffer: *const [u8; 4]) -> f32;
        pub fn c_BuffLittleLong(buffer: *const [u8; 4]) -> c_int;
        pub fn c_BuffLittleShort(buffer: *const [u8; 2]) -> i16;
        pub fn c_StoreLittleLong(buffer: *mut [u8; 4], i: u32);
        pub fn c_StoreLittleShort(buffer: *mut [u8; 2], i: u16);
        pub fn c_MSG_WriteChar(sb: *mut Message, c: c_int);
        pub fn c_MSG_WriteByte(sb: *mut Message, c: c_int);
        pub fn c_MSG_WriteShort(sb: *mut Message, c: c_int);
        pub fn c_MSG_WriteLong(sb: *mut Message, c: c_int);
        pub fn c_MSG_WriteFloat(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteString(sb: *mut Message, s: *const c_char);
        pub fn c_MSG_WriteUnterminatedString(sb: *mut Message, s: *const c_char);
        pub fn c_MSG_WriteCoord13i(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteCoord16i(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteCoord32f(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteCoord(sb: *mut Message, f: f32, protocol: c_int);
        pub fn c_MSG_WriteVector(sb: *mut Message, v: *const [f32; 3], protocol: c_int);
        pub fn c_MSG_WriteAngle8i(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteAngle16i(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteAngle32f(sb: *mut Message, f: f32);
        pub fn c_MSG_WriteAngle(sb: *mut Message, f: f32, protocol: c_int);
        pub fn c_MSG_InitReadBuffer(buf: *mut Message, data: *mut u8, size: c_int);
        pub fn c_MSG_BeginReading(sb: *mut Message);
        pub fn c_MSG_ReadLittleShort(sb: *mut Message) -> c_int;
        pub fn c_MSG_ReadLittleLong(sb: *mut Message) -> c_int;
        pub fn c_MSG_ReadLittleFloat(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadBigShort(sb: *mut Message) -> c_int;
        pub fn c_MSG_ReadBigLong(sb: *mut Message) -> c_int;
        pub fn c_MSG_ReadBigFloat(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadString(
            sb: *mut Message,
            string: *mut c_char,
            maxstring: usize,
        ) -> *mut c_char;
        pub fn c_MSG_ReadString_len(
            sb: *mut Message,
            string: *mut c_char,
            maxstring: usize,
        ) -> usize;
        pub fn c_MSG_ReadBytes(sb: *mut Message, numbytes: usize, out: *mut u8) -> usize;
        pub fn c_MSG_ReadCoord13i(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadCoord16i(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadCoord32f(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadCoord(sb: *mut Message, protocol: c_int) -> f32;
        pub fn c_MSG_ReadVector(sb: *mut Message, v: *mut [f32; 3], protocol: c_int);
        pub fn c_MSG_ReadAngle8i(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadAngle16i(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadAngle32f(sb: *mut Message) -> f32;
        pub fn c_MSG_ReadAngle(sb: *mut Message, protocol: c_int) -> f32;
        /// An empty message for up to `size` bytes at `data`.
        pub fn oracle_message(sb: *mut Message, data: *mut u8, size: c_int, overflow: bool);
        /// Whether the message overflowed, its capacity, size and position, and
        /// whether something was read behind its end.
        pub fn oracle_message_state(sb: *const Message, out: *mut [c_int; 5]);
        /// Calls a function. Returns whether it raised `Host_Error`, which abandons
        /// it with `longjmp`, as in the engine.
        /// What the last error of this thread said.
        pub fn oracle_error() -> *const c_char;
        pub fn oracle_catch(
            call: extern "C" fn(*mut Message, u32, u64),
            sb: *mut Message,
            operation: u32,
            value: u64,
        ) -> bool;
    }
}

/// Makes a table of the functions of each version.
macro_rules! functions {
    ($($c:ident $rust:ident($($name:ident: $type:ty),*) $(-> $result:ty)?;)*) => {
        #[allow(missing_docs)]
        unsafe extern "C" {
            $(pub fn $c($($name: $type),*) $(-> $result)?;)*
        }

        /// All functions of one version.
        #[allow(missing_docs, non_snake_case)]
        #[derive(Debug)]
        pub struct Functions {
            $(pub $rust: unsafe extern "C" fn($($type),*) $(-> $result)?,)*
        }

        /// Those of the C file.
        pub const C: Functions = Functions { $($rust: $c,)* };
        /// Those of its replacement.
        pub const RUST: Functions = Functions { $($rust,)* };
    };
}

/// `prvm_exec.c`
pub mod prvm_exec {
    use super::*;
    use dp_ffi::program::*;
    use dp_ffi::prvm_exec::*;

    /// Runs a function of a program.
    pub type Execute = unsafe extern "C" fn(*mut Program, c_uint, *const c_char);

    functions! {
        c_PRVM_PrintFunctionStatements PRVM_PrintFunctionStatements(prog: *mut Program, name: *const c_char);
        c_PRVM_PrintFunction_f PRVM_PrintFunction_f(cmd: *mut c_void);
        c_PRVM_StackTrace PRVM_StackTrace(prog: *mut Program);
        c_PRVM_ShortStackTrace PRVM_ShortStackTrace(prog: *mut Program, buf: *mut c_char, bufsize: usize);
        c_PRVM_Profile PRVM_Profile(prog: *mut Program, maxfunctions: c_int, mintime: f64, sortby: c_int);
        c_PRVM_CallProfile_f PRVM_CallProfile_f(cmd: *mut c_void);
        c_PRVM_Profile_f PRVM_Profile_f(cmd: *mut c_void);
        c_PRVM_ChildProfile_f PRVM_ChildProfile_f(cmd: *mut c_void);
        c_PRVM_PrintState PRVM_PrintState(prog: *mut Program, stack_index: c_int);
        c_PRVM_Crash PRVM_Crash();
        c_PRVM_Init_Exec PRVM_Init_Exec(prog: *mut Program);
        c_PRVM_ExplicitCoverageEvent PRVM_ExplicitCoverageEvent(prog: *mut Program, func: *mut Function, statement: c_int);
        c_MVM_ExecuteProgram MVM_ExecuteProgram(prog: *mut Program, fnum: c_uint, errormessage: *const c_char);
        c_CLVM_ExecuteProgram CLVM_ExecuteProgram(prog: *mut Program, fnum: c_uint, errormessage: *const c_char);
        c_SVVM_ExecuteProgram SVVM_ExecuteProgram(prog: *mut Program, fnum: c_uint, errormessage: *const c_char);
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn oracle_program_layout(out: *mut usize) -> usize;
        /// Makes the program of the server, the client or the menu an empty one.
        pub fn oracle_fresh_program(number: c_int) -> *mut Program;
        /// Runs a function, and tells whether there was an error.
        pub fn oracle_run_program(
            execute: Execute,
            program: *mut Program,
            function: c_uint,
            message: *const c_char,
        ) -> bool;
        /// `prvm_coverage`, `prvm_statementprofiling`, `prvm_timeprofiling`, `prvm_traceqc`,
        /// `prvm_garbagecollection_enable`, `prvm_gameplayfix_div0is0`, `developer_insane`
        /// and `prvm_runawaycheck`. Also starts the clock again.
        pub fn oracle_program_settings(values: *const c_int);
    }
}

/// `cvar.c`
pub mod cvar {
    use super::*;
    use dp_ffi::cvar::*;

    /// What a setting calls after a change.
    pub type Callback = unsafe extern "C" fn(*mut Setting);

    functions! {
        c_Cvar_Callback Cvar_Callback(var: *mut Setting);
        c_Cvar_Command Cvar_Command(cmd: *mut c_void) -> bool;
        c_Cvar_CompleteBuildList Cvar_CompleteBuildList(cvars: *mut Settings, partial: *const c_char, neededflags: c_uint) -> *mut *const c_char;
        c_Cvar_CompleteCountPossible Cvar_CompleteCountPossible(cvars: *mut Settings, partial: *const c_char, neededflags: c_uint) -> c_int;
        c_Cvar_CompleteCvarPrint Cvar_CompleteCvarPrint(cvars: *mut Settings, partial: *const c_char, neededflags: c_uint);
        c_Cvar_CompleteVariable Cvar_CompleteVariable(cvars: *mut Settings, partial: *const c_char, neededflags: c_uint) -> *const c_char;
        c_Cvar_Del_f Cvar_Del_f(cmd: *mut c_void);
        c_Cvar_FindVar Cvar_FindVar(cvars: *mut Settings, var_name: *const c_char, neededflags: c_uint) -> *mut Setting;
        c_Cvar_FindVarAfter Cvar_FindVarAfter(cvars: *mut Settings, prev_var_name: *const c_char, neededflags: c_uint) -> *mut Setting;
        c_Cvar_Get Cvar_Get(cvars: *mut Settings, name: *const c_char, value: *const c_char, flags: c_uint, newdescription: *const c_char) -> *mut Setting;
        c_Cvar_List_f Cvar_List_f(cmd: *mut c_void);
        c_Cvar_LockDefaults_f Cvar_LockDefaults_f(cmd: *mut c_void);
        c_Cvar_PrintHelp Cvar_PrintHelp(cvar: *mut Setting, name: *const c_char, full: bool);
        c_Cvar_Readonly Cvar_Readonly(var: *mut Setting, cmd_name: *const c_char) -> bool;
        c_Cvar_RegisterCallback Cvar_RegisterCallback(variable: *mut Setting, callback: Option<unsafe extern "C" fn(*mut Setting)>);
        c_Cvar_RegisterVariable Cvar_RegisterVariable(variable: *mut Setting);
        c_Cvar_RegisterVirtual Cvar_RegisterVirtual(variable: *mut Setting, name: *const c_char);
        c_Cvar_ResetToDefaults_All_f Cvar_ResetToDefaults_All_f(cmd: *mut c_void);
        c_Cvar_ResetToDefaults_NoSaveOnly_f Cvar_ResetToDefaults_NoSaveOnly_f(cmd: *mut c_void);
        c_Cvar_ResetToDefaults_SaveOnly_f Cvar_ResetToDefaults_SaveOnly_f(cmd: *mut c_void);
        c_Cvar_RestoreInitState Cvar_RestoreInitState(cvars: *mut Settings);
        c_Cvar_SaveInitState Cvar_SaveInitState(cvars: *mut Settings);
        c_Cvar_Set Cvar_Set(cvars: *mut Settings, var_name: *const c_char, value: *const c_char);
        c_Cvar_SetA_f Cvar_SetA_f(cmd: *mut c_void);
        c_Cvar_SetQuick Cvar_SetQuick(var: *mut Setting, value: *const c_char);
        c_Cvar_SetValue Cvar_SetValue(cvars: *mut Settings, var_name: *const c_char, value: f32);
        c_Cvar_SetValueQuick Cvar_SetValueQuick(var: *mut Setting, value: f32);
        c_Cvar_Set_f Cvar_Set_f(cmd: *mut c_void);
        c_Cvar_UnlockDefaults Cvar_UnlockDefaults(cmd: *mut c_void);
        c_Cvar_UpdateAllAutoCvars Cvar_UpdateAllAutoCvars(cvars: *mut Settings);
        c_Cvar_VariableDefString Cvar_VariableDefString(cvars: *mut Settings, var_name: *const c_char, neededflags: c_uint) -> *const c_char;
        c_Cvar_VariableDescription Cvar_VariableDescription(cvars: *mut Settings, var_name: *const c_char, neededflags: c_uint) -> *const c_char;
        c_Cvar_VariableString Cvar_VariableString(cvars: *mut Settings, var_name: *const c_char, neededflags: c_uint) -> *const c_char;
        c_Cvar_VariableStringOr Cvar_VariableStringOr(cvars: *mut Settings, var_name: *const c_char, def: *const c_char, neededflags: c_uint) -> *const c_char;
        c_Cvar_VariableValue Cvar_VariableValue(cvars: *mut Settings, var_name: *const c_char, neededflags: c_uint) -> f32;
        c_Cvar_VariableValueOr Cvar_VariableValueOr(cvars: *mut Settings, var_name: *const c_char, def: f32, neededflags: c_uint) -> f32;
        c_Cvar_WriteVariables Cvar_WriteVariables(cvars: *mut Settings, f: *mut c_void);
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static mut c_cvars_all: Settings;

        /// Which programs are loaded (as bits), whether a server runs and tells nobody about
        /// changes, and whether everything is printed.
        pub fn oracle_setting_state(
            version: c_int,
            loaded: c_uint,
            active: bool,
            quiet: c_int,
            verbose: c_int,
        );
        /// A setting that isn't registered yet.
        pub fn oracle_new_setting(
            flags: c_uint,
            name: *const c_char,
            string: *const c_char,
        ) -> *mut Setting;
        /// Makes a setting belong to a variable of a program.
        pub fn oracle_use_setting(
            setting: *mut Setting,
            program: c_int,
            definition: c_int,
            text: c_int,
        );
        /// A source of commands that has read these words.
        pub fn oracle_setting_command(
            cvars: *mut Settings,
            flags: c_uint,
            argc: c_int,
            argv: *const *const c_char,
        ) -> *mut c_void;
        /// Which settings this program has.
        pub fn oracle_local_settings(flags: c_uint);
        /// Prints the list, and with `links` also the table.
        pub fn oracle_print_settings(cvars: *const Settings, version: c_int, links: bool);
        /// Makes the list and the table empty.
        pub fn oracle_forget_settings(cvars: *mut Settings, version: c_int);
        pub fn oracle_print_setting(setting: *const Setting);
        pub fn oracle_setting_layout(out: *mut usize) -> usize;
        pub fn oracle_allocations() -> c_int;
        pub fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
    }
}

/// `curves.c`
pub mod curves {
    use super::*;
    use dp_ffi::curves::PatchInfo;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Q3PatchDimForTess(size: c_int, tess: c_int) -> c_int;
        pub fn c_Q3PatchTesselateFloat(
            components: c_int,
            output_stride: c_int,
            output: *mut f32,
            width: c_int,
            height: c_int,
            input_stride: c_int,
            input: *mut f32,
            tess_x: c_int,
            tess_y: c_int,
        );
        pub fn c_Q3PatchTesselationOnX(
            width: c_int,
            height: c_int,
            components: c_int,
            input: *const f32,
            tolerance: f32,
        ) -> c_int;
        pub fn c_Q3PatchTesselationOnY(
            width: c_int,
            height: c_int,
            components: c_int,
            input: *const f32,
            tolerance: f32,
        ) -> c_int;
        pub fn c_Q3PatchTriangleElements(
            elements: *mut c_int,
            width: c_int,
            height: c_int,
            first: c_int,
        );
        pub fn c_Q3PatchAdjustTesselation(
            components: c_int,
            patch1: *mut PatchInfo,
            vertices1: *mut f32,
            patch2: *mut PatchInfo,
            vertices2: *mut f32,
        ) -> c_int;
    }
}

/// `dpvsimpledecode.c`, and videos to test it with.
pub mod dpvsimpledecode {
    use super::*;
    use dp_ffi::dpvsimpledecode::Video;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_dpvsimpledecode_open(
            video: *mut Video,
            filename: *mut c_char,
            errorstring: *mut *const c_char,
        ) -> *mut c_void;
        pub fn oracle_video_layout(out: *mut c_int) -> c_int;
        /// The channel for the sound of a video. -1 if it can't be played, and -2 if there
        /// is none.
        pub fn oracle_set_video_channel(channel: c_int);
    }

    /// The header of a file. The frame rate is in 1/65536 frames per second.
    pub fn header(width: u16, height: u16, rate: u32) -> Vec<u8> {
        let size = [width.to_be_bytes(), height.to_be_bytes()].concat();
        [b"DPVideo\0\0\x01", &size[..], &rate.to_be_bytes(), &[0; 4]].concat()
    }

    /// The header of a frame, and what follows it.
    pub fn frame(data: &[u8]) -> Vec<u8> {
        [b"VID0", &(data.len() as u32).to_be_bytes(), data].concat()
    }

    /// Writes bits, from the highest one of each byte.
    #[derive(Debug, Default)]
    pub struct Bits {
        /// The complete bytes.
        pub bytes: Vec<u8>,
        store: u64,
        count: u32,
    }

    impl Bits {
        /// Adds the lowest bits of a number.
        pub fn put(&mut self, value: u32, count: u32) {
            self.store = self.store << count | u64::from(value) & ((1 << count) - 1);
            self.count += count;
            while self.count >= 8 {
                self.count -= 8;
                self.bytes.push((self.store >> self.count) as u8);
            }
        }

        /// Fills the last byte with zeros.
        pub fn finish(mut self) -> Vec<u8> {
            self.put(0, (8 - self.count) % 8);
            self.bytes
        }
    }

    /// Changes some blocks of a picture. Returns the data of the frame for that. `change` is
    /// how likely it is, from 0 to 1. `most` is for the number of colors in a block: 0 for 1
    /// color, up to 7 for 128.
    pub fn change_picture(
        rng: &mut Rng,
        picture: &mut [u32],
        width: usize,
        change: f64,
        most: u32,
    ) -> Vec<u8> {
        let mut bits = Bits::default();
        for rows in picture.chunks_mut(width * 8) {
            for left in (0..width).step_by(8) {
                let does_change = rng.signed().abs() < change;
                bits.put(does_change.into(), 1);
                if !does_change {
                    continue;
                }
                let size = rng.below(most as usize + 1) as u32;
                bits.put(size, 3);
                let colors: Vec<_> = (0..1 << size).map(|_| rng.bits() as u32 >> 8).collect();
                for &color in &colors {
                    bits.put(color, 24);
                }
                for row in rows.chunks_mut(width) {
                    for pixel in &mut row[left..width.min(left + 8)] {
                        let number = rng.below(colors.len());
                        *pixel = colors[number];
                        bits.put(number as u32, size);
                    }
                }
            }
        }
        bits.finish()
    }
}

/// `filematch.c`
pub mod filematch {
    use super::*;
    use dp_ffi::filematch::List;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_matchpattern(
            input: *const c_char,
            pattern: *const c_char,
            caseinsensitive: c_int,
        ) -> c_int;
        pub fn c_matchpattern_with_separator(
            input: *const c_char,
            pattern: *const c_char,
            caseinsensitive: c_int,
            separators: *const c_char,
            wildcard_least_one: bool,
        ) -> c_int;
        pub fn c_stringlistinit(list: *mut List);
        pub fn c_stringlistfreecontents(list: *mut List);
        pub fn c_stringlistappend(list: *mut List, string: *const c_char);
        pub fn c_stringlistsort(list: *mut List, uniq: bool);
        pub fn c_listdirectory(list: *mut List, basepath: *const c_char, path: *const c_char);
        /// How many strings a list has, and one of them.
        pub fn oracle_list_length(list: *const List) -> c_int;
        pub fn oracle_list_string(list: *const List, index: c_int) -> *const c_char;
    }
}

/// `fractalnoise.c`
pub mod fractalnoise {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_fractalnoise(noise: *mut u8, size: c_int, startgrid: c_int);
        pub fn c_fractalnoisequick(noise: *mut u8, size: c_int, startgrid: c_int);
        pub fn c_noise4f(x: f32, y: f32, z: f32, w: f32) -> f32;
        /// Restarts the random sequence that both versions draw from.
        pub fn srand(seed: c_uint);
        /// The next number of that sequence.
        pub fn rand() -> c_int;
    }
}

/// `hmac.c`
pub mod hmac {
    use super::*;
    use dp_ffi::hmac::HashFunction;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_hmac(
            hash: HashFunction,
            digest: c_int,
            block: c_int,
            out: *mut u8,
            message: *const u8,
            n: c_int,
            key: *const u8,
            k: c_int,
        ) -> bool;
    }
}

/// The part of `fs.c` about open files, with real files.
pub mod fs_files {
    use super::*;
    use dp_ffi::fs_files::{Archive, File};
    // The tests link zlib with this.
    use libz_sys as _;

    /// `qfile_t` of the C version.
    pub enum CFile {}

    #[allow(missing_docs, improper_ctypes)]
    unsafe extern "C" {
        pub fn c_FS_Close(file: *mut CFile) -> c_int;
        pub fn c_FS_Deflate(
            data: *const u8,
            size: usize,
            deflated_size: *mut usize,
            level: c_int,
            pool: *mut c_void,
        ) -> *mut u8;
        pub fn c_FS_FileFromData(data: *const u8, size: usize, quiet: bool) -> *mut CFile;
        pub fn c_FS_FileSize(file: *mut CFile) -> i64;
        pub fn c_FS_Getc(file: *mut CFile) -> c_int;
        pub fn c_FS_Inflate(
            data: *const u8,
            size: usize,
            inflated_size: *mut usize,
            pool: *mut c_void,
        ) -> *mut u8;
        pub fn c_FS_LoadFile(
            path: *const c_char,
            pool: *mut c_void,
            quiet: bool,
            size: *mut i64,
        ) -> *mut u8;
        pub fn c_FS_OpenPackedFile(archive: *mut Archive, place: c_int) -> *mut CFile;
        pub fn c_FS_Print(file: *mut CFile, text: *const c_char) -> c_int;
        pub fn c_FS_Purge(file: *mut CFile);
        pub fn c_FS_Read(file: *mut CFile, buffer: *mut c_void, size: usize) -> i64;
        pub fn c_FS_RemoveOnClose(file: *mut CFile);
        pub fn c_FS_Seek(file: *mut CFile, offset: i64, whence: c_int) -> c_int;
        pub fn c_FS_SysLoadFile(
            path: *const c_char,
            pool: *mut c_void,
            quiet: bool,
            size: *mut i64,
        ) -> *mut u8;
        pub fn c_FS_SysOpen(
            path: *const c_char,
            mode: *const c_char,
            nonblocking: bool,
        ) -> *mut CFile;
        pub fn c_FS_Tell(file: *mut CFile) -> i64;
        pub fn c_FS_UnGetc(file: *mut CFile, byte: u8) -> c_int;
        pub fn c_FS_Write(file: *mut CFile, data: *const c_void, size: usize) -> i64;
        pub fn c_FS_WriteFile(path: *const c_char, data: *const c_void, size: i64) -> bool;
        pub fn c_FS_WriteFileInBlocks(
            path: *const c_char,
            data: *const *const c_void,
            sizes: *const i64,
            count: usize,
        ) -> bool;
        /// A memory pool that is cleared.
        pub static fs_mempool: *mut c_void;
        /// Whether zlib is there and loaded files are printed, the files that the game finds and
        /// writes, or nothing, and the function that opens them for Rust. Call it before all others.
        pub fn oracle_prepare_files(
            zlib: bool,
            messages: c_int,
            found: *const c_char,
            written: *const c_char,
            open: unsafe extern "C" fn(*const c_char, *const c_char, bool) -> *mut File,
        );
        /// For [`dp_ffi::fs_files::LAYOUT`].
        pub fn oracle_file_layout(layout: *mut usize);
        /// How many streams of zlib the Rust version has started and not ended. Needs the lock of the
        /// tests.
        pub fn oracle_zlib_streams() -> c_int;
        /// Opens an archive with one file.
        pub fn oracle_open_archive(
            path: *const c_char,
            name: *const c_char,
            offset: i64,
            packed_size: i64,
            size: i64,
            flags: c_int,
        ) -> *mut Archive;
        pub fn oracle_close_archive(archive: *mut Archive);
    }
}

/// `image.c`, and files for it.
pub mod image {
    use super::*;
    use dp_image::pixels::Pixel;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static mut c_image_width: c_int;
        pub static mut c_image_height: c_int;
        /// The game, for both versions.
        pub static mut c_gamemode: c_int;
        pub static mut gamemode: c_int;
        pub fn c_Image_CopyMux(
            outpixels: *mut u8,
            inpixels: *const u8,
            width: c_int,
            height: c_int,
            flip_x: bool,
            flip_y: bool,
            flip_diagonal: bool,
            outputs: c_int,
            inputs: c_int,
            indices: *mut c_int,
        );
        pub fn c_Image_GammaRemapRGB(
            input: *const u8,
            out: *mut u8,
            pixels: c_int,
            red: *const u8,
            green: *const u8,
            blue: *const u8,
        );
        pub fn c_Image_Copy8bitBGRA(
            input: *const u8,
            out: *mut u8,
            pixels: c_int,
            palette: *const c_uint,
        );
        pub fn c_LoadPCX_QWSkin(
            file: *const u8,
            size: c_int,
            out: *mut u8,
            width: c_int,
            height: c_int,
        ) -> bool;
        pub fn c_LoadPCX_PaletteOnly(file: *const u8, size: c_int, out: *mut u8) -> bool;
        pub fn c_LoadTGA_BGRA(file: *const u8, size: c_int, level: *mut c_int) -> *mut Pixel;
        pub fn c_LoadWAL_GetMetadata(
            file: *const u8,
            size: c_int,
            width: *mut c_int,
            height: *mut c_int,
            flags: *mut c_int,
            value: *mut c_int,
            contents: *mut c_int,
            name: *mut c_char,
        ) -> bool;
        pub fn c_Image_StripImageExtension(input: *const c_char, out: *mut c_char, size: usize);
        pub fn c_Image_MakeLinearColorsFromsRGB(out: *mut u8, input: *const u8, pixels: c_int);
        pub fn c_Image_MakesRGBColorsFromLinear_Lightmap(
            out: *mut u8,
            input: *const u8,
            pixels: c_int,
        );
        pub fn c_loadimagepixelsbgra(
            filename: *const c_char,
            complain: bool,
            fix_edges: bool,
            linear: bool,
            level: *mut c_int,
        ) -> *mut Pixel;
        pub fn c_Image_GetStockPicSize(
            filename: *const c_char,
            width: *mut c_int,
            height: *mut c_int,
        ) -> bool;
        pub fn c_loadtextureimage(
            pool: *mut c_void,
            filename: *const c_char,
            complain: bool,
            flags: c_int,
            fix_edges: bool,
            srgb: bool,
        ) -> *mut c_void;
        pub fn c_fixtransparentpixels(data: *mut u8, w: c_int, h: c_int) -> c_int;
        pub fn c_Image_FixTransparentPixels_f(command: *mut c_void);
        pub fn c_Image_WriteTGABGR_preflipped(
            filename: *const c_char,
            width: c_int,
            height: c_int,
            data: *const u8,
        ) -> bool;
        pub fn c_Image_WriteTGABGRA(
            filename: *const c_char,
            width: c_int,
            height: c_int,
            data: *const u8,
        ) -> bool;
        pub fn c_Image_Resample32(
            input: *const c_void,
            width: c_int,
            height: c_int,
            depth: c_int,
            out: *mut c_void,
            new_width: c_int,
            new_height: c_int,
            new_depth: c_int,
            quality: c_int,
        );
        pub fn c_Image_MipReduce32(
            input: *const u8,
            out: *mut u8,
            width: *mut c_int,
            height: *mut c_int,
            depth: *mut c_int,
            wanted_width: c_int,
            wanted_height: c_int,
            wanted_depth: c_int,
        );
        pub fn c_Image_HeightmapToNormalmap_BGRA(
            input: *const u8,
            out: *mut u8,
            width: c_int,
            height: c_int,
            clamp: c_int,
            scale: f32,
        );
        pub fn c_Image_GenerateNoTexture() -> *mut Pixel;

        /// Settings, and the names that a search finds, each with a line break behind it.
        pub fn oracle_prepare_images(fix: c_int, log: c_int, loading: c_int, names: *const c_char);
        /// How many results of searches weren't freed.
        pub fn oracle_open_searches() -> c_int;
        /// Starts the C library's random sequence again.
        pub fn srand(seed: c_uint);
    }
}

/// `mathlib.c`
pub mod mathlib {
    use super::*;
    use dp_ffi::mathlib::RandomSeed;
    use dp_math::plane::Plane;
    use dp_math::vector::{Transform, Vec3};
    use std::ffi::c_char;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static c_vec3_origin: Vec3;
        pub static c_ixtable: [f32; 4096];
        pub static c_m_bytenormals: [Vec3; 162];
        pub fn c_Mathlib_Init();
        pub fn c_AngleVectors(a: *const Vec3, f: *mut Vec3, r: *mut Vec3, u: *mut Vec3);
        pub fn c_AngleVectorsFLU(a: *const Vec3, f: *mut Vec3, l: *mut Vec3, u: *mut Vec3);
        pub fn c_AngleVectorsDuke3DFLU(
            a: *const Vec3,
            f: *mut Vec3,
            l: *mut Vec3,
            u: *mut Vec3,
            max: f64,
        );
        pub fn c_AnglesFromVectors(a: *mut Vec3, f: *const Vec3, u: *const Vec3, flip: bool);
        pub fn c_VectorVectors(f: *const Vec3, r: *mut Vec3, u: *mut Vec3);
        pub fn c_VectorNormalizeLength(v: *mut Vec3) -> f32;
        pub fn c_CeilPowerOf2(value: c_uint) -> c_uint;
        pub fn c_PlaneClassify(p: *mut Plane);
        pub fn c_BoxOnPlaneSide(mins: *const Vec3, maxs: *const Vec3, p: *const Plane) -> c_int;
        pub fn c_BoxFromPoints(mins: *mut Vec3, maxs: *mut Vec3, n: c_int, points: *const Vec3);
        pub fn c_R_ConcatTransforms(
            in1: *const Transform,
            in2: *const Transform,
            out: *mut Transform,
        );
        pub fn c_Matrix4x4_Print(matrix: *const [[f32; 4]; 4]);
        pub fn c_Math_atov(s: *const c_char, out: *mut Vec3) -> c_int;
        pub fn c_LoopingFrameNumberFromDouble(t: f64, frames: c_int) -> c_int;
        pub fn c_Math_RandomSeed_FromInts(
            r: *mut RandomSeed,
            s0: c_uint,
            s1: c_uint,
            s2: c_uint,
            s3: c_uint,
        );
        pub fn c_Math_randomf(r: *mut RandomSeed) -> f32;
        pub fn c_Math_crandomf(r: *mut RandomSeed) -> f32;
    }
}

/// `matrixlib.c`
pub mod matrixlib {
    use super::*;
    use dp_math::matrix::{BonePose, Matrix, Vec4};
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static c_identitymatrix: Matrix;
        pub fn c_Matrix4x4_Copy(out: *mut Matrix, input: *const Matrix);
        pub fn c_Matrix4x4_Concat(out: *mut Matrix, in1: *const Matrix, in2: *const Matrix);
        pub fn c_Matrix4x4_Invert_Full(out: *mut Matrix, in1: *const Matrix) -> c_int;
        pub fn c_Matrix4x4_Invert_Simple(out: *mut Matrix, in1: *const Matrix);
        pub fn c_Matrix4x4_Interpolate(
            out: *mut Matrix,
            in1: *const Matrix,
            in2: *const Matrix,
            frac: f64,
        );
        pub fn c_Matrix4x4_Clear(out: *mut Matrix);
        pub fn c_Matrix4x4_Accumulate(out: *mut Matrix, input: *const Matrix, weight: f64);
        pub fn c_Matrix4x4_Normalize(out: *mut Matrix, in1: *const Matrix);
        pub fn c_Matrix4x4_Normalize3(out: *mut Matrix, in1: *const Matrix);
        pub fn c_Matrix4x4_Reflect(
            out: *mut Matrix,
            normalx: f64,
            normaly: f64,
            normalz: f64,
            dist: f64,
            axisscale: f64,
        );
        pub fn c_Matrix4x4_CreateIdentity(out: *mut Matrix);
        pub fn c_Matrix4x4_CreateTranslate(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_CreateRotate(out: *mut Matrix, angle: f64, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_CreateScale(out: *mut Matrix, x: f64);
        pub fn c_Matrix4x4_CreateScale3(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_CreateFromQuakeEntity(
            out: *mut Matrix,
            x: f64,
            y: f64,
            z: f64,
            pitch: f64,
            yaw: f64,
            roll: f64,
            scale: f64,
        );
        pub fn c_Matrix4x4_QuakeToDuke3D(
            input: *const Matrix,
            out: *mut Matrix,
            max_shear_angle: f64,
        );
        pub fn c_Matrix4x4_ToVectors(
            input: *const Matrix,
            vx: *mut Vec3,
            vy: *mut Vec3,
            vz: *mut Vec3,
            t: *mut Vec3,
        );
        pub fn c_Matrix4x4_FromVectors(
            out: *mut Matrix,
            vx: *const Vec3,
            vy: *const Vec3,
            vz: *const Vec3,
            t: *const Vec3,
        );
        pub fn c_Matrix4x4_FromArrayDoubleD3D(out: *mut Matrix, input: *const [[f64; 4]; 4]);
        pub fn c_Matrix4x4_ToArrayFloatGL(input: *const Matrix, out: *mut Matrix);
        pub fn c_Matrix4x4_FromArrayFloatGL(out: *mut Matrix, input: *const Matrix);
        pub fn c_Matrix4x4_FromArrayFloatD3D(out: *mut Matrix, input: *const Matrix);
        pub fn c_Matrix4x4_ToArray12FloatGL(input: *const Matrix, out: *mut [Vec3; 4]);
        pub fn c_Matrix4x4_FromArray12FloatGL(out: *mut Matrix, input: *const [Vec3; 4]);
        pub fn c_Matrix4x4_ToArray12FloatD3D(input: *const Matrix, out: *mut [Vec4; 3]);
        pub fn c_Matrix4x4_FromArray12FloatD3D(out: *mut Matrix, input: *const [Vec4; 3]);
        pub fn c_Matrix4x4_FromOriginQuat(
            out: *mut Matrix,
            ox: f64,
            oy: f64,
            oz: f64,
            x: f64,
            y: f64,
            z: f64,
            w: f64,
        );
        pub fn c_Matrix4x4_FromDoom3Joint(
            out: *mut Matrix,
            ox: f64,
            oy: f64,
            oz: f64,
            x: f64,
            y: f64,
            z: f64,
        );
        pub fn c_Matrix4x4_FromBonePose7s(
            out: *mut Matrix,
            originscale: f32,
            pose7s: *const BonePose,
        );
        pub fn c_Matrix4x4_ToBonePose7s(
            m: *const Matrix,
            origininvscale: f32,
            pose7s: *mut BonePose,
        );
        pub fn c_Matrix4x4_Transform(input: *const Matrix, v: *const Vec3, out: *mut Vec3);
        pub fn c_Matrix4x4_Transform4(input: *const Matrix, v: *const Vec4, out: *mut Vec4);
        pub fn c_Matrix4x4_Transform3x3(input: *const Matrix, v: *const Vec3, out: *mut Vec3);
        pub fn c_Matrix4x4_TransformPositivePlane(
            input: *const Matrix,
            x: f32,
            y: f32,
            z: f32,
            d: f32,
            o: *mut Vec4,
        );
        pub fn c_Matrix4x4_TransformStandardPlane(
            input: *const Matrix,
            x: f32,
            y: f32,
            z: f32,
            d: f32,
            o: *mut Vec4,
        );
        pub fn c_Matrix4x4_ConcatTranslate(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_ConcatRotate(out: *mut Matrix, angle: f64, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_ConcatScale(out: *mut Matrix, x: f64);
        pub fn c_Matrix4x4_ConcatScale3(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_OriginFromMatrix(input: *const Matrix, out: *mut Vec3);
        pub fn c_Matrix4x4_ScaleFromMatrix(input: *const Matrix) -> f64;
        pub fn c_Matrix4x4_SetOrigin(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_AdjustOrigin(out: *mut Matrix, x: f64, y: f64, z: f64);
        pub fn c_Matrix4x4_Scale(out: *mut Matrix, rotatescale: f64, originscale: f64);
        pub fn c_Matrix4x4_Abs(out: *mut Matrix);
    }
}

/// `mdfour.c`
pub mod mdfour {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_mdfour(out: *mut u8, input: *const u8, n: c_int);
        pub fn c_Com_BlockChecksum(buffer: *mut c_void, length: c_int) -> c_uint;
        pub fn c_Com_BlockFullChecksum(buffer: *mut c_void, len: c_int, outbuf: *mut u8);
    }
}

/// `mod_skeletal_animatevertices_generic.c` and
/// `mod_skeletal_animatevertices_sse.c`
pub mod mod_skeletal {
    use super::*;
    use dp_ffi::mod_skeletal::{FrameBlend, Skeleton};
    use dp_ffi::model::Model;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_Skeletal_AnimateVertices_Generic(
            model: *const Model,
            frameblend: *const FrameBlend,
            skeleton: *const Skeleton,
            vertex3f: *mut [f32; 3],
            normal3f: *mut [f32; 3],
            svector3f: *mut [f32; 3],
            tvector3f: *mut [f32; 3],
        );
        pub fn c_Mod_Skeletal_AnimateVertices_SSE(
            model: *const Model,
            frameblend: *const FrameBlend,
            skeleton: *const Skeleton,
            vertex3f: *mut [f32; 3],
            normal3f: *mut [f32; 3],
            svector3f: *mut [f32; 3],
            tvector3f: *mut [f32; 3],
        );
        /// Changes the settings for tests of bones, for both versions.
        pub fn oracle_debug_bone(bone: c_int, component: c_int, value: f32, scale: *const f32);
        /// Like `oracle_model_layout`.
        pub fn oracle_skeletal_layout(out: *mut usize) -> usize;
    }
}

/// `polygon.c`
pub mod polygon {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_PolygonF_QuadForPlane(
            out: *mut f32,
            nx: f32,
            ny: f32,
            nz: f32,
            dist: f32,
            size: f32,
        );
        pub fn c_PolygonF_Clip(
            n: c_int,
            points: *const f32,
            nx: f32,
            ny: f32,
            nz: f32,
            dist: f32,
            epsilon: f32,
            max: c_int,
            out: *mut f32,
        ) -> c_int;
        pub fn c_PolygonF_Divide(
            n: c_int,
            points: *const f32,
            nx: f32,
            ny: f32,
            nz: f32,
            dist: f32,
            epsilon: f32,
            front_max: c_int,
            front: *mut f32,
            front_count: *mut c_int,
            back_max: c_int,
            back: *mut f32,
            back_count: *mut c_int,
            on_count: *mut c_int,
        );
        pub fn c_PolygonD_QuadForPlane(
            out: *mut f64,
            nx: f64,
            ny: f64,
            nz: f64,
            dist: f64,
            size: f64,
        );
        pub fn c_PolygonD_Clip(
            n: c_int,
            points: *const f64,
            nx: f64,
            ny: f64,
            nz: f64,
            dist: f64,
            epsilon: f64,
            max: c_int,
            out: *mut f64,
        ) -> c_int;
        pub fn c_PolygonD_Divide(
            n: c_int,
            points: *const f64,
            nx: f64,
            ny: f64,
            nz: f64,
            dist: f64,
            epsilon: f64,
            front_max: c_int,
            front: *mut f64,
            front_count: *mut c_int,
            back_max: c_int,
            back: *mut f64,
            back_count: *mut c_int,
            on_count: *mut c_int,
        );
    }
}

/// `portals.c`
pub mod portals {
    use super::*;
    use dp_ffi::model::{MapPlane, Model};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Portal_Visibility(
            model: *const Model,
            eye: *const [f32; 3],
            leaflist: *mut c_int,
            leafpvs: *mut u8,
            numleafs: *mut c_int,
            surfacelist: *mut c_int,
            surfacepvs: *mut u8,
            numsurfaces: *mut c_int,
            frustumplanes: *const MapPlane,
            numfrustumplanes: c_int,
            exact: c_int,
            boxmins: *const [f32; 3],
            boxmaxs: *const [f32; 3],
            updateleafsmins: *mut [f32; 3],
            updateleafsmaxs: *mut [f32; 3],
            shadowtrispvs: *mut u8,
            lighttrispvs: *mut u8,
            visitingleafpvs: *mut u8,
        );
        /// `sizeof` and `offsetof` values from the C headers, in the order that the
        /// test lists them. Returns how many there are.
        pub fn oracle_model_layout(out: *mut usize) -> usize;
        /// `sizeof(model_t)`, which is more than the Rust structure has.
        pub fn oracle_model_size() -> usize;
    }
}

/// `protocol.c`
pub mod protocol {
    use super::*;
    use dp_ffi::server::Client;
    use dp_net::stats::COUNT;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Protocol_EnumForName(s: *const c_char) -> c_int;
        pub fn c_Protocol_NameForEnum(p: c_int) -> *const c_char;
        pub fn c_Protocol_EnumForNumber(n: c_int) -> c_int;
        pub fn c_Protocol_NumberForEnum(p: c_int) -> c_int;
        pub fn c_Protocol_Names(buffer: *mut c_char, buffersize: usize);
        pub fn c_Protocol_UpdateClientStats(stats: *const [c_int; COUNT]);
        pub fn c_Protocol_WriteStatsReliable();

        /// Sets the protocol of the server, for all threads.
        pub fn oracle_set_protocol(protocol: c_int);
        /// A client with a connection, whose message has some space.
        pub fn oracle_client(message_size: c_int, overflow: bool) -> *mut Client;
        pub fn oracle_free_client(client: *mut Client);
        /// Sets the client that the server is working on, for all threads.
        pub fn oracle_use_client(client: *mut Client);
        /// The sizes and offsets of the parts that Rust knows, and the numbers of the
        /// stats that are sent reliably. Returns how many.
        pub fn oracle_server_layout(out: *mut usize) -> usize;
    }
}

/// `sv_ents4.c`
pub mod sv_ents4 {
    use super::*;
    use dp_ffi::database4::Database;
    use dp_ffi::message::Message;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        /// This reads one state more than `numstates` says.
        pub fn c_EntityFrame4_WriteFrame(
            msg: *mut Message,
            maxsize: c_int,
            d: *mut Database,
            numstates: c_int,
            states: *const *const EntityState,
        ) -> bool;

        /// The size of a database, and places in it. Returns how many numbers.
        pub fn oracle_database4_layout(out: *mut usize) -> usize;
    }
}

/// `sv_ents_nq.c`
pub mod sv_ents_nq {
    use super::*;
    use dp_ffi::message::Message;
    use dp_ffi::program::Program;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrameQuake_WriteFrame(
            msg: *mut Message,
            maxsize: c_int,
            numstates: c_int,
            states: *const *const EntityState,
        ) -> bool;

        /// Makes a program from `oracle_program` the one of the server, for all threads.
        pub fn oracle_use_program(program: *const Program);
        /// Sets the function `SendEntity`, the class (0, 1 or 9) and the baseline of an
        /// entity in the server's program.
        pub fn oracle_set_entity(
            number: c_int,
            send: c_int,
            class: c_int,
            baseline: *const EntityState,
        );
        /// Which program is the server's, and more places in programs and entities.
        /// Returns how many.
        pub fn oracle_server_program_layout(out: *mut usize) -> usize;
    }
}

/// `svbsp.c`
pub mod svbsp {
    use super::*;
    use dp_ffi::svbsp::{FragmentCallback, SvBsp};
    use dp_geometry::shadow::Node;
    use std::ffi::c_void;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SVBSP_Init(b: *mut SvBsp, origin: *const f32, maxnodes: c_int, nodes: *mut Node);
        pub fn c_SVBSP_AddPolygon(
            b: *mut SvBsp,
            numpoints: c_int,
            points: *const f32,
            insertoccluder: c_int,
            callback: Option<FragmentCallback>,
            pointer: *mut c_void,
            number: c_int,
        ) -> c_int;
    }
}

/// `utf8lib.c`
pub mod utf8lib {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        /// The setting, as a `cvar_t`.
        pub static c_utf8_enable: u8;
        pub static c_u8_quake2utf8map: [c_int; 256];
        pub fn c_u8_Init();
        pub fn c_u8_strlen(text: *const c_char) -> usize;
        pub fn c_u8_strnlen(text: *const c_char, n: usize) -> usize;
        pub fn c_u8_bytelen(text: *const c_char, n: usize) -> usize;
        pub fn c_u8_byteofs(text: *const c_char, i: usize, len: *mut usize) -> c_int;
        pub fn c_u8_charidx(text: *const c_char, i: usize, len: *mut usize) -> c_int;
        pub fn c_u8_prevbyte(text: *const c_char, i: usize) -> usize;
        pub fn c_u8_getchar_utf8_enabled(text: *const c_char, end: *mut *const c_char) -> c_int;
        pub fn c_u8_getnchar_utf8_enabled(
            text: *const c_char,
            end: *mut *const c_char,
            maxlen: usize,
        ) -> c_int;
        pub fn c_u8_fromchar(w: c_int, to: *mut c_char, maxlen: usize) -> c_int;
        pub fn c_u8_encodech(ch: c_int, l: *mut usize, buf16: *mut c_char) -> *mut c_char;
        pub fn c_u8_COM_StringLengthNoColors(
            text: *const c_char,
            size: usize,
            valid: *mut bool,
        ) -> usize;
        pub fn c_u8_strpad(
            out: *mut c_char,
            outsize: usize,
            text: *const c_char,
            leftalign: bool,
            minwidth: usize,
            maxwidth: usize,
        ) -> usize;
        pub fn c_u8_strpad_colorcodes(
            out: *mut c_char,
            outsize: usize,
            text: *const c_char,
            leftalign: bool,
            minwidth: usize,
            maxwidth: usize,
        ) -> usize;
        pub fn c_u8_toupper(ch: c_int) -> c_int;
        pub fn c_u8_tolower(ch: c_int) -> c_int;
        #[cfg(windows)]
        pub fn c_towtf8(wstr: *const u16, wlen: c_int, str: *mut c_char, maxlen: c_int) -> c_int;
        #[cfg(windows)]
        pub fn c_fromwtf8(str: *const c_char, len: c_int, wstr: *mut u16, maxwlen: c_int) -> c_int;
        #[cfg(windows)]
        pub fn c_wstrlen(wstr: *const u16) -> c_int;
        /// Changes a `cvar_t`.
        pub fn oracle_change_setting(setting: *mut c_void, value: c_int);
        /// Compares two of them.
        pub fn oracle_same_setting(a: *const c_void, b: *const c_void) -> bool;
        /// `sizeof(cvar_t)`.
        pub fn oracle_setting_size() -> usize;
    }

    /// Turns UTF-8 on or off for both versions.
    ///
    /// # Safety
    ///
    /// No other thread may use either of them.
    pub unsafe fn enable_utf8(on: bool) {
        for setting in settings() {
            // SAFETY: both can be changed, and the caller guarantees that nothing
            // reads them.
            unsafe { oracle_change_setting(setting, on.into()) };
        }
    }

    /// The setting `utf8_enable` of the C and the Rust version.
    pub fn settings() -> [*mut c_void; 2] {
        [
            (&raw const c_utf8_enable).cast_mut().cast(),
            (&raw const dp_ffi::utf8lib::utf8_enable).cast_mut().cast(),
        ]
    }
}

/// What the code under test printed on the console of `engine.c` since the last
/// call.
pub fn console() -> Vec<u8> {
    unsafe extern "C" {
        fn oracle_console(length: *mut usize) -> *const u8;
    }
    let mut length = 0;
    // SAFETY: returns `length` bytes that stay valid until the next print, and
    // each thread has its own.
    unsafe { std::slice::from_raw_parts(oracle_console(&mut length), length) }.to_vec()
}

/// `wad.c`
pub mod wad {
    use super::*;
    use dp_ffi::wad::Buffer;
    use dp_image::palette::Bgra;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_W_UnloadAll();
        pub fn c_W_GetLumpName(name: *const c_char, returnfilesize: *mut i64) -> *const u8;
        pub fn c_W_LoadTextureWadFile(filename: *mut c_char, complain: c_int);
        pub fn c_W_ConvertWAD3TextureBGRA(sb: *mut Buffer) -> *mut Bgra;
        pub fn c_W_GetTextureBGRA(name: *mut c_char) -> *mut Bgra;
        /// The size of the last image, for both versions.
        pub static mut image_width: c_int;
        pub static mut image_height: c_int;
        /// How many files this thread has open.
        pub fn oracle_open_files() -> c_int;
        /// Frees what the functions here return. The last two are for messages.
        pub fn _Mem_Free(data: *mut c_void, filename: *const c_char, line: c_int);
    }
}

/// `world.c`, and helpers to make programs with entities.
pub mod world {
    use super::*;
    use dp_ffi::program::{Entity, Program};
    use dp_ffi::world::World;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_World_PrintAreaStats(world: *mut World, worldname: *const c_char);
        pub fn c_World_SetSize(
            world: *mut World,
            filename: *const c_char,
            mins: *const Vec3,
            maxs: *const Vec3,
            prog: *mut Program,
        );
        pub fn c_World_UnlinkAll(world: *mut World);
        pub fn c_World_UnlinkEdict(ent: *mut Entity);
        pub fn c_World_EntitiesInBox(
            world: *mut World,
            requestmins: *const Vec3,
            requestmaxs: *const Vec3,
            maxlist: c_int,
            list: *mut *mut Entity,
        ) -> c_int;
        pub fn c_World_LinkEdict(
            world: *mut World,
            ent: *mut Entity,
            mins: *const Vec3,
            maxs: *const Vec3,
            link_solid_not: bool,
        );

        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_world_layout(out: *mut usize) -> usize;
        /// The setting `sv_areagrid_mingridsize`, for both versions.
        pub fn oracle_set_cell_size(value: f32);
        /// A program with some entities that have four fields, the last is `solid`.
        pub fn oracle_program(count: c_int) -> *mut Program;
        pub fn oracle_free_program(program: *mut Program);
        /// A world that isn't ready yet.
        pub fn oracle_world() -> *mut World;
        pub fn oracle_free_world(world: *mut World);
    }
}

/// `meshqueue.c`
pub mod meshqueue {
    use super::*;
    use dp_ffi::meshqueue::Draw;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_MeshQueue_BeginScene();
        pub fn c_R_MeshQueue_AddTransparent(
            category: c_int,
            center: *const Vec3,
            callback: Draw,
            ent: *const c_void,
            surfacenumber: c_int,
            rtlight: *const c_void,
        );
        pub fn c_R_MeshQueue_RenderTransparent();
        /// Changes the settings `r_transparent_*`, for both versions.
        pub fn oracle_set_sorting(planar: c_int, size: c_int, nearest: c_int, farthest: c_int);
        /// Changes the place and direction of the viewer, for both versions.
        pub fn oracle_set_view(origin: *const Vec3, forward: *const Vec3);
        /// Calls a function. Returns whether it raised `Host_Error`.
        pub fn oracle_catch_call(call: unsafe extern "C" fn()) -> bool;
        /// Leaves the function that [`oracle_catch_call`] called.
        pub fn Host_Error(error: *const c_char, ...) -> !;
        /// Offsets and constants from the C headers. Returns how many.
        pub fn oracle_queue_layout(out: *mut usize) -> usize;
    }
}

/// Files, the program's arguments and settings, made up by a test.
pub mod files {
    use super::*;
    use std::ffi::CStr;
    #[allow(missing_docs)]
    unsafe extern "C" {
        /// Adds or replaces one for this thread, or removes it if `data` is null.
        pub fn oracle_set_file(name: *const c_char, data: *const u8, size: usize);
        /// The program's arguments. The list has to end with a null pointer.
        pub fn oracle_set_arguments(count: c_int, arguments: *const *const c_char);
        /// Changes the text of a `cvar_t`.
        pub fn oracle_change_text(setting: *mut c_void, text: *const c_char);
    }

    /// Runs some code while this thread has these files.
    pub fn with_files<T>(files: &[(&CStr, Option<&[u8]>)], run: impl FnOnce() -> T) -> T {
        for (name, data) in files {
            let (data, size) = data.map_or((std::ptr::null(), 0), |d| (d.as_ptr(), d.len()));
            // SAFETY: a C string, and the data exists until it is removed below.
            unsafe { oracle_set_file(name.as_ptr(), data, size) };
        }
        let result = run();
        for (name, _) in files {
            // SAFETY: as above.
            unsafe { oracle_set_file(name.as_ptr(), std::ptr::null(), 0) };
        }
        result
    }
}

/// The functions of `prvm_cmds.c` for lists of texts.
pub mod prvm_cmds_buffers {
    use super::*;
    use dp_ffi::program::Program;
    use dp_ffi::text_list::TextList;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_BufStr_FindCreateReplace(
            prog: *mut Program,
            bufindex: c_int,
            flags: c_uint,
            format: *const c_char,
        ) -> *mut TextList;
        pub fn c_BufStr_Set(
            prog: *mut Program,
            list: *mut TextList,
            index: c_int,
            text: *const c_char,
        );
        pub fn c_BufStr_Del(prog: *mut Program, list: *mut TextList);
        pub fn c_BufStr_Flush(prog: *mut Program);
        pub fn c_VM_buf_copy(prog: *mut Program);
        pub fn c_VM_buf_create(prog: *mut Program);
        pub fn c_VM_buf_cvarlist(prog: *mut Program);
        pub fn c_VM_buf_del(prog: *mut Program);
        pub fn c_VM_buf_getsize(prog: *mut Program);
        pub fn c_VM_buf_implode(prog: *mut Program);
        pub fn c_VM_buf_loadfile(prog: *mut Program);
        pub fn c_VM_buf_sort(prog: *mut Program);
        pub fn c_VM_buf_writefile(prog: *mut Program);
        pub fn c_VM_bufstr_add(prog: *mut Program);
        pub fn c_VM_bufstr_find(prog: *mut Program);
        pub fn c_VM_bufstr_free(prog: *mut Program);
        pub fn c_VM_bufstr_get(prog: *mut Program);
        pub fn c_VM_bufstr_set(prog: *mut Program);
        pub fn c_VM_matchpattern(prog: *mut Program);

        /// Prepares a program, which has these global variables, for lists of texts.
        pub fn oracle_start_lists(prog: *mut Program, globals: *mut f32);
        /// Prints all lists of a program.
        pub fn oracle_print_lists(prog: *mut Program);
        /// Makes a file for the functions that open one.
        pub fn oracle_set_file(name: *const c_char, data: *const u8, size: usize);
        /// What was written to files since the last call.
        pub fn oracle_written(length: *mut usize) -> *const u8;
        /// How many files are open.
        pub fn oracle_open_files() -> c_int;
        /// Changes whether more messages are printed.
        pub fn oracle_set_checks(value: c_int);
    }
}

/// The functions of `prvm_edict.c` for the texts of QuakeC programs.
pub mod prvm_edict_strings {
    use super::*;
    use dp_ffi::program::Program;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_PRVM_GetString(prog: *mut Program, num: c_int) -> *const c_char;
        pub fn c_PRVM_ChangeEngineString(
            prog: *mut Program,
            i: c_int,
            s: *const c_char,
        ) -> *const c_char;
        pub fn c_PRVM_SetEngineString(prog: *mut Program, s: *const c_char) -> c_int;
        pub fn c_PRVM_SetTempString(prog: *mut Program, s: *const c_char, slen: usize) -> c_int;
        pub fn c_PRVM_AllocString(
            prog: *mut Program,
            bufferlength: usize,
            pointer: *mut *mut c_char,
        ) -> c_int;
        pub fn c_PRVM_FreeString(prog: *mut Program, num: c_int);

        /// Like `oracle_model_layout`.
        pub fn oracle_text_layout(out: *mut usize) -> usize;
        /// How many blocks of memory this thread has.
        pub fn oracle_allocations() -> c_int;
        /// The memory pool for programs.
        pub fn oracle_pool() -> *mut c_void;
        /// Calls a function that may leave with [`Host_Error`]. Returns whether it did.
        pub fn oracle_catch_call(call: unsafe extern "C" fn()) -> bool;
        /// What the last error said.
        pub fn oracle_error() -> *const c_char;
        /// Makes the program of the server, the client or the menu an empty one.
        pub fn oracle_fresh_program(number: c_int) -> *mut Program;
        /// Prints and leaves with an error.
        pub fn Host_Error(format: *const c_char, ...) -> !;
        /// Whether both versions print wrong numbers, and much more for developers.
        pub fn oracle_text_settings(debug: bool, insane: bool);
    }
}

/// The functions of `prvm_edict.c` that load QuakeC programs, and find what they have forgotten.
pub mod prvm_edict_loader {
    use super::*;
    use dp_ffi::cvar::{Setting, Settings};
    use dp_ffi::program::Program;
    use dp_ffi::prvm_edict::Required;

    /// A function that checks a program.
    pub type Check = unsafe extern "C" fn(*mut Program, *const c_char);

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static mut c_prvm_prog_list: [Program; 3];
        pub static c_prvm_type_size: [c_int; 8];
        pub static c_prvm_badvalue: [f32; 3];
        pub static mut c_prvm_runawaycheck: bool;
        pub static mut c_prvm_language: Setting;
        pub static mut c_prvm_leaktest: Setting;
        pub static mut c_prvm_leaktest_follow_targetname: Setting;
        pub static mut c_prvm_leaktest_ignore_classnames: Setting;
        pub static mut c_prvm_garbagecollection_enable: Setting;
        pub static mut c_prvm_garbagecollection_notify: Setting;
        pub static mut c_prvm_garbagecollection_scan_limit: Setting;
        pub static mut c_prvm_garbagecollection_strings: Setting;

        pub fn c_PRVM_Init();
        pub fn c_PRVM_Prog_Init(prog: *mut Program, cmd: *mut c_void);
        pub fn c_PRVM_Prog_Reset(prog: *mut Program);
        pub fn c_PRVM_Prog_Load(
            prog: *mut Program,
            filename: *const c_char,
            data: *mut u8,
            size: i64,
            check: Check,
            numrequiredfields: c_int,
            required_field: *const Required,
            numrequiredglobals: c_int,
            required_global: *const Required,
        );
        pub fn c_PRVM_MEM_IncreaseEdicts(prog: *mut Program);
        pub fn c_PRVM_GarbageCollection(prog: *mut Program);
        pub fn c_PRVM_EDICT_NUM_ERROR(
            prog: *mut Program,
            n: c_uint,
            filename: *const c_char,
            fileline: c_int,
        ) -> c_uint;

        /// Starts a test at this time, with frames that take that long.
        pub fn oracle_loader_start(now: f64, frametime: f32);
        // What C (0) and Rust (1) use.
        pub fn oracle_loader_console(version: c_int) -> *mut c_void;
        pub fn oracle_loader_settings(version: c_int) -> *mut Settings;
        pub fn oracle_loader_pool(version: c_int) -> *mut c_void;
        pub fn oracle_program_memory(version: c_int, bytes: *mut usize, release: bool) -> usize;
        /// Prints everything of a program.
        pub fn oracle_print_program(prog: *const Program);
        pub fn oracle_print_loader_settings(version: c_int);
        /// Prints the settings of the virtual machine, and whether they are known.
        pub fn oracle_print_machine_settings(version: c_int);
        /// A function that checks programs, and what it does.
        pub fn oracle_check_program(prog: *mut Program, filename: *const c_char);
        pub fn oracle_loader_check(flag: c_int, refuse: bool);
        /// Only prints.
        pub fn oracle_program_event(prog: *mut Program);
        /// Makes texts and entities, as if the program had run.
        pub fn oracle_fill_program(prog: *mut Program, seed: c_uint, wild: bool);
        /// Runs the 20 commands that were added last, without any words after their names.
        pub fn oracle_run_commands();
    }
}

/// The functions of `prvm_edict.c` for entities and global variables.
pub mod prvm_edict_entities {
    use super::*;
    use dp_ffi::program::{Definition, Entity, Function, Program, Value};
    use dp_ffi::prvm_edict::*;

    functions! {
        c_PRVM_ED_FindFieldOffset PRVM_ED_FindFieldOffset(prog: *mut Program, field: *const c_char) -> c_int;
        c_PRVM_ED_FindGlobalOffset PRVM_ED_FindGlobalOffset(prog: *mut Program, global: *const c_char) -> c_int;
        c_PRVM_ED_FindFunctionOffset PRVM_ED_FindFunctionOffset(prog: *mut Program, function: *const c_char) -> c_uint;
        c_PRVM_ProgFromString PRVM_ProgFromString(str: *const c_char) -> *mut Program;
        c_PRVM_FriendlyProgFromString PRVM_FriendlyProgFromString(str: *const c_char) -> *mut Program;
        c_PRVM_ED_ClearEdict PRVM_ED_ClearEdict(prog: *mut Program, e: *mut Entity);
        c_PRVM_AllocationOrigin PRVM_AllocationOrigin(prog: *mut Program) -> *const c_char;
        c_PRVM_ED_CanAlloc PRVM_ED_CanAlloc(prog: *mut Program, e: *mut Entity) -> bool;
        c_PRVM_ED_Alloc PRVM_ED_Alloc(prog: *mut Program) -> *mut Entity;
        c_PRVM_ED_Free PRVM_ED_Free(prog: *mut Program, ed: *mut Entity);
        c_PRVM_ED_FieldAtOfs PRVM_ED_FieldAtOfs(prog: *mut Program, ofs: c_uint) -> *mut Definition;
        c_PRVM_ED_FindField PRVM_ED_FindField(prog: *mut Program, name: *const c_char) -> *mut Definition;
        c_PRVM_ED_FindGlobal PRVM_ED_FindGlobal(prog: *mut Program, name: *const c_char) -> *mut Definition;
        c_PRVM_ED_FindGlobalEval PRVM_ED_FindGlobalEval(prog: *mut Program, name: *const c_char) -> *mut Value;
        c_PRVM_ED_FindFunction PRVM_ED_FindFunction(prog: *mut Program, name: *const c_char) -> *mut Function;
        c_PRVM_UglyValueString PRVM_UglyValueString(prog: *mut Program, r#type: c_uint, val: *mut Value, line: *mut c_char, linelength: usize) -> *mut c_char;
        c_PRVM_GlobalString PRVM_GlobalString(prog: *mut Program, ofs: c_int, line: *mut c_char, linelength: usize) -> *mut c_char;
        c_PRVM_GlobalStringNoContents PRVM_GlobalStringNoContents(prog: *mut Program, ofs: c_int, line: *mut c_char, linelength: usize) -> *mut c_char;
        c_PRVM_ED_Print PRVM_ED_Print(prog: *mut Program, ed: *mut Entity, wildcard_fieldname: *const c_char);
        c_PRVM_ED_Write PRVM_ED_Write(prog: *mut Program, f: *mut c_void, ed: *mut Entity);
        c_PRVM_ED_PrintNum PRVM_ED_PrintNum(prog: *mut Program, ent: c_int, wildcard_fieldname: *const c_char);
        c_PRVM_ED_WriteGlobals PRVM_ED_WriteGlobals(prog: *mut Program, f: *mut c_void);
        c_PRVM_ED_ParseGlobals PRVM_ED_ParseGlobals(prog: *mut Program, data: *const c_char);
        c_PRVM_ED_ParseEpair PRVM_ED_ParseEpair(prog: *mut Program, ent: *mut Entity, key: *mut Definition, s: *const c_char, parsebackslash: bool) -> bool;
        c_PRVM_ED_ParseEdict PRVM_ED_ParseEdict(prog: *mut Program, data: *const c_char, ent: *mut Entity, saveload: bool) -> *const c_char;
        c_PRVM_ED_CallPrespawnFunction PRVM_ED_CallPrespawnFunction(prog: *mut Program, ent: *mut Entity);
        c_PRVM_ED_CallSpawnFunction PRVM_ED_CallSpawnFunction(prog: *mut Program, ent: *mut Entity, data: *const c_char, start: *const c_char) -> bool;
        c_PRVM_ED_CallPostspawnFunction PRVM_ED_CallPostspawnFunction(prog: *mut Program, ent: *mut Entity);
        c_PRVM_ED_LoadFromFile PRVM_ED_LoadFromFile(prog: *mut Program, data: *const c_char);
        c_PRVM_Breakpoint PRVM_Breakpoint(prog: *mut Program, stack_index: c_int, text: *const c_char);
        c_PRVM_Watchpoint PRVM_Watchpoint(prog: *mut Program, stack_index: c_int, text: *const c_char, r#type: c_uint, o: *mut Value, n: *mut Value);
        c_PRVM_UpdateBreakpoints PRVM_UpdateBreakpoints(prog: *mut Program);
        c_PRVM_ED_PrintEdicts_f PRVM_ED_PrintEdicts_f(cmd: *mut c_void);
        c_PRVM_ED_PrintEdict_f PRVM_ED_PrintEdict_f(cmd: *mut c_void);
        c_PRVM_ED_Count_f PRVM_ED_Count_f(cmd: *mut c_void);
        c_PRVM_GameCommand_Server_f PRVM_GameCommand_Server_f(cmd: *mut c_void);
        c_PRVM_GameCommand_Client_f PRVM_GameCommand_Client_f(cmd: *mut c_void);
        c_PRVM_GameCommand_Menu_f PRVM_GameCommand_Menu_f(cmd: *mut c_void);
        c_PRVM_ED_EdictGet_f PRVM_ED_EdictGet_f(cmd: *mut c_void);
        c_PRVM_ED_GlobalGet_f PRVM_ED_GlobalGet_f(cmd: *mut c_void);
        c_PRVM_ED_EdictSet_f PRVM_ED_EdictSet_f(cmd: *mut c_void);
        c_PRVM_Fields_f PRVM_Fields_f(cmd: *mut c_void);
        c_PRVM_Globals_f PRVM_Globals_f(cmd: *mut c_void);
        c_PRVM_Global_f PRVM_Global_f(cmd: *mut c_void);
        c_PRVM_GlobalSet_f PRVM_GlobalSet_f(cmd: *mut c_void);
        c_PRVM_Breakpoint_f PRVM_Breakpoint_f(cmd: *mut c_void);
        c_PRVM_GlobalWatchpoint_f PRVM_GlobalWatchpoint_f(cmd: *mut c_void);
        c_PRVM_EdictWatchpoint_f PRVM_EdictWatchpoint_f(cmd: *mut c_void);
    }

    /// `entitygame_t` in `engine.c`, a program that a test has made up.
    #[repr(C)]
    #[derive(Debug)]
    pub struct Game {
        /// The texts of the program.
        pub strings: *const c_char,
        /// How long they are.
        pub strings_size: c_int,
        /// The fields of entities.
        pub fields: *mut Definition,
        /// How many there are.
        pub field_count: c_int,
        /// The global variables.
        pub globals: *mut Definition,
        /// How many have a name.
        pub global_count: c_int,
        /// The functions. The first one is nothing.
        pub functions: *mut Function,
        /// How many there are.
        pub function_count: c_int,
        /// How many numbers an entity has.
        pub entity_size: c_int,
        /// How many numbers the global variables have, 64 at most.
        pub globals_size: c_int,
        /// How many entities are in use, have memory, can exist, and are always in use.
        pub entities: [c_int; 4],
        /// Where the class of an entity is.
        pub class_name: c_int,
        /// The variable that says whether names of functions need a prefix.
        pub prefix: c_int,
        /// `GameCommand`, and the functions that are called if there is none for an entity,
        /// after, and before that.
        pub known: [c_int; 4],
        /// How many functions wait, up to 4.
        pub depth: c_int,
        /// For what the functions do.
        pub seed: c_uint,
        /// Whether the program looks for leaks.
        pub leaks: bool,
        /// Whether some functions fail.
        pub errors: bool,
        /// Whether the next entity is the world.
        pub world: bool,
        /// The functions of the version that runs.
        pub make: unsafe extern "C" fn(*mut Program) -> *mut Entity,
        /// The other one.
        pub remove: unsafe extern "C" fn(*mut Program, *mut Entity),
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        /// Like `oracle_model_layout`.
        pub fn oracle_definition_layout(out: *mut usize) -> usize;
        /// Prepares a program. Its functions do random things.
        pub fn oracle_entity_game(number: c_int, game: *const Game) -> *mut Program;
        /// From now on they do nothing.
        pub fn oracle_quiet_entities();
        pub fn oracle_entity_settings(
            realtime: f64,
            time: f64,
            developer: c_int,
            parsing: c_int,
            dump: bool,
            startup: f32,
            never: bool,
            noescapes: *const c_char,
        );
        /// A command with these words. Without any, there is only one setting afterwards.
        pub fn oracle_entity_command(
            argc: c_int,
            argv: *const *const c_char,
            args: *const c_char,
        ) -> *mut c_void;
        /// Prints everything about a program's entities and variables.
        pub fn oracle_print_entities(prog: *const Program);
        /// Calls a function that may leave with an error. Returns whether it did.
        pub fn oracle_catch_call(call: unsafe extern "C" fn()) -> bool;
        /// What the last error said.
        pub fn oracle_error() -> *const c_char;
        /// What was written to files since the last call.
        pub fn oracle_written(length: *mut usize) -> *const u8;
    }
}

/// What finds places in a map, in `model_brush.c`.
pub mod model_brush_bsp {
    use super::*;
    use dp_ffi::model::{Leaf, Model};
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_BSP_PointInLeaf(model: *mut Model, p: *const Vec3) -> *const Leaf;
        pub fn c_Mod_Q1BSP_AmbientSoundLevelsForPoint(
            model: *mut Model,
            p: *const Vec3,
            out: *mut u8,
            outsize: c_int,
        );
        pub fn c_Mod_BSP_FindBoxClusters(
            model: *mut Model,
            mins: *const Vec3,
            maxs: *const Vec3,
            maxclusters: c_int,
            clusterlist: *mut c_int,
        ) -> c_int;
        pub fn c_Mod_BSP_BoxTouchingPVS(
            model: *mut Model,
            pvs: *const u8,
            mins: *const Vec3,
            maxs: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_BSP_BoxTouchingLeafPVS(
            model: *mut Model,
            pvs: *const u8,
            mins: *const Vec3,
            maxs: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_BSP_BoxTouchingVisibleLeafs(
            model: *mut Model,
            visibleleafs: *const u8,
            mins: *const Vec3,
            maxs: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_BSP_FindNonSolidLocation(
            model: *mut Model,
            in_: *const Vec3,
            out: *mut Vec3,
            radius: f32,
        );
        pub fn c_Mod_BSP_GetPVS(model: *mut Model, p: *const Vec3) -> *const u8;
        pub fn c_Mod_BSP_FatPVS(
            model: *mut Model,
            org: *const Vec3,
            radius: f32,
            pvsbuffer: *mut *mut u8,
            pool: *mut c_void,
            merge: bool,
        ) -> usize;
        pub fn c_Mod_Q3BSP_LightPoint(
            model: *mut Model,
            p: *const Vec3,
            ambientcolor: *mut Vec3,
            diffusecolor: *mut Vec3,
            diffusenormal: *mut Vec3,
        );
        pub fn c_Mod_Q3BSP_TraceLineOfSight(
            model: *mut Model,
            start: *const Vec3,
            end: *const Vec3,
            acceptmins: *const Vec3,
            acceptmaxs: *const Vec3,
        ) -> bool;

        /// Like `oracle_model_layout`.
        pub fn oracle_place_layout(out: *mut usize) -> usize;
        /// `r_novis`, `r_trippy` and `mod_q3bsp_tracelineofsight_brushes`, for both versions.
        pub fn oracle_place_settings(novis: c_int, trippy: c_int, brushes: c_int);
        /// Fills the table that both versions use for the direction of light.
        pub fn oracle_fill_sine();
        /// A memory pool.
        pub fn oracle_pool() -> *mut c_void;
        /// Frees memory from a pool.
        pub fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
        /// The number of blocks of memory that this thread has.
        pub fn oracle_allocations() -> c_int;
    }
}

/// Traces through maps of Quake 1, and light on their floors, in `model_brush.c`.
pub mod model_brush_hulls {
    use super::*;
    use dp_ffi::collision::{Surface, Trace};
    use dp_ffi::model::Model;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_Q1BSP_SuperContentsFromNativeContents(number: c_int) -> c_int;
        pub fn c_Mod_Q1BSP_NativeContentsFromSuperContents(contents: c_int) -> c_int;
        pub fn c_Mod_Q1BSP_TracePoint(
            model: *mut Model,
            frames: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
        );
        pub fn c_Mod_Q1BSP_TraceLine(
            model: *mut Model,
            frames: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            end: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
        );
        pub fn c_Mod_Q1BSP_TraceLineAgainstSurfaces(
            model: *mut Model,
            frames: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            end: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
        );
        pub fn c_Mod_Q1BSP_TraceBox(
            model: *mut Model,
            frames: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            mins: *const Vec3,
            maxs: *const Vec3,
            end: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
        );
        pub fn c_Mod_Q1BSP_PointSuperContents(
            model: *mut Model,
            frame: c_int,
            point: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_Q1BSP_TraceLineOfSight(
            model: *mut Model,
            start: *const Vec3,
            end: *const Vec3,
            acceptmins: *const Vec3,
            acceptmaxs: *const Vec3,
        ) -> bool;
        pub fn c_Mod_BSP_LightPoint(
            model: *mut Model,
            p: *const Vec3,
            ambientcolor: *mut Vec3,
            diffusecolor: *mut Vec3,
            diffusenormal: *mut Vec3,
        );
        pub fn c_Mod_Q1BSP_RoundUpToHullSize(
            model: *mut Model,
            inmins: *const Vec3,
            inmaxs: *const Vec3,
            outmins: *mut Vec3,
            outmaxs: *mut Vec3,
        );
        pub fn c_Collision_ClipTrace_Box(
            trace: *mut Trace,
            cmins: *const Vec3,
            cmaxs: *const Vec3,
            start: *const Vec3,
            mins: *const Vec3,
            maxs: *const Vec3,
            end: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
            contents: c_int,
            surface_flags: c_int,
            texture: Surface,
        );
        pub fn c_Collision_ClipTrace_Point(
            trace: *mut Trace,
            cmins: *const Vec3,
            cmaxs: *const Vec3,
            start: *const Vec3,
            solid: c_int,
            skipped: c_int,
            materials: c_int,
            contents: c_int,
            surface_flags: c_int,
            texture: Surface,
        );

        /// Memory from a pool.
        pub fn _Mem_Alloc(
            pool: *mut c_void,
            old: *mut c_void,
            size: usize,
            alignment: usize,
            file: *const c_char,
            line: c_int,
        ) -> *mut c_void;
        /// Like `oracle_model_layout`.
        pub fn oracle_hull_layout(out: *mut usize) -> usize;
        /// `mod_q1bsp_traceoutofsolid`, `mod_q1bsp_zero_hullsize_cutoff`,
        /// `sv_gameplayfix_q1bsptracelinereportstexture`, and how bright the 256 lights are, for both
        /// versions.
        pub fn oracle_hull_settings(
            out_of_solid: c_int,
            cutoff: f32,
            textures: c_int,
            brightness: *const f32,
        );
    }
}

/// What makes the search trees of a model, in `model_brush.c`.
pub mod model_brush_tree {
    use dp_ffi::model::{Bih, Model};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_MakeCollisionBIH(
            model: *mut Model,
            userendersurfaces: bool,
            out: *mut Bih,
        ) -> *mut Bih;
    }
}

/// The openings between the rooms of a map, in `model_brush.c`.
pub mod model_brush_portals {
    use dp_ffi::model::{Model, Node};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_BSP_LoadNodes_RecursiveSetParent(node: *mut Node, parent: *mut Node);
        pub fn c_Mod_BSP_MakePortals();
        /// Runs such a function for a model. Returns whether it ended with an error.
        pub fn oracle_run_loader(run: unsafe extern "C" fn(), model: *mut Model) -> bool;
    }
}

/// The loader of maps for Quake 3, in `model_brush.c`.
pub mod model_brush_quake3 {
    use super::*;
    use crate::model_alias::Load;
    use dp_ffi::model::Model;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_Q3BSP_Load(model: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_Q3BSP_SuperContentsFromNativeContents(contents: c_int) -> c_int;
        pub fn c_Mod_Q3BSP_NativeContentsFromSuperContents(contents: c_int) -> c_int;
        /// All settings, see `engine.c`.
        pub fn oracle_set_map_loader(values: *const f32);
        /// Loads a map into a cleared model. The models for its parts are in a list. Returns
        /// whether that ended with an error.
        pub fn oracle_load_map(
            load: Load,
            model: *mut Model,
            version: c_int,
            name: *const c_char,
            buffer: *mut c_void,
            end: *mut c_void,
            parts: *mut Model,
        ) -> bool;
        /// Which texture this is, or a negative number.
        pub fn oracle_map_texture(texture: *const c_void) -> c_int;
        /// See `engine.c`.
        pub fn oracle_map_layout(out: *mut usize) -> usize;
    }
}

/// The traces of `model_brush.c`.
pub mod model_brush_trace {
    use super::*;
    use dp_ffi::collision::{ColBrush, Trace};
    use dp_ffi::model::Model;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_CollisionBIH_TracePoint(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_TracePoint_Mesh(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_TraceLine(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            end: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_TraceLineAgainstSurfaces(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            end: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_TraceBrush(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            thisbrush_start: *mut ColBrush,
            thisbrush_end: *mut ColBrush,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_TraceBox(
            model: *mut Model,
            frameblend: *const c_void,
            skeleton: *const c_void,
            trace: *mut Trace,
            start: *const Vec3,
            boxmins: *const Vec3,
            boxmaxs: *const Vec3,
            end: *const Vec3,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        );
        pub fn c_Mod_CollisionBIH_PointSuperContents(
            model: *mut Model,
            frame: c_int,
            point: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_CollisionBIH_PointSuperContents_Mesh(
            model: *mut Model,
            frame: c_int,
            point: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_CollisionBIH_TraceLineOfSight(
            model: *mut Model,
            start: *const Vec3,
            end: *const Vec3,
            acceptmins: *const Vec3,
            acceptmaxs: *const Vec3,
        ) -> bool;

        /// Like `oracle_model_layout`.
        pub fn oracle_trace_layout(out: *mut usize) -> usize;
        /// Whether curved surfaces are solid, and boxes without a size are traced as lines,
        /// for both versions.
        pub fn oracle_trace_settings(curves: c_int, optimized: c_int);
    }
}

/// `model_alias.c`
pub mod model_alias {
    use super::*;
    use dp_ffi::mod_skeletal::{FrameBlend, Skeleton};
    use dp_ffi::model::{Model, Texture};
    use dp_ffi::skins::Skin;
    use dp_math::matrix::Matrix;
    use dp_math::vector::Transform;

    /// A function that loads a file: the model, and the start and end of the file.
    pub type Load = unsafe extern "C" fn(*mut Model, *mut c_void, *mut c_void);

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_AliasInit();
        pub fn c_Mod_IDP0_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_IDP2_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_IDP3_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_ZYMOTICMODEL_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_DARKPLACESMODEL_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_PSKMODEL_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_INTERQUAKEMODEL_Load(r#mod: *mut Model, buffer: *mut c_void, end: *mut c_void);
        pub fn c_Mod_BuildAliasSkinsFromSkinFiles(
            texture: *mut Texture,
            skins: *const Skin,
            mesh: *const c_char,
            material: *const c_char,
        );
        pub fn c_Mod_Skeletal_FreeBuffers();
        pub fn c_Mod_Skeletal_BuildTransforms(
            model: *const Model,
            frames: *const FrameBlend,
            skeleton: *const Skeleton,
            bones: *mut Transform,
            relative: *mut Transform,
        );
        pub fn c_Mod_Alias_GetTagMatrix(
            model: *const Model,
            frames: *const FrameBlend,
            skeleton: *const Skeleton,
            index: c_int,
            out: *mut Matrix,
        ) -> c_int;
        pub fn c_Mod_Alias_GetExtendedTagInfoForIndex(
            model: *const Model,
            skin: c_uint,
            frames: *const FrameBlend,
            skeleton: *const Skeleton,
            index: c_int,
            parent: *mut c_int,
            name: *mut *const c_char,
            local: *mut Matrix,
        ) -> c_int;
        pub fn c_Mod_Alias_GetTagIndexForName(
            model: *const Model,
            skin: c_uint,
            name: *const c_char,
        ) -> c_int;
        pub static c_mod_md3_sin: [f32; 320];
        // The settings, as `cvar_t`.
        pub static mut c_r_skeletal_debugbone: u8;
        pub static mut c_r_skeletal_debugbonecomponent: u8;
        pub static mut c_r_skeletal_debugbonevalue: u8;
        pub static mut c_r_skeletal_debugtranslatex: u8;
        pub static mut c_r_skeletal_debugtranslatey: u8;
        pub static mut c_r_skeletal_debugtranslatez: u8;
        pub static mut c_r_skeletal_use_sse: u8;
        pub static mut c_mod_alias_supporttagscale: u8;
        pub static mut c_mod_alias_force_animated: u8;

        /// Whether textures get smaller versions and glow, whether large triangles count more for
        /// normals, the names of models whose frames aren't mixed, whether to print more, how many of
        /// 8 images exist as files, and whether materials exist.
        pub fn oracle_set_aliases(
            mipmaps: c_int,
            fullbrights: c_int,
            by_area: c_int,
            unmixed: *const c_char,
            extra: c_int,
            replaced: c_uint,
            found: bool,
        );
        /// Changes only the text of a setting. The text must stay.
        pub fn oracle_change_text(variable: *mut c_void, text: *const c_char);
        /// Loads a file into a cleared model. Its memory belongs to pool 0 or 1. Returns whether that
        /// ended with an error.
        pub fn oracle_load_alias(
            load: Load,
            r#mod: *mut Model,
            version: c_int,
            name: *const c_char,
            buffer: *mut c_void,
            end: *mut c_void,
        ) -> bool;
        /// How many blocks and bytes a pool has. Can also free them.
        pub fn oracle_program_memory(version: c_int, bytes: *mut usize, release: bool) -> usize;
        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_alias_layout(out: *mut usize) -> usize;
    }
}

/// `model_sprite.c`
pub mod model_sprite {
    use super::*;
    use dp_ffi::model::Model;

    /// `Mod_IDSP_Load` and `Mod_IDS2_Load`: the model, and the start and end of the file.
    pub type Load = unsafe extern "C" fn(*mut Model, *mut c_void, *mut c_void);

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_SpriteInit();
        pub fn c_Mod_IDSP_Load(r#mod: *mut Model, buffer: *mut c_void, bufferend: *mut c_void);
        pub fn c_Mod_IDS2_Load(r#mod: *mut Model, buffer: *mut c_void, bufferend: *mut c_void);
        // The settings, as `cvar_t`.
        pub static mut c_r_mipsprites: u8;
        pub static mut c_r_labelsprites_scale: u8;
        pub static mut c_r_labelsprites_roundtopixels: u8;
        pub static mut c_r_overheadsprites_perspective: u8;
        pub static mut c_r_overheadsprites_pushback: u8;
        pub static mut c_r_overheadsprites_scalex: u8;
        pub static mut c_r_overheadsprites_scaley: u8;
        pub static mut c_r_track_sprites: u8;
        pub static mut c_r_track_sprites_flags: u8;
        pub static mut c_r_track_sprites_scalew: u8;
        pub static mut c_r_track_sprites_scaleh: u8;

        /// Changes the value of a `cvar_t`.
        pub fn oracle_change_setting(setting: *mut c_void, value: c_int);
        /// Whether two of them are the same.
        pub fn oracle_same_setting(a: *const c_void, b: *const c_void) -> bool;
        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_sprite_layout(out: *mut usize) -> usize;
        /// The size of `model_t`.
        pub fn oracle_model_size() -> usize;
        /// `gl_texturecompression` and `gl_texturecompression_sprites`, whether there is no
        /// client, and how many of 8 images are replaced by a file.
        pub fn oracle_set_sprites(
            compression: c_int,
            sprite_compression: c_int,
            dedicated: bool,
            replaced: c_uint,
        );
        /// Loads a sprite. Returns whether that ended with an error.
        pub fn oracle_load_sprite(
            load: Load,
            r#mod: *mut Model,
            name: *const c_char,
            buffer: *mut c_void,
            bufferend: *mut c_void,
        ) -> bool;
        /// What the last error of this thread said.
        pub fn oracle_error() -> *const c_char;
        /// Prints everything about a sprite, and frees what belongs to it.
        pub fn oracle_describe_sprite(r#mod: *mut Model);
        /// How many blocks of memory this thread has.
        pub fn oracle_allocations() -> c_int;
    }

    /// Changes the last palette of both versions, with which sprites of Quake are drawn.
    ///
    /// # Safety
    ///
    /// Nothing else may use it at the same time.
    pub unsafe fn set_palette(colors: &[u32; 256]) {
        // SAFETY: the caller guarantees this. Both tables are writable.
        unsafe {
            for table in [
                (&raw const palette::c_palette_bgra_transparent).cast::<[u32; 256]>(),
                (&raw const dp_ffi::palette::palette_bgra_transparent).cast(),
            ] {
                table.cast_mut().write(*colors);
            }
        }
    }
}

/// `palette.c`
pub mod palette {
    use super::*;
    use dp_image::palette::{Bgra, Rgb};
    #[allow(missing_docs)]
    unsafe extern "C" {
        /// The setting, as a `cvar_t`.
        pub static c_r_colormap_palette: u8;
        pub static c_palette_rgb: [Rgb; 256];
        pub static c_palette_rgb_pantscolormap: [Rgb; 16];
        pub static c_palette_rgb_shirtcolormap: [Rgb; 16];
        pub static c_palette_rgb_pantsscoreboard: [Rgb; 16];
        pub static c_palette_rgb_shirtscoreboard: [Rgb; 16];
        pub static c_palette_bgra_complete: [Bgra; 256];
        pub static c_palette_bgra_font: [Bgra; 256];
        pub static c_palette_bgra_alpha: [Bgra; 256];
        pub static c_palette_bgra_nocolormap: [Bgra; 256];
        pub static c_palette_bgra_nocolormapnofullbrights: [Bgra; 256];
        pub static c_palette_bgra_nofullbrights: [Bgra; 256];
        pub static c_palette_bgra_nofullbrights_transparent: [Bgra; 256];
        pub static c_palette_bgra_onlyfullbrights: [Bgra; 256];
        pub static c_palette_bgra_onlyfullbrights_transparent: [Bgra; 256];
        pub static c_palette_bgra_pantsaswhite: [Bgra; 256];
        pub static c_palette_bgra_shirtaswhite: [Bgra; 256];
        pub static c_palette_bgra_transparent: [Bgra; 256];
        pub static c_palette_bgra_embeddedpic: [Bgra; 256];
        pub static c_palette_featureflags: [u8; 256];
        pub static c_q2palette_bgra_complete: [Bgra; 256];
        pub fn c_BuildGammaTable8(
            prescale: f32,
            gamma: f32,
            scale: f32,
            base: f32,
            contrastboost: f32,
            out: *mut u8,
            rampsize: c_int,
        );
        pub fn c_BuildGammaTable16(
            prescale: f32,
            gamma: f32,
            scale: f32,
            base: f32,
            contrastboost: f32,
            out: *mut u16,
            rampsize: c_int,
        );
        pub fn c_Palette_Init();
    }
}

/// `r_explosion.c`
pub mod r_explosion {
    use super::*;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_Explosion_Init();
        pub fn c_R_NewExplosion(org: *const Vec3);
        pub fn c_R_DrawExplosions();
        /// As `cvar_t`.
        pub static mut c_r_explosionclip: u8;

        /// Lifetime, alpha and size at the start and end of the next explosions.
        pub fn oracle_set_explosions(values: *const [f32; 5]);
        /// Up to 4 walls, as normals and distances, after how many traces the frame is
        /// abandoned, or 0, and how much further traces look.
        pub fn oracle_set_walls(walls: *const [f32; 4], count: c_int, patience: c_int, extend: f32);
        /// The time of the client, factor and offset for polygons, brightness, and the side
        /// of triangles to leave out.
        pub fn oracle_set_renderer(
            time: f64,
            factor: f32,
            offset: f32,
            brightness: f32,
            back: c_int,
        );
        /// The setting that was registered last, as `cvar_t`.
        pub fn oracle_last_setting() -> *mut c_void;
        /// Prints how many traces there were since the last time, and a hash of them.
        pub fn oracle_print_traces();
    }
}

/// `r_lightning.c`
pub mod r_lightning {
    use super::*;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_LightningBeams_Init();
        pub fn c_CL_Beam_AddPolygons(b: *const c_void);
        // The settings, as `cvar_t`.
        pub static mut c_r_lightningbeam_thickness: u8;
        pub static mut c_r_lightningbeam_scroll: u8;
        pub static mut c_r_lightningbeam_repeatdistance: u8;
        pub static mut c_r_lightningbeam_color_red: u8;
        pub static mut c_r_lightningbeam_color_green: u8;
        pub static mut c_r_lightningbeam_color_blue: u8;
        pub static mut c_r_lightningbeam_qmbtexture: u8;

        /// Changes the value of a `cvar_t`.
        pub fn oracle_change_value(setting: *mut c_void, value: f32);
        /// Whether two of them are the same.
        pub fn oracle_same_setting(a: *const c_void, b: *const c_void) -> bool;
        /// The time and place that the scene is seen from, the start and end of the next
        /// beam, and whether there is a file with a texture for it.
        pub fn oracle_set_lightning(
            time: f64,
            viewer: *const Vec3,
            start: *const Vec3,
            end: *const Vec3,
            found: bool,
        );
        /// Prints the polygons of the beams since then.
        pub fn oracle_print_beams();
    }
}

/// The functions for dynamic meshes in `model_shared.c`.
pub mod model_shared_mesh {
    use super::*;
    use dp_ffi::model::{Model, Surface, Texture};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_Mesh_Reset(model: *mut Model);
        pub fn c_Mod_Mesh_GetTexture(
            model: *mut Model,
            name: *const c_char,
            draw_flags: c_int,
            texture_flags: c_int,
            material_flags: c_int,
        ) -> *mut Texture;
        pub fn c_Mod_Mesh_AddSurface(
            model: *mut Model,
            texture: *mut Texture,
            batch: bool,
        ) -> *mut Surface;
        pub fn c_Mod_Mesh_IndexForVertex(
            model: *mut Model,
            surface: *mut Surface,
            x: f32,
            y: f32,
            z: f32,
            nx: f32,
            ny: f32,
            nz: f32,
            s: f32,
            t: f32,
            u: f32,
            v: f32,
            r: f32,
            g: f32,
            b: f32,
            a: f32,
        ) -> c_int;
        pub fn c_Mod_Mesh_AddTriangle(
            model: *mut Model,
            surface: *mut Surface,
            a: c_int,
            b: c_int,
            c: c_int,
        );
        pub fn c_Mod_Mesh_Validate(model: *mut Model);
        pub fn c_Mod_Mesh_Finalize(model: *mut Model);

        /// A model without anything in it, and the end of one.
        pub fn oracle_new_mesh() -> *mut Model;
        pub fn oracle_free_mesh(model: *mut Model);
        /// Whether to look for mistakes, whether the screen is drawn, and whether files for
        /// materials are found.
        pub fn oracle_set_mesh(paranoid: bool, stage: c_int, found: bool);
        /// How often this thread allocated memory.
        pub fn oracle_mesh_blocks() -> c_int;
        /// Prints all that these functions change, and the buffers of a mesh.
        pub fn oracle_print_mesh(model: *const Model, others: *const Texture);
        pub fn oracle_print_mesh_buffers(model: *const Model);
        /// Puts data for bones into a model.
        pub fn oracle_set_mesh_bones(model: *mut Model, bones: *mut u8, weights: *mut u8);
        /// Replaces a number in a triangle.
        pub fn oracle_break_mesh(model: *mut Model, element: c_int, vertex: c_int);
        /// Four materials that no model has in its list.
        pub fn oracle_mesh_textures() -> *mut Texture;
        pub fn oracle_mesh_layout(out: *mut usize) -> usize;
    }
}

/// The functions for the triangles of models in `model_shared.c`.
pub mod model_shared_geometry {
    use super::*;
    use dp_ffi::model::{Mesh, Model};
    use dp_ffi::model_shared_geometry::ShadowMesh;
    type Vec3 = [f32; 3];
    type Triangle = [c_int; 3];
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_ValidateElements(
            elements: *mut Triangle,
            short_elements: *mut [u16; 3],
            triangle_count: c_int,
            first: c_int,
            vertex_count: c_int,
            file: *const c_char,
            line: c_int,
        ) -> bool;
        pub fn c_Mod_BuildNormals(
            first: c_int,
            vertex_count: c_int,
            triangle_count: c_int,
            vertices: *const Vec3,
            elements: *const Triangle,
            normals: *mut Vec3,
            by_area: bool,
        );
        pub fn c_Mod_BuildTextureVectorsFromNormals(
            first: c_int,
            vertex_count: c_int,
            triangle_count: c_int,
            vertices: *const Vec3,
            texcoords: *const [f32; 2],
            normals: *const Vec3,
            elements: *const Triangle,
            tangents: *mut Vec3,
            bitangents: *mut Vec3,
            by_area: bool,
        );
        pub fn c_Mod_SnapVertices(size: c_int, vertex_count: c_int, vertices: *mut f32, step: f32);
        pub fn c_Mod_RemoveDegenerateTriangles(
            count: c_int,
            elements: *const Triangle,
            out: *mut Triangle,
            vertices: *const Vec3,
        ) -> c_int;
        pub fn c_Mod_AllocSurfMesh(
            pool: *mut c_void,
            vertex_count: c_int,
            triangle_count: c_int,
            lightmap_offsets: bool,
            colors: bool,
        );
        pub fn c_Mod_ShadowMesh_Begin(
            pool: *mut c_void,
            max_vertices: c_int,
            max_triangles: c_int,
        ) -> *mut ShadowMesh;
        pub fn c_Mod_ShadowMesh_AddMesh(
            mesh: *mut ShadowMesh,
            vertices: *const Vec3,
            count: c_int,
            elements: *const Triangle,
        );
        pub fn c_Mod_ShadowMesh_Finish(
            mesh: *mut ShadowMesh,
            create_buffers: bool,
        ) -> *mut ShadowMesh;
        pub fn c_Mod_ShadowMesh_Free(mesh: *mut ShadowMesh);
        pub fn c_Mod_CreateCollisionMesh(model: *mut Model);
        pub fn c_Mod_SetDrawSkyAndWater(model: *mut Model);
        pub fn c_Mod_MakeSortedSurfaces(model: *mut Model);
        pub fn c_Mod_BuildVBOs();

        /// Chooses the model that is loaded, whether to look for mistakes in it, and whether there
        /// is no client.
        pub fn oracle_load_geometry(model: *mut Model, paranoid: bool, dedicated: bool);
        /// Prints where the arrays of a new mesh are in its memory, and frees that.
        pub fn oracle_print_mesh_places(mesh: *const Mesh);
        pub fn oracle_print_shadow_mesh(mesh: *const ShadowMesh);
        pub fn oracle_free_mesh_buffers(model: *mut Model);
        /// The memory pool that a new model has.
        pub fn oracle_pool() -> *mut c_void;
        pub fn oracle_allocations() -> c_int;
    }
}

/// The functions for materials in `model_shared.c`.
pub mod model_shared_materials {
    use super::*;
    use dp_ffi::model::{Model, Pass, SkinFrame, Texture};
    use dp_ffi::skins::Skin;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Mod_FreeQ3Shaders();
        pub fn c_Mod_LoadQ3Shaders();
        pub fn c_Mod_CreateShaderPass(pool: *mut c_void, skin: *const SkinFrame) -> *mut Pass;
        pub fn c_Mod_LoadTextureFromQ3Shader(
            pool: *mut c_void,
            model_name: *const c_char,
            texture: *mut Texture,
            name: *const c_char,
            warns: bool,
            fallback: bool,
            texture_flags: c_int,
            material_flags: c_int,
        ) -> bool;
        pub fn c_Mod_LoadCustomMaterial(
            pool: *mut c_void,
            texture: *mut Texture,
            name: *const c_char,
            contents: c_int,
            material_flags: c_int,
            skin: *const SkinFrame,
        );
        pub fn c_Mod_UnloadCustomMaterial(texture: *mut Texture, purges: bool);
        pub fn c_Mod_LoadSkinFiles() -> *mut Skin;
        pub fn c_Mod_FreeSkinFiles(skin: *mut Skin);
        pub fn c_Mod_CountSkinFiles(skin: *const Skin) -> c_int;

        /// Chooses the model that is loaded and the settings. `settings` are four bits.
        pub fn oracle_set_materials(
            model: *mut Model,
            settings: c_uint,
            number: f32,
            log: c_int,
            insane: c_int,
            extra: c_int,
            dedicated: bool,
        );
        pub fn oracle_print_material(texture: *const Texture);
        /// Also prints what the model that is loaded got.
        pub fn oracle_print_skins(skin: *const Skin);
        pub fn oracle_material_layout(out: *mut usize) -> usize;
    }
}

/// The memory for one frame in `gl_rmain.c`.
pub mod gl_rmain_framedata {
    use super::*;
    use dp_ffi::gl_rmain_framedata::MeshBuffer;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_FrameData_Reset();
        pub fn c_R_FrameData_NewFrame();
        pub fn c_R_FrameData_Alloc(size: usize) -> *mut c_void;
        pub fn c_R_FrameData_Store(size: usize, data: *const c_void) -> *mut c_void;
        pub fn c_R_FrameData_SetMark();
        pub fn c_R_FrameData_ReturnToMark();
        pub fn c_R_BufferData_Reset();
        pub fn c_R_BufferData_NewFrame();
        pub fn c_R_BufferData_Store(
            size: usize,
            data: *const c_void,
            kind: c_int,
            offset: *mut c_int,
        ) -> *mut MeshBuffer;
        /// What the start of buffers for shaders has to be a multiple of, for both versions.
        pub static mut r_uniformbufferalignment: c_int;
        /// Sets how many megabytes there are of memory (-1) or of a kind of buffer.
        pub fn oracle_set_frame_size(kind: c_int, megabytes: f32);
        /// `r_refdef.stats` of the C version, or of the Rust version.
        pub fn oracle_frame_statistics(c: bool) -> *mut c_int;
        /// Whether buffers print nothing.
        pub fn oracle_quiet_buffers(quiet: bool);
        /// What is in a buffer.
        pub fn oracle_buffer_data(buffer: *const MeshBuffer) -> *const u8;
        /// The number of blocks of memory that this thread has.
        pub fn oracle_allocations() -> c_int;
        /// The size of the last new block of memory.
        pub fn oracle_last_allocation() -> usize;
        /// Calls a function that may leave with an error. Returns whether it did.
        pub fn oracle_catch_call(call: unsafe extern "C" fn()) -> bool;
    }
}

/// `r_modules.c`
pub mod r_modules {
    use super::*;
    use dp_ffi::r_modules::{Callback, MAX_MODULES, MODULES};
    use dp_render::modules::Modules;
    #[allow(missing_docs)]
    unsafe extern "C" {
        /// The list of modules: a number and six pointers for each. Empty if all are zero.
        pub static mut c_rendermodule: [[usize; 7]; MAX_MODULES];
        pub fn c_R_Modules_Init();
        pub fn c_R_RegisterModule(
            name: *const c_char,
            start: Callback,
            shutdown: Callback,
            newmap: Callback,
            devicelost: Option<Callback>,
            devicerestored: Option<Callback>,
        );
        pub fn c_R_Modules_Start();
        pub fn c_R_Modules_Shutdown();
        pub fn c_R_Modules_NewMap();
        pub fn c_R_Modules_DeviceLost();
        pub fn c_R_Modules_DeviceRestored();
        /// Runs the command that was added last.
        pub fn oracle_run_command();
        /// Prints to the console of this thread.
        pub fn Con_Print(text: *const c_char);
    }

    /// Makes the lists of both versions empty.
    ///
    /// # Safety
    ///
    /// No other thread may use them.
    pub unsafe fn clear_modules() {
        // SAFETY: the caller guarantees this.
        unsafe {
            c_rendermodule = [[0; 7]; MAX_MODULES];
            MODULES.with(|modules| *modules = Modules::new());
        }
    }
}

/// `r_sprites.c`
pub mod r_sprites {
    use super::*;
    use dp_ffi::r_sprites::MAX_BLENDS;
    use dp_math::{matrix::Matrix, plane::Plane, vector::Vec3};

    /// `frameblend_t`: the number of a picture, and how much of it is visible.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    #[allow(missing_docs)]
    pub struct Blend {
        pub number: c_int,
        pub part: f32,
    }

    /// From where the sprites are seen.
    #[repr(C)]
    #[derive(Clone, Debug, Default)]
    #[allow(missing_docs)]
    pub struct Scene {
        pub origin: Vec3,
        pub axes: [Vec3; 3],
        pub slope: [f32; 2],
        pub frustum: [Plane; 4],
        pub pixels: [c_int; 2],
        pub units: [c_int; 2],
        pub reflection: c_int,
        pub edges: c_int,
        /// After how many pictures the frame is abandoned, or 0.
        pub patience: c_int,
        /// Not to print anything.
        pub quiet: c_int,
    }

    /// A sprite and its entity.
    #[repr(C)]
    #[derive(Clone, Debug)]
    #[allow(missing_docs)]
    pub struct Sprite {
        pub kind: c_int,
        pub pictures: c_int,
        /// Up, down, left and right.
        pub extents: [[f32; 4]; 4],
        pub materials: [c_int; 4],
        /// The picture that is shown instead of each one.
        pub shown: [c_int; 4],
        pub matrix: Matrix,
        pub scale: f32,
        pub alpha: f32,
        pub color: [f32; 3],
        pub flags: c_int,
        pub blends: [Blend; MAX_BLENDS],
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_Model_Sprite_Draw(ent: *mut c_void);
        pub fn oracle_set_sprite_scene(scene: *const Scene);
        /// Prepares one of 4 sprites. Returns its `entity_render_t`.
        pub fn oracle_set_sprite(number: c_int, sprite: *const Sprite) -> *mut c_void;
        /// Whether the renderer has no entity now.
        pub fn oracle_entity_forgotten() -> bool;
    }
}

/// The sound files.
pub mod sound {
    use super::*;
    use dp_ffi::sound::{Fetcher, Format, RenderBuffer, Sfx};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub static c_wav_fetcher: Fetcher;
        pub fn c_S_LoadWavFile(filename: *const c_char, sfx: *mut Sfx) -> bool;

        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_sound_layout(out: *mut usize) -> usize;
        /// The file that both versions load next in this thread, or null.
        pub fn oracle_set_sound_file(data: *const u8, size: usize);
        /// The setting `developer_loading`, for all threads.
        pub fn oracle_set_loading_messages(value: c_int);
        /// How many blocks of memory this thread has.
        pub fn oracle_allocations() -> c_int;

        pub fn c_S_LoadSound(sfx: *mut Sfx, complain: bool) -> bool;
        pub fn c_Snd_CreateRingBuffer(
            format: *const Format,
            sampleframes: c_uint,
            buffer: *mut c_void,
        ) -> *mut RenderBuffer;
        /// The same as `c_S_LoadSound`, but without support for modules.
        pub fn plain_S_LoadSound(sfx: *mut Sfx, complain: bool) -> bool;
        /// Whether there is a buffer for the sound, and whether the replacement
        /// supports modules. For all threads.
        pub fn oracle_set_sound(buffer: bool, with_modules: bool);
        /// The size of the last block of memory that this thread got.
        pub fn oracle_last_allocation() -> usize;
        /// Frees memory.
        pub fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
    }

    /// A sound that isn't loaded.
    pub fn new_sound(name: &str) -> Sfx {
        // SAFETY: only numbers and pointers.
        let mut sfx: Sfx = unsafe { core::mem::zeroed() };
        for (to, from) in sfx.name.iter_mut().zip(name.bytes()) {
            *to = from as c_char;
        }
        sfx
    }
}

/// `snd_xmp.c`, with a made-up library.
pub mod snd_xmp {
    use super::*;
    use dp_ffi::sound::Sfx;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_XMP_OpenLibrary() -> bool;
        pub fn c_XMP_CloseLibrary();
        pub fn c_XMP_LoadModFile(filename: *const c_char, sfx: *mut Sfx) -> bool;

        /// The sizes and offsets of the parts that Rust knows. Returns how many, at most 64.
        pub fn oracle_tuner_layout(out: *mut usize) -> usize;
        /// The version of the made-up library, and how many players it can still make. Returns
        /// how many haven't been freed.
        pub fn oracle_set_tuner(version: c_uint, left: c_int) -> c_int;
        /// What the engine mixes: samples per second, bytes per sample, and channels.
        pub fn oracle_set_mixer(speed: c_int, width: c_int, channels: c_int);
    }
}

/// `snd_ogg.c`, with a made-up library.
pub mod snd_ogg {
    use super::*;
    use dp_ffi::sound::Sfx;

    /// What the library should do. It has its own kind of file, see [`MadeUp::file`].
    #[derive(Clone, Copy, Debug)]
    pub struct MadeUp {
        /// Changes the samples, and how many the library delivers at once.
        pub seed: u32,
        /// How many samples there are at the same time.
        pub channels: u32,
        /// Samples per second, for each channel.
        pub rate: u32,
        /// The length, in samples per channel.
        pub frames: u32,
        /// One of how many attempts to go somewhere fails, or 0.
        pub seek_errors: u32,
        /// One of how many attempts to read samples fails, or 0.
        pub read_errors: u32,
        /// One of how many blocks ends in the middle of a frame, or 0.
        pub odd_sizes: u32,
        /// What the library says that the length is.
        pub total: i64,
    }

    impl MadeUp {
        /// A short sound without errors.
        pub const SHORT: Self = Self {
            seed: 1,
            channels: 1,
            rate: 22050,
            frames: 100,
            seek_errors: 0,
            read_errors: 0,
            odd_sizes: 0,
            total: 100,
        };

        /// The file with these tags. Without a list, the library has none either.
        pub fn file(&self, tags: Option<&[String]>) -> Vec<u8> {
            let mut file = Vec::new();
            for number in [
                0x656e_6f54,
                self.seed,
                self.channels,
                self.rate,
                self.frames,
                self.seek_errors,
                self.read_errors,
                self.odd_sizes,
            ] {
                file.extend(number.to_ne_bytes());
            }
            file.extend(self.total.to_ne_bytes());
            file.extend(tags.map_or(-1, |tags| tags.len() as i32).to_ne_bytes());
            file.extend([0; 4]);
            for tag in tags.unwrap_or_default() {
                file.extend(tag.bytes());
                file.push(0);
            }
            file
        }
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_OGG_OpenLibrary() -> bool;
        pub fn c_OGG_CloseLibrary();
        pub fn c_OGG_LoadVorbisFile(filename: *const c_char, sfx: *mut Sfx) -> bool;

        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_ogg_layout(out: *mut usize) -> usize;
        /// There are 0 to 2 made-up libraries, or 3 for the real ones. For all threads.
        pub fn oracle_set_library(mode: c_int);
        /// Whether the library doesn't say where it goes and what it reads.
        pub fn oracle_set_library_quiet(quiet: bool);
        /// How many libraries both versions have opened.
        pub fn oracle_open_libraries() -> c_int;
        /// How many times this thread can open a file. Returns how many are open.
        pub fn oracle_set_openings(count: c_int) -> c_int;
        /// The settings `snd_streaming` and `snd_streaming_length`, for all threads.
        pub fn oracle_set_streaming(streaming: c_int, length: f32);
    }

    /// Opens the made-up library for both versions.
    pub fn open_made_up() {
        // SAFETY: tests that use it don't run at the same time.
        unsafe {
            c_OGG_CloseLibrary();
            dp_ffi::snd_ogg::OGG_CloseLibrary();
            oracle_set_library(2);
            assert!(c_OGG_OpenLibrary() && dp_ffi::snd_ogg::OGG_OpenLibrary());
            oracle_set_openings(c_int::MAX);
        }
        console();
    }
}

/// `snd_sdl.c`, with a made-up device.
pub mod snd_sdl {
    use super::*;
    use dp_ffi::sound::{Format, RenderBuffer};

    /// What the device is like, whatever is wanted.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    #[allow(missing_docs)]
    pub struct Device {
        /// 0 for never, 1 to initialize, and 2 to open.
        pub fails: c_int,
        pub number: c_int,
        pub speed: c_int,
        pub channels: c_int,
        pub block: c_int,
        pub callback: *const c_void,
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SndSys_Init(fmt: *mut Format) -> bool;
        pub fn c_SndSys_Shutdown();
        pub fn c_SndSys_Submit();
        pub fn c_SndSys_GetSoundTime() -> c_uint;
        pub fn c_SndSys_LockRenderBuffer() -> bool;
        pub fn c_SndSys_UnlockRenderBuffer();
        pub fn c_SndSys_SendKeyEvents();

        pub fn oracle_audio_device() -> *mut Device;
        /// Settings: the length of a block and the order of channels. Whether to be silent
        /// and to complain, and whether the player uses the window.
        pub fn oracle_set_audio(
            length: f32,
            layout: c_int,
            blocked: bool,
            insane: bool,
            active: bool,
        );
        /// `snd_threaded`
        pub fn oracle_audio_is_threaded() -> bool;
        /// Where `snd_renderbuffer` is.
        pub fn oracle_render_buffer() -> *mut *mut RenderBuffer;
        /// Asks for sound as the device does. Returns whether that ended the engine.
        pub fn oracle_ask_for_sound(stream: *mut u8, len: c_int) -> bool;
    }
}

/// `r_sky.c`
pub mod r_sky {
    use super::*;
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_SkyStartFrame();
        pub fn c_R_SetSkyBox(sky: *const c_char) -> c_int;
        pub fn c_R_Sky();
        pub fn c_R_ResetSkyBox();
        pub fn c_R_Sky_Init();
        pub static mut c_skyrenderlater: c_int;
        pub static mut c_skyrendermasked: c_int;
        pub static mut c_skyscissor: [c_int; 4];
        // The settings, as `cvar_t`.
        pub static mut c_r_sky: u8;
        pub static mut c_r_skyscroll1: u8;
        pub static mut c_r_skyscroll2: u8;
        pub static mut c_r_sky_scissor: u8;

        /// The files with images, whose names have a line break before and after them, and a
        /// number for what they look like.
        pub fn oracle_set_images(names: *const c_char, seed: c_uint);
        /// The scene: time, place of the viewer, how far one can see, where to draw it, how
        /// many layers of clouds there are or -1 if there is no world, whether the brightness
        /// of images is converted, and whether they are compressed.
        pub fn oracle_set_sky(
            time: f64,
            viewer: *const Vec3,
            farclip: f32,
            viewport: *const [c_int; 4],
            clouds: c_int,
            srgb: bool,
            compression: c_int,
        );
        /// Runs the command that was added last, with these words.
        pub fn oracle_run_words(count: c_int, words: *const *const c_char);
    }
}

/// `r_stats.c`
pub mod r_stats {
    use super::*;
    use dp_math::vector::Vec3;
    use dp_render::stats::{COUNT, Statistics};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_R_TimeReport(desc: *const c_char);
        pub fn c_R_TimeReport_BeginFrame();
        pub fn c_R_TimeReport_EndFrame();
        pub static mut c_r_timereport_active: c_int;
        pub static c_r_stat_name: [*const c_char; COUNT];
        // The settings, as `cvar_t`. The first one has 8 of them.
        pub static mut c_r_speeds_graph_filter: u8;
        pub static mut c_r_speeds_graph: u8;
        pub static mut c_r_speeds_graph_length: u8;
        pub static mut c_r_speeds_graph_seconds: u8;
        pub static mut c_r_speeds_graph_x: u8;
        pub static mut c_r_speeds_graph_y: u8;
        pub static mut c_r_speeds_graph_width: u8;
        pub static mut c_r_speeds_graph_height: u8;
        pub static mut c_r_speeds_graph_maxtimedelta: u8;
        pub static mut c_r_speeds_graph_maxdefault: u8;

        /// What the renderer has counted.
        pub fn oracle_set_statistics(values: *const Statistics);
        pub fn oracle_count_statistics() -> c_int;
        /// Forgets the ranges of the graph, which are still there after it is gone.
        pub fn oracle_forget_ranges();
        /// The time of the clock, and a number for how fast it runs.
        pub fn oracle_set_clock(now: f64, seed: c_uint);
        /// How much to show, the size of the screen, and the height of the status bar.
        pub fn oracle_set_screen(speeds: c_int, width: f32, height: f32, lines: c_int);
        /// The scene that was drawn. The viewer is in one of 4 leafs, or -1 for none, -2 if
        /// the world can't tell, and -3 without a world.
        pub fn oracle_set_scene(
            realtime: f64,
            time: f64,
            viewer: *const Vec3,
            forward: *const Vec3,
            quality: f32,
            brightness: f32,
            particles: c_int,
            location: *const c_char,
            leaf: c_int,
        );
        /// Prints what the engine has of the graph, and how many statistics aren't 0.
        pub fn oracle_print_graph();
        /// Prints how many lines were drawn since the last time, and a hash of them.
        pub fn oracle_print_lines();
        /// Changes the text of a `cvar_t`.
        pub fn oracle_change_text(setting: *mut c_void, text: *const c_char);
        pub fn oracle_setting_size() -> usize;
    }
}

/// `thread_sdl.c`, and mutexes and condition variables that take the place of SDL's.
#[allow(non_snake_case)]
pub mod thread_sdl {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::sync::{Condvar, Mutex};
    use std::thread::{self, ThreadId};

    type Name = *const c_char;
    type Pointer = *mut c_void;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_Thread_Init() -> c_int;
        pub fn c_Thread_Shutdown();
        pub fn c_Thread_HasThreads() -> bool;
        pub fn c__Thread_CreateMutex(file: Name, line: c_int) -> Pointer;
        pub fn c__Thread_DestroyMutex(mutex: Pointer, file: Name, line: c_int);
        pub fn c__Thread_LockMutex(mutex: Pointer, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_UnlockMutex(mutex: Pointer, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_CreateCond(file: Name, line: c_int) -> Pointer;
        pub fn c__Thread_DestroyCond(cond: Pointer, file: Name, line: c_int);
        pub fn c__Thread_CondSignal(cond: Pointer, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_CondBroadcast(cond: Pointer, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_CondWait(cond: Pointer, mutex: Pointer, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_CreateThread(
            work: super::taskqueue::Work,
            data: Pointer,
            file: Name,
            line: c_int,
        ) -> Pointer;
        pub fn c__Thread_WaitThread(
            thread: Pointer,
            result: c_int,
            file: Name,
            line: c_int,
        ) -> c_int;
        pub fn c__Thread_CreateBarrier(count: c_uint, file: Name, line: c_int) -> Pointer;
        pub fn c__Thread_DestroyBarrier(barrier: Pointer, file: Name, line: c_int);
        pub fn c__Thread_WaitBarrier(barrier: Pointer, file: Name, line: c_int);
        pub fn c__Thread_AtomicGet(a: *mut c_int, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_AtomicSet(a: *mut c_int, v: c_int, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_AtomicAdd(a: *mut c_int, v: c_int, file: Name, line: c_int) -> c_int;
        pub fn c__Thread_AtomicIncRef(a: *mut c_int, file: Name, line: c_int);
        pub fn c__Thread_AtomicDecRef(a: *mut c_int, file: Name, line: c_int) -> bool;
        pub fn c__Thread_AtomicTryLock(lock: *mut c_int, file: Name, line: c_int) -> bool;
        pub fn c__Thread_AtomicLock(lock: *mut c_int, file: Name, line: c_int);
        pub fn c__Thread_AtomicUnlock(lock: *mut c_int, file: Name, line: c_int);

        /// The name of the last thread that this one has started.
        pub fn oracle_thread_name() -> Name;
    }

    thread_local! {
        /// What this thread did with mutexes and condition variables: the function and the
        /// number of the object, or 0 for none.
        static CALLS: RefCell<Vec<(&'static str, usize)>> = const { RefCell::new(Vec::new()) };
        static MADE: Cell<usize> = const { Cell::new(0) };
        static BROKEN: Cell<bool> = const { Cell::new(false) };
    }

    /// What this thread did since the last time. The numbers start again from 1.
    pub fn take_calls() -> Vec<(&'static str, usize)> {
        MADE.set(0);
        CALLS.take()
    }

    /// Whether this thread can't make mutexes and condition variables.
    pub fn set_broken(broken: bool) {
        BROKEN.set(broken);
    }

    /// Whether the next thread that waits goes on although nobody has woken it. Changes each
    /// time.
    static EARLY: AtomicBool = AtomicBool::new(false);

    /// A mutex or a condition variable.
    struct Object {
        number: usize,
        state: Mutex<State>,
        changed: Condvar,
    }

    #[derive(Default)]
    struct State {
        /// For a mutex: which thread has it, and how often.
        owner: Option<(ThreadId, u32)>,
        /// For a condition variable: how many threads wait, and how many of them may go on.
        waiting: u32,
        woken: u32,
    }

    fn create(call: &'static str) -> *mut Object {
        if BROKEN.get() {
            CALLS.with_borrow_mut(|calls| calls.push((call, 0)));
            return std::ptr::null_mut();
        }
        MADE.set(MADE.get() + 1);
        CALLS.with_borrow_mut(|calls| calls.push((call, MADE.get())));
        Box::into_raw(Box::new(Object {
            number: MADE.get(),
            state: Mutex::default(),
            changed: Condvar::new(),
        }))
    }

    /// Notes the call, and returns the object if there is one.
    unsafe fn note<'a>(call: &'static str, object: *mut Object) -> Option<&'a Object> {
        // SAFETY: null or from `create`, and not destroyed yet.
        let object = unsafe { object.as_ref() };
        let number = object.map_or(0, |object| object.number);
        CALLS.with_borrow_mut(|calls| calls.push((call, number)));
        object
    }

    impl Object {
        /// Waits for a mutex, and takes it so many times.
        fn lock(&self, times: u32) {
            let me = thread::current().id();
            let is_taken = |state: &mut State| state.owner.is_some_and(|(owner, _)| owner != me);
            let state = self.state.lock().unwrap();
            let mut state = self.changed.wait_while(state, is_taken).unwrap();
            let before = state.owner.map_or(0, |(_, count)| count);
            state.owner = Some((me, before + times));
        }

        /// Gives a mutex back. Returns false if this thread doesn't have it.
        fn unlock(&self) -> bool {
            let me = thread::current().id();
            let mut state = self.state.lock().unwrap();
            match state.owner {
                Some((owner, count)) if owner == me => {
                    state.owner = (count > 1).then_some((me, count - 1));
                    self.changed.notify_one();
                    true
                }
                _ => false,
            }
        }

        /// Lets that many of the waiting threads go on.
        fn wake(&self, most: u32) {
            let mut state = self.state.lock().unwrap();
            state.woken = state.waiting.min(state.woken.saturating_add(most));
            self.changed.notify_all();
        }
    }

    #[unsafe(no_mangle)]
    extern "C" fn SDL_CreateMutex() -> *mut Object {
        create("create mutex")
    }

    #[unsafe(no_mangle)]
    extern "C" fn SDL_CreateCond() -> *mut Object {
        create("create cond")
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_DestroyMutex(mutex: *mut Object) {
        // SAFETY: null or from `create`, and nothing uses it any more.
        unsafe {
            if note("destroy mutex", mutex).is_some() {
                drop(Box::from_raw(mutex));
            }
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_DestroyCond(cond: *mut Object) {
        // SAFETY: as above.
        unsafe {
            if note("destroy cond", cond).is_some() {
                drop(Box::from_raw(cond));
            }
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_LockMutex(mutex: *mut Object) -> c_int {
        // SAFETY: null or from `create`, here and below.
        let Some(mutex) = (unsafe { note("lock", mutex) }) else {
            return -1;
        };
        mutex.lock(1);
        0
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_UnlockMutex(mutex: *mut Object) -> c_int {
        // SAFETY: as above.
        match unsafe { note("unlock", mutex) } {
            Some(mutex) if mutex.unlock() => 0,
            _ => -1,
        }
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_CondSignal(cond: *mut Object) -> c_int {
        // SAFETY: as above.
        let Some(cond) = (unsafe { note("signal", cond) }) else {
            return -1;
        };
        cond.wake(1);
        0
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_CondBroadcast(cond: *mut Object) -> c_int {
        // SAFETY: as above.
        let Some(cond) = (unsafe { note("broadcast", cond) }) else {
            return -1;
        };
        cond.wake(u32::MAX);
        0
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn SDL_CondWait(cond: *mut Object, mutex: *mut Object) -> c_int {
        // SAFETY: as above.
        let (cond, mutex) = unsafe { (note("wait", cond), note("with", mutex)) };
        let (Some(cond), Some(mutex)) = (cond, mutex) else {
            return -1;
        };
        if EARLY.fetch_not(Relaxed) {
            // As a real one can do it.
            let worked = mutex.unlock();
            thread::yield_now();
            mutex.lock(1);
            return if worked { 0 } else { -1 };
        }
        // Nobody can wake this one before it waits.
        let mut state = cond.state.lock().unwrap();
        if !mutex.unlock() {
            return -1;
        }
        state.waiting += 1;
        let mut state = (cond.changed.wait_while(state, |state| state.woken == 0)).unwrap();
        state.waiting -= 1;
        state.woken -= 1;
        drop(state);
        mutex.lock(1);
        0
    }
}

/// `taskqueue.c`
pub mod taskqueue {
    use super::*;
    use dp_ffi::taskqueue::{Function, Task};

    /// What a thread does, with its argument.
    pub type Work = unsafe extern "C" fn(*mut c_void) -> c_int;

    #[allow(missing_docs)]
    unsafe extern "C" {
        // The settings, as `cvar_t`.
        pub static mut c_taskqueue_minthreads: u8;
        pub static mut c_taskqueue_maxthreads: u8;
        pub static mut c_taskqueue_tasksperthread: u8;
        pub fn c_TaskQueue_Init();
        pub fn c_TaskQueue_Shutdown();
        pub fn c_TaskQueue_Frame(shutdown: bool);
        pub fn c_TaskQueue_Enqueue(numtasks: c_int, tasks: *mut Task);
        pub fn c_TaskQueue_Yield(t: *mut Task);
        pub fn c_TaskQueue_IsDone(t: *mut Task) -> bool;
        pub fn c_TaskQueue_WaitForTaskDone(t: *mut Task);
        pub fn c_TaskQueue_Setup(
            t: *mut Task,
            preceding: *mut Task,
            func: Option<Function>,
            i0: usize,
            i1: usize,
            p0: *mut c_void,
            p1: *mut c_void,
        );
        pub fn c_TaskQueue_Task_CheckTasksDone(t: *mut Task);

        /// How to start a thread, and how to wait for its end.
        pub fn oracle_set_threads(
            start: unsafe extern "C" fn(Work, *mut c_void) -> *mut c_void,
            wait: unsafe extern "C" fn(*mut c_void) -> c_int,
        );
        /// How often the lock was taken and not given back.
        pub fn oracle_locks() -> c_int;
        pub fn oracle_task_size() -> usize;
    }

    /// Starts a real thread.
    ///
    /// # Safety
    ///
    /// The other thread must be able to do this with `data`.
    pub unsafe extern "C" fn start_thread(work: Work, data: *mut c_void) -> *mut c_void {
        let data = data as usize;
        // SAFETY: the caller guarantees this.
        let thread = std::thread::spawn(move || unsafe { work(data as *mut c_void) });
        Box::into_raw(Box::new(thread)).cast()
    }

    /// Waits for the end of a thread.
    ///
    /// # Safety
    ///
    /// It must come from [`start_thread`], and this can only be called once for it.
    pub unsafe extern "C" fn wait_for_thread(thread: *mut c_void) -> c_int {
        // SAFETY: the caller guarantees this.
        let thread = unsafe { Box::from_raw(thread.cast::<std::thread::JoinHandle<c_int>>()) };
        thread.join().unwrap()
    }
}

/// `cl_demo.c`, with a client that is the same for all threads. The first byte of a message is
/// what happens: 1 is a step of joining the game, 2 the end of the demo, 3 makes the time of the
/// message higher by 1/16 for each of its bytes, 4 is an error, 5 means that a program has to be
/// loaded, and 6 pauses the demo.
pub mod cl_demo {
    use super::*;
    use dp_ffi::message::Message;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CL_CutDemo(buf: *mut *mut u8, filesize: *mut i64);
        pub fn c_CL_Demo_Init();
        pub fn c_CL_NextDemo();
        pub fn c_CL_PasteDemo(buf: *mut *mut u8, filesize: *mut i64);
        pub fn c_CL_ReadDemoMessage();
        pub fn c_CL_StopPlayback();
        pub fn c_CL_Stop_f(cmd: *mut c_void);
        pub fn c_CL_WriteDemoMessage(message: *const Message);

        /// Starts anew with the commands of a version. The message has space for the next one of
        /// a demo.
        pub fn oracle_new_client(
            init: unsafe extern "C" fn(),
            stop_playback: unsafe extern "C" fn(),
            stop_recording: unsafe extern "C" fn(*mut c_void),
            message: *mut u8,
            size: c_int,
        );
        /// One of the commands that were added last.
        pub fn oracle_known_command(name: *const c_char) -> unsafe extern "C" fn(*mut c_void);
        /// The time goes on, for real and in the game, and the player looks elsewhere.
        pub fn oracle_move_client(realtime: f64, time: f64, angles: *const [f32; 3]);
        /// `cl_autodemo`, `cl_autodemo_delete`, `cl_startdemos` or
        /// `cl_capturevideo_demo_stop`.
        pub fn oracle_demo_setting(number: c_int) -> *mut c_void;
        pub fn oracle_change_setting(setting: *mut c_void, value: c_int);
        /// Changes `cls.state` and whether there is a server.
        pub fn oracle_set_connection(state: c_int, server: bool);
        /// Whether a demo is recorded (1), played (2) or paused (4), and the engine ends (8).
        pub fn oracle_demo_state() -> c_int;
        /// Plays a demo for a benchmark that has already run for some time: when it started,
        /// the frames, and of its seconds the slowest, the sum, the fastest and the number.
        pub fn oracle_play_timed(realtime: f64, speeds: *const [f64; 6]);
        /// Prints everything that these functions change.
        pub fn oracle_print_client();
        /// Places and constants. Returns how many.
        pub fn oracle_client_layout(out: *mut usize) -> usize;
    }
}

/// `sv_demo.c`, for a game from [`sv_save::oracle_new_game`].
pub mod sv_demo {
    use super::*;
    use dp_ffi::message::Message;
    use dp_ffi::server::Client;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SV_StartDemoRecording(
            client: *mut Client,
            filename: *const c_char,
            forcetrack: c_int,
        );
        pub fn c_SV_WriteDemoMessage(
            client: *mut Client,
            sendbuffer: *const Message,
            clienttoserver: bool,
        );
        pub fn c_SV_StopDemoRecording(client: *mut Client);
        pub fn c_SV_WriteNetnameIntoDemo(client: *mut Client);

        /// A player, and whether the game can decide not to keep demos. `fields` gets the
        /// place of the angles, and then whether the game doesn't need the demo.
        pub fn oracle_demo_player(
            number: c_int,
            name: *const c_char,
            address: *const c_char,
            can_discard: bool,
            fields: *mut *mut [f32; 4],
        ) -> *mut Client;
        /// Sizes and places. Returns how many.
        pub fn oracle_demo_layout(out: *mut usize) -> usize;
    }
}

/// `sv_save.c`, with a small game that is the same for all threads. Program 0 is the server's,
/// 1 another one.
pub mod sv_save {
    use super::*;
    use dp_ffi::program::Program;
    use dp_ffi::sv_save::SavedServer;
    use dp_ffi::text_list::TextList;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SV_Savegame_to(prog: *mut Program, name: *const c_char);
        pub fn c_SV_Savegame_f(cmd: *mut c_void);
        pub fn c_SV_Loadgame_f(cmd: *mut c_void);

        /// Starts anew: whether there is a server and a client, what `SV_IsLocalServer` says,
        /// how many players and entities there are, and the time.
        pub fn oracle_new_game(
            active: bool,
            client: bool,
            local: c_int,
            players: c_int,
            entities: c_int,
            now: f64,
        );
        pub fn oracle_saved_program(program: c_int) -> *mut Program;
        /// The 12 numbers of an entity, or the 6 global variables of the program for -1.
        pub fn oracle_saved_numbers(program: c_int, entity: c_int) -> *mut f32;
        pub fn oracle_remove_entity(program: c_int, entity: c_int);
        /// Whether somebody plays.
        pub fn oracle_set_player(number: c_int, active: bool);
        pub fn oracle_set_map(name: *const c_char, time: f64);
        /// What was written to a file since the last call.
        pub fn oracle_written(length: *mut usize) -> *const u8;
        /// Runs a command. Returns whether it left with [`oracle_error`].
        pub fn oracle_try_command(
            command: unsafe extern "C" fn(*mut c_void),
            count: c_int,
            words: *const *const c_char,
        ) -> bool;
        pub fn oracle_error() -> *const c_char;
        /// Prints everything that loading can change.
        pub fn oracle_print_saved();
        /// Sizes, places and limits. Returns how many.
        pub fn oracle_saved_layout(out: *mut usize) -> usize;

        pub static mut current_skill: c_int;
        /// A `cvar_t`.
        pub static mut developer_entityparsing: u8;
        pub fn Bridge_SavedServer() -> SavedServer;
        pub fn BufStr_FindCreateReplace(
            program: *mut Program,
            index: c_int,
            flags: c_uint,
            format: *const c_char,
        ) -> *mut TextList;
        pub fn BufStr_Set(
            program: *mut Program,
            list: *mut TextList,
            index: c_int,
            text: *const c_char,
        );
    }
}

/// `snd_mix.c`. Its functions, and what they work on, are the same for all threads.
pub mod mixer {
    use super::*;
    use dp_ffi::sound::{Channel, Format, SpeakerLayout};
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_S_SetUnderwaterIntensity();
        pub fn c_S_MixToBuffer(stream: *mut c_void, bufferframes: c_uint);

        /// The sizes and offsets of the parts that Rust knows. Returns how many.
        pub fn oracle_mixer_layout(out: *mut usize) -> usize;
        /// The channels, after changing how many there are.
        pub fn oracle_channels(count: c_uint) -> *mut Channel;
        /// What the sound card wants, and where the speakers are.
        pub fn oracle_set_output(format: *const Format, layout: *const SpeakerLayout);
        /// Settings, whether the audio library's thread mixes, and whether a video is
        /// being recorded.
        pub fn oracle_set_effects(softclip: c_int, waterfx: f32, threaded: bool, capture: bool);
        /// Whether the player is under water, and how long the last frame took.
        pub fn oracle_set_underwater(underwater: bool, frametime: f64);
        /// Writes which channels were stopped since the last call, at most 64.
        pub fn oracle_stopped(out: *mut c_uint) -> c_uint;
        /// The sound of the video since the last call.
        pub fn oracle_captured(length: *mut usize) -> *const [f32; 8];
    }

    /// The speakers that the engine uses for a number of channels.
    pub fn speakers(channels: usize) -> SpeakerLayout {
        // SAFETY: only numbers and pointers.
        let mut layout: SpeakerLayout = unsafe { core::mem::zeroed() };
        layout.channels = channels as c_uint;
        for (i, speaker) in layout.listeners.iter_mut().take(channels).enumerate() {
            speaker.channel_unswapped = i as c_int;
        }
        layout
    }
}

/// `sv_move.c`
pub mod sv_move {
    use super::*;
    use dp_ffi::program::{Entity, Program};
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SV_CheckBottom(ent: *mut Entity) -> bool;
        pub fn c_SV_movestep(
            ent: *mut Entity,
            distance: *const Vec3,
            relink: bool,
            noenemy: bool,
            settrace: bool,
        ) -> bool;
        pub fn c_VM_SV_MoveToGoal(prog: *mut Program);

        /// Makes a program the one of the server, for all threads. It has up to 16
        /// entities with [`FIELDS`] numbers each, and [`GLOBALS`] global variables, and
        /// uses the memory that it gets for them.
        pub fn oracle_walkers(count: c_int, fields: *mut f32, globals: *mut f32) -> *mut Program;
        /// How many arguments the program gives to a function.
        pub fn oracle_set_argument_count(count: c_int);
        /// An entity of the program.
        pub fn oracle_walker(number: c_int) -> *mut Entity;
        /// Starts again with another landscape. The game changes something in one of
        /// `surprises` times when an entity moves, or never if it is 0.
        pub fn oracle_landscape(
            seed: u32,
            step: f32,
            avoid_slopes: c_int,
            surprises: c_int,
            quiet: bool,
        );
    }
    /// How many numbers each entity has. The others are the places of some.
    pub const FIELDS: usize = 21;
    #[allow(missing_docs)]
    pub const ANGLES: usize = 0;
    #[allow(missing_docs)]
    pub const ENEMY: usize = 3;
    #[allow(missing_docs)]
    pub const FLAGS: usize = 4;
    #[allow(missing_docs)]
    pub const GOAL: usize = 5;
    #[allow(missing_docs)]
    pub const IDEAL_YAW: usize = 7;
    #[allow(missing_docs)]
    pub const MAXS: usize = 8;
    #[allow(missing_docs)]
    pub const MINS: usize = 11;
    #[allow(missing_docs)]
    pub const ORIGIN: usize = 14;
    #[allow(missing_docs)]
    pub const YAW_SPEED: usize = 17;
    #[allow(missing_docs)]
    pub const MOVE_TYPE: usize = 18;
    /// How many global variables there are, and where the current entity is.
    pub const GLOBALS: usize = 41;
    #[allow(missing_docs)]
    pub const CURRENT: usize = 40;
}

/// `phys.c`. Its entities are those of [`sv_move`].
pub mod phys {
    use super::*;
    use dp_ffi::program::{Entity, Program};
    use dp_math::vector::Vec3;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_PHYS_TestEntityPosition(
            prog: *mut Program,
            ent: *mut Entity,
            offset: *const Vec3,
        ) -> bool;
        pub fn c_PHYS_UnstickEntityReturnOffset(
            prog: *mut Program,
            ent: *mut Entity,
            offset: *mut Vec3,
        ) -> c_int;
        pub fn c_PHYS_NudgeOutOfSolid(prog: *mut Program, ent: *mut Entity) -> c_int;

        /// The worlds of the server and the client: 0 for none, 1 for one with exact
        /// traces, 2 for one with a few sizes of boxes. Whether the server's has nodes for
        /// those, and the space to keep around things.
        pub fn oracle_stuck_worlds(
            server: c_int,
            client: c_int,
            clip_nodes: c_int,
            server_space: f32,
            client_space: f32,
        );
        /// Makes the server's program also the one of the client (1) or the menu (2).
        pub fn oracle_share_program(number: c_int) -> *mut Program;
    }
}

/// `sv_ents_csqc.c`
pub mod sv_ents_csqc {
    use super::*;
    use core::ffi::c_void;
    use dp_ffi::message::Message;
    use dp_ffi::server::Client;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrameCSQC_LostFrame(client: *mut Client, framenum: c_int);
        pub fn c_EntityFrameCSQC_WriteFrame(
            msg: *mut Message,
            maxsize: c_int,
            numnumbers: c_int,
            numbers: *const u16,
            framenum: c_int,
        ) -> bool;

        /// Two clients. The server works on the second, which is `size` bytes behind the
        /// first, see [`oracle_shared_layout`].
        pub fn oracle_clients() -> *mut c_void;
        pub fn oracle_free_clients(clients: *mut c_void);
        /// Prepares the server and its program, for all threads. There are `count`
        /// entities. The game writes up to `space` bytes for each, which has to be one
        /// less than a power of two, and changes something else in one of `surprises`
        /// times, or never if that is 0.
        pub fn oracle_share(
            clients: *mut c_void,
            message: *mut Message,
            seed: u32,
            count: c_int,
            players: c_int,
            shuffle: c_int,
            space: c_int,
            surprises: c_int,
            quiet: bool,
        );
        /// The functions that send the entities. Returns how many entities there are.
        pub fn oracle_shared(send: *mut c_int) -> c_int;
        /// Sizes, places and other numbers. Returns how many.
        pub fn oracle_shared_layout(out: *mut usize) -> usize;
    }
}

/// `sv_ents.c`
pub mod sv_ents {
    use super::*;
    use dp_ffi::database::Database;
    use dp_ffi::message::Message;
    use dp_ffi::program::Entity;
    use dp_ffi::server::Client;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityState_WriteUpdate(
            ent: *const EntityState,
            msg: *mut Message,
            delta: *const EntityState,
        );
        pub fn c_EntityFrame_WriteFrame(
            msg: *mut Message,
            maxsize: c_int,
            d: *mut Database,
            numstates: c_int,
            states: *const *const EntityState,
            viewentnum: c_int,
        ) -> bool;
        pub fn c_SV_WriteEntitiesToClient(
            client: *mut Client,
            clent: *mut Entity,
            msg: *mut Message,
            maxsize: c_int,
        );

        /// Prepares the server after `oracle_share`, for all threads: its entities, the last
        /// mark, how many of 16 are hidden, and in one of how many times something changes
        /// that the game controls.
        pub fn oracle_sight(
            seed: u32,
            states: *const EntityState,
            count: c_int,
            mark: c_int,
            hidden: c_int,
            surprises: c_int,
            has_world: bool,
            quiet: bool,
        );
        /// Sets `sv_cullentities_stats`, and the settings for the prediction.
        pub fn oracle_set_sight(stats: c_int, prediction: c_int, time: f32);
        /// Sets where an entity is, how it moves, and where its eyes are.
        pub fn oracle_place_entity(
            number: c_int,
            origin: *const [f32; 3],
            velocity: *const [f32; 3],
            offset: *const [f32; 3],
        );
        /// Prints what the server has chosen, and copies as many of its states as the program
        /// has space for entities.
        pub fn oracle_seen(message: *const Message, states: *mut EntityState);
        /// Sizes, places and other numbers. Returns how many.
        pub fn oracle_sight_layout(out: *mut usize) -> usize;
    }
}

/// `sv_ents5.c`
pub mod sv_ents5 {
    use super::*;
    use core::ffi::{c_uint, c_void};
    use dp_ffi::message::Message;
    use dp_ffi::model::Model;
    use dp_ffi::sv_ents5::Database;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrame5_AllocDatabase(pool: *mut c_void) -> *mut Database;
        pub fn c_EntityFrame5_FreeDatabase(d: *mut Database);
        pub fn c_EntityFrame5_LostFrame(d: *mut Database, framenum: c_int);
        pub fn c_EntityFrame5_AckFrame(d: *mut Database, framenum: c_int);
        pub fn c_EntityFrame5_WriteFrame(
            msg: *mut Message,
            maxsize: c_int,
            d: *mut Database,
            numstates: c_int,
            states: *const *const EntityState,
            viewentnum: c_int,
            movesequence: c_uint,
            need_empty: bool,
        ) -> bool;

        /// Sets the time, and how many bones the third and fourth of the models have that
        /// repeat every five numbers. The second and third have animations.
        pub fn oracle_animated_models(bones: c_int, more_bones: c_int, time: f64);
        pub fn SV_GetModelByIndex(index: c_int) -> *const Model;
        /// Sets the skeleton that an entity of the program has.
        pub fn oracle_set_skeleton(number: c_int, skeleton: *const [usize; 2]);
        /// Sets how many players there can be.
        pub fn oracle_players(maxclients: c_int);
        /// Sizes and places. Returns how many.
        pub fn oracle_database5_layout(out: *mut usize) -> usize;
    }
}

/// `cl_collision.c`
pub mod cl_collision {
    use super::*;
    use dp_ffi::cl_collision::{Drawn, Trace};
    use dp_ffi::model::Model;
    use dp_ffi::program::{Entity, Program};
    use dp_math::vector::Vec3;

    /// The model of a box.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Brick {
        /// Its corners. Then those if it can turn around the vertical axis, or in any way.
        pub bounds: [[Vec3; 2]; 3],
        /// `SUPERCONTENTS_` bits.
        pub contents: c_int,
        /// Bits for the functions that it has: for tracing boxes, lines, lines against
        /// surfaces, and points, for rounding up boxes, and for finding a free place.
        pub functions: c_int,
    }

    /// The client's settings, and what else a scene needs.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Scene {
        /// The number of the map's model, or -1.
        pub world: c_int,
        /// How many entities the server sent.
        pub things: c_int,
        /// How many entities the client's program has.
        pub bodies: c_int,
        /// The first of the server's entities after the world are players.
        pub players: c_int,
        /// The one of this client.
        pub this_player: c_int,
        /// `gamemode_t`
        pub game: c_int,
        /// `sv_debugmove`
        pub debug: c_int,
        /// `chase_active`
        pub chase: c_int,
        /// `cl_areagrid_link_SOLID_NOT`
        pub link_all: c_int,
        /// After how many traces against models the frame is abandoned, or 0.
        pub patience: c_int,
        /// Whether nothing is printed.
        pub quiet: bool,
        /// The box of players.
        pub player: [Vec3; 2],
    }

    /// An entity that the server sent.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Thing {
        /// The number of its model, or -1.
        pub model: c_int,
        /// Where it is.
        pub origin: Vec3,
        /// How it is turned.
        pub angles: Vec3,
        /// How opaque it is.
        pub alpha: f32,
        /// `EF_` bits that the renderer uses.
        pub effects: c_int,
        /// `RENDER_` bits.
        pub flags: c_int,
        /// `EF_` bits from the server.
        pub sent_effects: c_int,
        /// The frame of its model. Odd ones have bones.
        pub frame: c_int,
        /// The points of a player.
        pub points: c_int,
        /// Whether it exists.
        pub active: bool,
        /// Whether it is a part of the map.
        pub map: bool,
        /// Whether a player has a name.
        pub named: bool,
    }

    /// An entity of the client's program, except its fields.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Body {
        /// The first frame of its model.
        pub frame: c_int,
        /// How much that counts.
        pub weight: f32,
        /// Stands for its bones, or 0.
        pub bones: c_int,
        /// Whether it isn't used.
        pub free: bool,
    }

    /// How many models there can be.
    pub const BRICKS: usize = 16;
    /// How many entities a program can have.
    pub const BODIES: usize = 64;
    /// Where the fields of the program's entities are.
    #[allow(missing_docs)]
    pub mod place {
        pub const SOLID: usize = 0;
        pub const MINS: usize = 1;
        pub const MAXS: usize = 4;
        pub const ORIGIN: usize = 7;
        pub const ANGLES: usize = 10;
        pub const SPEED: usize = 13;
        pub const FLAGS: usize = 16;
        /// This is an integer.
        pub const OWNER: usize = 17;
        pub const GROUP: usize = 18;
        pub const MODEL: usize = 19;
        pub const HIT_CONTENTS: usize = 20;
        /// How many numbers each entity has.
        pub const COUNT: usize = 27;
    }

    /// The type of [`CL_TraceLine`](dp_ffi::cl_collision::CL_TraceLine).
    pub type TraceLine = unsafe extern "C" fn(
        *const Vec3,
        *const Vec3,
        c_int,
        *mut Entity,
        c_int,
        c_int,
        c_int,
        f32,
        bool,
        bool,
        *mut c_int,
        bool,
        bool,
    ) -> Trace;
    /// The type of [`CL_TraceBox`](dp_ffi::cl_collision::CL_TraceBox).
    pub type TraceBox = unsafe extern "C" fn(
        *const Vec3,
        *const Vec3,
        *const Vec3,
        *const Vec3,
        c_int,
        *mut Entity,
        c_int,
        c_int,
        c_int,
        f32,
        bool,
        bool,
        *mut c_int,
        bool,
    ) -> Trace;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CL_SelectTraceLine(
            start: *const Vec3,
            end: *const Vec3,
            impact: *mut Vec3,
            normal: *mut Vec3,
            hitent: *mut c_int,
            ignoreent: *const Drawn,
        ) -> f32;
        pub fn c_CL_FindNonSolidLocation(in_: *const Vec3, out: *mut Vec3, radius: f32);
        pub fn c_CL_GetModelByIndex(modelindex: c_int) -> *mut Model;
        pub fn c_CL_GetModelFromEdict(ed: *mut Entity) -> *mut Model;
        pub fn c_CL_LinkEdict(ent: *mut Entity);
        pub fn c_CL_GenericHitSuperContentsMask(passedict: *const Entity) -> c_int;
        pub fn c_CL_TracePoint(
            start: *const Vec3,
            kind: c_int,
            passedict: *mut Entity,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            hitnetworkbrushmodels: bool,
            hitnetworkplayers: bool,
            hitnetworkentity: *mut c_int,
            hitcsqcentities: bool,
        ) -> Trace;
        pub fn c_CL_TraceLine(
            start: *const Vec3,
            end: *const Vec3,
            kind: c_int,
            passedict: *mut Entity,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
            hitnetworkbrushmodels: bool,
            hitnetworkplayers: bool,
            hitnetworkentity: *mut c_int,
            hitcsqcentities: bool,
            hitsurfaces: bool,
        ) -> Trace;
        pub fn c_CL_TraceBox(
            start: *const Vec3,
            mins: *const Vec3,
            maxs: *const Vec3,
            end: *const Vec3,
            kind: c_int,
            passedict: *mut Entity,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
            extend: f32,
            hitnetworkbrushmodels: bool,
            hitnetworkplayers: bool,
            hitnetworkentity: *mut c_int,
            hitcsqcentities: bool,
        ) -> Trace;
        pub fn c_CL_Cache_TraceLineSurfaces(
            start: *const Vec3,
            end: *const Vec3,
            kind: c_int,
            hitsupercontentsmask: c_int,
            skipsupercontentsmask: c_int,
            skipmaterialflagsmask: c_int,
        ) -> Trace;

        /// Makes the models. Their numbers are one more than their places, and from the last
        /// one backwards -1, -2 and so on. The first is also the last one possible.
        pub fn oracle_scene_models(bricks: *const Brick, count: c_int);
        /// Makes a scene for the client, with the program that it returns. Its entities have
        /// [`place::COUNT`] fields each, and aren't in the world yet.
        pub fn oracle_scene(
            scene: *const Scene,
            things: *const Thing,
            bodies: *const Body,
            fields: *mut f32,
        ) -> *mut Program;
        /// Changes how patient the scene is.
        pub fn oracle_scene_patience(patience: c_int);
        /// The place of a model, or -1.
        pub fn oracle_scene_model(model: *const Model) -> c_int;
        /// How an entity of the server is drawn.
        pub fn oracle_scene_thing(number: c_int) -> *mut Drawn;
        /// Like `oracle_model_layout`.
        pub fn oracle_scene_layout(out: *mut usize) -> usize;
    }
}

/// `cl_ents.c`
pub mod cl_ents {
    use super::*;
    use dp_ffi::database::Database;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityState_ReadExtendBits() -> c_int;
        pub fn c_EntityState_ReadFields(e: *mut EntityState, bits: u32);
        pub fn c_EntityFrame_AddFrame_Client(
            d: *mut Database,
            eye: *const f32,
            number: c_int,
            count: c_int,
            states: *const EntityState,
        );
        pub fn c_EntityFrame_CL_ReadFrame();
        pub fn c_EntityFrame_MostRecentlyRecievedFrameNum(d: *const Database) -> c_int;
        /// What the client remembers, or null.
        pub fn oracle_history() -> *mut Database;
        /// The same, but the client forgets it.
        pub fn oracle_take_history() -> *mut Database;
    }
}

/// `cl_ents4.c`
pub mod cl_ents4 {
    use dp_ffi::database4::Database;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrame4_CL_ReadFrame();
        /// What the client remembers, or null.
        pub fn oracle_history4() -> *mut Database;
        /// The same, but the client forgets it.
        pub fn oracle_take_history4() -> *mut Database;
    }
}

/// `cl_ents5.c`
pub mod cl_ents5 {
    use super::*;
    use dp_ffi::model::Model;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrame5_CL_ReadFrame();
        /// Sets the time of the client, and whether it has a model for every number except
        /// 0 instead of four out of five.
        pub fn oracle_view_skeletons(time: f64, always: bool);
        pub fn oracle_move_sequence() -> u32;
        /// Frees the skeletons of the client. Each has 16 bytes, with the address of the
        /// bones at `place`.
        pub fn oracle_free_skeletons(place: usize);
        pub fn CL_GetModelByIndex(index: c_int) -> *const Model;
    }
}

/// `cl_ents_nq.c`
pub mod cl_ents_nq {
    use super::*;
    use dp_ffi::message::Message;
    use dp_net::entity::EntityState;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityFrameQuake_ReadEntity(bits: c_int);
        pub fn c_EntityFrameQuake_ISeeDeadEntities();

        /// The message that the client reads.
        pub static mut cl_message: Message;
        /// Prepares the client of all threads, with a baseline and a current state for each
        /// of `count` entities, and whether they are known and active.
        pub fn oracle_view(
            count: c_int,
            space: c_int,
            protocol: c_int,
            time: f64,
            states: *const [EntityState; 2],
            known: *const u8,
            active: *const u8,
        );
        /// When the server sent the next message.
        pub fn oracle_view_time(time: f64);
        pub fn oracle_free_view();
        /// Copies the baseline, the previous and the current state of each entity, whether
        /// it is known and active, and seven numbers, the first of which is how much space
        /// for states this needs. If `states` is null, only gets the numbers.
        pub fn oracle_viewed(
            states: *mut [EntityState; 3],
            known: *mut u8,
            active: *mut u8,
            numbers: *mut c_int,
        );
    }
}

/// `cl_ents_qw.c`
pub mod cl_ents_qw {
    use super::*;
    use core::ffi::c_uint;
    use dp_ffi::cl_ents_qw::Database;

    /// What the client keeps for QuakeWorld (`quakeworldclient_t` in `engine.c`).
    #[repr(C)]
    #[derive(Clone, Debug, PartialEq)]
    #[allow(missing_docs, reason = "named like in the engine")]
    pub struct Client {
        pub maxclients: c_int,
        pub playerentity: c_int,
        pub modelindex_player: c_int,
        pub incoming_sequence: c_uint,
        pub outgoing_sequence: c_uint,
        pub validsequence: c_uint,
        pub deltasequence: [c_uint; 64],
        pub stats: [c_int; 256],
        pub viewangles: [f32; 3],
        pub mpunchangle: [[f32; 3]; 2],
        pub mpunchvector: [[f32; 3]; 2],
        pub mvelocity: [[f32; 3]; 2],
        pub mviewzoom: [f32; 2],
        pub idealpitch: f32,
        /// How much players lean, and at which speed.
        pub roll: [f32; 2],
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_EntityStateQW_ReadPlayerUpdate();
        pub fn c_EntityFrameQW_AllocDatabase(pool: *mut c_void) -> *mut Database;
        pub fn c_EntityFrameQW_FreeDatabase(d: *mut Database);
        pub fn c_EntityFrameQW_CL_ReadFrame(delta: bool);
        /// Changes the client.
        pub fn oracle_set_quakeworld(client: *const Client);
        /// Copies what it has.
        pub fn oracle_quakeworld(client: *mut Client);
        /// The snapshots of the client, or null.
        pub fn oracle_snapshots() -> *mut Database;
        /// The same, but the client forgets them.
        pub fn oracle_take_snapshots() -> *mut Database;
        /// `sizeof` and `offsetof` values. Returns how many.
        pub fn oracle_quakeworld_layout(out: *mut usize) -> usize;
    }
}

/// `cap_ogg.c`, and libraries that it uses.
pub mod cap_ogg {
    use super::*;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_SCR_CaptureVideo_Ogg_Available() -> bool;
        pub fn c_SCR_CaptureVideo_Ogg_BeginVideo();
        pub fn c_SCR_CaptureVideo_Ogg_CloseDLL();
        pub fn c_SCR_CaptureVideo_Ogg_Init();

        /// How the libraries that a test makes up behave: what is random, which of them isn't
        /// there, or -1, which of three functions fails, or 0, whether flushing says so at the
        /// end, and whether they don't print anything.
        pub fn oracle_set_encoder(
            seed: c_uint,
            missing: c_int,
            failing: c_int,
            errors: bool,
            quiet: bool,
        );
        /// How many things they haven't freed.
        pub fn oracle_encoder_objects() -> c_int;
        /// After `oracle_prepare_video`: for how many speakers the sound is.
        pub fn oracle_set_speakers(count: c_int);
        /// The layout of the structures. Returns how many numbers there are, at most 64.
        pub fn oracle_encoder_layout(out: *mut usize) -> usize;
    }
}

/// `cd_shared.c`
pub mod cd_shared {
    use super::*;

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CDAudio_GetPosition() -> f32;
        pub fn c_CDAudio_Init() -> c_int;
        pub fn c_CDAudio_Pause();
        pub fn c_CDAudio_Play(track: c_int, looping: bool);
        pub fn c_CDAudio_Resume();
        pub fn c_CDAudio_Shutdown();
        pub fn c_CDAudio_Startup() -> c_int;
        pub fn c_CDAudio_Stop();
        pub fn c_CDAudio_Update();

        /// The setting with this name that this thread has registered last, or null.
        pub fn oracle_find_setting(name: *const c_char) -> *mut c_void;
        /// The names of the files that exist, with line breaks around them, the place where a
        /// channel is, and the volume for music.
        pub fn oracle_set_music(names: *const c_char, position: f32, volume: f32);
        /// Starts the random sequence of the C library.
        pub fn srand(seed: c_uint);
    }
}

/// `csprogs.c`, with a program whose functions a test makes up.
pub mod csprogs {
    use super::*;
    use dp_ffi::csprogs::*;
    use dp_ffi::message::Message;
    use dp_ffi::program::{Entity, Program};
    use dp_math::matrix::Matrix;
    use dp_math::vector::Vec3;

    functions! {
        c_CL_VM_PreventInformationLeaks CL_VM_PreventInformationLeaks();
        c_CL_VM_UpdateDmgGlobals CL_VM_UpdateDmgGlobals(dmg_take: c_int, dmg_save: c_int, dmg_origin: *const Vec3);
        c_CSQC_UpdateNetworkTimes CSQC_UpdateNetworkTimes(newtime: f64, oldtime: f64);
        c_CSQC_Predraw CSQC_Predraw(ed: *mut Entity);
        c_CSQC_Think CSQC_Think(ed: *mut Entity);
        c_CSQC_AddRenderEdict CSQC_AddRenderEdict(ed: *mut Entity, edictnum: c_int) -> bool;
        c_CL_VM_InputEvent CL_VM_InputEvent(eventtype: c_int, x: f32, y: f32) -> bool;
        c_CL_VM_UpdateView CL_VM_UpdateView(frametime: f64) -> bool;
        c_CL_VM_DrawHud CL_VM_DrawHud(frametime: f64);
        c_CL_VM_ConsoleCommand CL_VM_ConsoleCommand(text: *const c_char, textlen: usize) -> bool;
        c_CL_VM_Parse_TempEntity CL_VM_Parse_TempEntity() -> bool;
        c_CL_VM_Parse_StuffCmd CL_VM_Parse_StuffCmd(msg: *const c_char, msg_len: usize);
        c_CSQC_AddPrintText CSQC_AddPrintText(msg: *const c_char, msg_len: usize);
        c_CL_VM_Parse_CenterPrint CL_VM_Parse_CenterPrint(msg: *const c_char, msg_len: usize);
        c_CL_VM_UpdateIntermissionState CL_VM_UpdateIntermissionState(intermission: c_int);
        c_CL_VM_UpdateShowingScoresState CL_VM_UpdateShowingScoresState(showingscores: c_int);
        c_CL_VM_Event_Sound CL_VM_Event_Sound(sound_num: c_int, fvolume: f32, channel: c_int, attenuation: f32, ent: c_int, pos: *const Vec3, flags: c_int, speed: f32) -> bool;
        c_CSQC_ReadEntities CSQC_ReadEntities();
        c_MakeDownloadPacket MakeDownloadPacket(filename: *const c_char, data: *mut u8, len: usize, crc: c_int, cnt: c_int, buf: *mut Message, protocol: c_int) -> bool;
        c_CL_VM_Init CL_VM_Init();
        c_CL_VM_ShutDown CL_VM_ShutDown();
        c_CL_VM_GetEntitySoundOrigin CL_VM_GetEntitySoundOrigin(entnum: c_int, out: *mut Vec3) -> bool;
        c_CL_VM_TransformView CL_VM_TransformView(entnum: c_int, viewmatrix: *mut Matrix, clipplane: *mut [f32; 4], visorigin: *mut Vec3) -> bool;
    }

    /// How the client and its program are (`sharedinfo_t` in `engine.c`).
    #[repr(C)]
    #[derive(Clone, Debug)]
    #[allow(missing_docs, reason = "named like in the engine")]
    pub struct Setup {
        pub seed: c_uint,
        /// After how many calls the frame is abandoned, or 0 for never.
        pub patience: c_int,
        /// Whether to do as little as possible, and print nothing.
        pub quiet: bool,
        /// Whether the program is loaded, and whether loading works.
        pub loaded: bool,
        pub loads: bool,
        /// Whether the world has no entities. Otherwise they can be there from before.
        pub world: bool,
        pub showscores: bool,
        pub onground: bool,
        pub inwater: bool,
        pub demoplayback: bool,
        pub demorecording: bool,
        pub players: bool,
        /// The numbers of the program's functions.
        pub functions: [c_int; 16],
        pub time: f64,
        pub realtime: f64,
        pub playerentity: c_int,
        pub viewentity: c_int,
        pub realplayerentity: c_int,
        pub maxclients: c_int,
        pub gametype: c_int,
        pub islocalgame: c_int,
        pub intermission: c_int,
        pub health: c_int,
        pub protocol: c_int,
        pub key_dest: c_int,
        pub numentities: c_int,
        pub maxentities: c_int,
        pub numtempentities: c_int,
        pub usedemoprogs: c_int,
        pub lowres: c_int,
        pub conwidth: c_int,
        pub conheight: c_int,
        pub deathscoreboard: c_int,
        pub noplayershadow: c_int,
        pub fullbright: c_int,
        pub width: c_int,
        pub height: c_int,
        pub progcrc: c_int,
        pub progsize: c_int,
        pub servermovesequence: c_uint,
        pub sequence: c_uint,
        pub buttons: c_int,
        /// How much of a line there is already.
        pub text_length: c_int,
        /// Bits for `nextthink`, `frame` and `think`, which the program then doesn't have.
        pub missing: c_int,
        pub recorded_size: c_int,
        pub recorded_crc: c_int,
        /// Null, or a program from a demo.
        pub caught: *const u8,
        pub caught_size: c_int,
        /// The functions that a loaded program has, with line breaks between them.
        pub functionnames: *const c_char,
        pub globals: *const f32,
        pub fields: *const f32,
        pub free: *const bool,
        pub message: *mut u8,
        pub message_size: c_int,
    }

    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CL_VM_GetViewEntity() -> c_int;
        pub fn CL_VM_GetViewEntity() -> c_int;
        pub static mut c_cl_reqfields: Required;
        pub static mut c_cl_reqglobals: Required;
        pub static mut c_gamename: *const c_char;
        pub static mut gamename: *const c_char;

        /// Prepares the client of all threads.
        pub fn oracle_shared_client(setup: *const Setup);
        /// Prints what has changed.
        pub fn oracle_print_shared();
        pub fn oracle_shared_entity(number: c_int) -> *mut Entity;
        /// Puts all entities into the world.
        pub fn oracle_link_shared();
        /// Copies the program, with the functions that the engine calls.
        pub fn oracle_keep_hooks(hooks: *mut Program);
        /// Calls one of them.
        pub fn oracle_call_hook(hooks: *const Program, hook: c_int, entity: c_int);
        /// Offsets from the C headers, and constants. Return how many.
        pub fn oracle_csqc_layout(out: *mut usize) -> usize;
        pub fn oracle_csqc_constants(out: *mut c_int) -> usize;
    }
}

/// `zone.c`
pub mod zone {
    use super::*;
    use dp_ffi::zone::Setting;
    use dp_ffi::zone::{Array, Pool};
    #[allow(missing_docs, non_upper_case_globals)]
    unsafe extern "C" {
        pub static mut c_developer_memory: Setting;
        pub static mut c_developer_memorydebug: Setting;
        pub static mut c_developer_memoryreportlargerthanmb: Setting;
        pub static mut c_sys_memsize_physical: Setting;
        pub static mut c_sys_memsize_virtual: Setting;
        pub static mut c_tempmempool: *mut Pool;
        pub static mut c_zonemempool: *mut Pool;
        pub static mut c_mem_bigendian: bool;
        pub fn c__Mem_Alloc(
            pool: *mut Pool,
            old: *mut c_void,
            size: usize,
            alignment: usize,
            file: *const c_char,
            line: c_int,
        ) -> *mut c_void;
        pub fn c__Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
        pub fn c__Mem_AllocPool(
            name: *const c_char,
            flags: c_uint,
            parent: *mut Pool,
            file: *const c_char,
            line: c_int,
        ) -> *mut Pool;
        pub fn c__Mem_FreePool(pointer: *mut *mut Pool, file: *const c_char, line: c_int);
        pub fn c__Mem_EmptyPool(pool: *mut Pool, file: *const c_char, line: c_int);
        pub fn c__Mem_CheckSentinels(data: *mut c_void, file: *const c_char, line: c_int);
        pub fn c__Mem_CheckSentinelsGlobal(file: *const c_char, line: c_int);
        pub fn c__Mem_strdup(
            pool: *mut Pool,
            text: *const c_char,
            file: *const c_char,
            line: c_int,
        ) -> *mut c_char;
        pub fn c_Mem_IsAllocated(pool: *mut Pool, data: *const c_void) -> bool;
        pub fn c_Mem_TotalAllocated() -> usize;
        pub fn c_Mem_PrintStats();
        pub fn c_Mem_PrintList(smallest: usize);
        pub fn c_Memory_Init();
        pub fn c_Memory_Init_Commands();
        pub fn c_Memory_Shutdown();
        pub fn c_Mem_ExpandableArray_NewArray(
            array: *mut Array,
            pool: *mut Pool,
            record_size: usize,
            piece: c_int,
        );
        pub fn c_Mem_ExpandableArray_FreeArray(array: *mut Array);
        pub fn c_Mem_ExpandableArray_AllocRecord(array: *mut Array) -> *mut c_void;
        pub fn c_Mem_ExpandableArray_FreeRecord(array: *mut Array, record: *mut c_void);
        pub fn c_Mem_ExpandableArray_IndexRange(array: *const Array) -> usize;
        pub fn c_Mem_ExpandableArray_RecordAtIndex(
            array: *const Array,
            index: usize,
        ) -> *mut c_void;

        /// Calls a function that may end the engine. Returns whether it did.
        pub fn oracle_catch_with(
            call: unsafe extern "C" fn(*mut c_void),
            data: *mut c_void,
        ) -> bool;
        pub fn oracle_try_command(
            command: unsafe extern "C" fn(*mut c_void),
            count: c_int,
            words: *const *const c_char,
        ) -> bool;
        pub fn oracle_same_setting(a: *const c_void, b: *const c_void) -> bool;
        pub fn oracle_memory_layout(out: *mut usize) -> usize;
        pub fn oracle_set_arguments(count: c_int, arguments: *const *const c_char);
        pub fn oracle_written(length: *mut usize) -> *const u8;
        /// Whether the last byte of what is written to files is missing.
        pub fn oracle_write_less(less: bool);
        /// Calls something with each text for the console, but not while it runs already. `None`
        /// ends this.
        pub fn oracle_while_printing(
            call: Option<unsafe extern "C" fn(*mut c_void)>,
            data: *mut c_void,
        );
        pub fn Bridge_FrameCounter() -> *mut c_uint;
        /// The function of a command.
        pub fn oracle_known_command(name: *const c_char) -> unsafe extern "C" fn(*mut c_void);
    }
}

/// SplitMix64: small, seedable, and good enough to generate test input.
pub struct Rng(pub u64);

impl Rng {
    /// The next 64 random bits.
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `bound`.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.bits() % bound as u64) as usize
    }

    /// A number in -1..1.
    pub fn signed(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }

    /// `len` random bytes.
    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.bits() as u8).collect()
    }
}
