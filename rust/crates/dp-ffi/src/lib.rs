//! C entry points for the engine modules that have been migrated to Rust.
//!
//! This and `dp-memory`, the blocks and pools of `zone.c`, are the only crates in the workspace
//! that contain `unsafe` engine code.
//! Each module exports the symbols of one C file with their original names and
//! signatures, turns raw pointers into slices, and calls a safe crate.

#[cfg(feature = "bih")]
pub mod bih;
#[cfg(feature = "prvm_cmds_buffers")]
mod builtin;
#[cfg(feature = "cap_avi")]
pub mod cap_avi;
#[cfg(feature = "cap_ogg")]
pub mod cap_ogg;
#[cfg(feature = "cd_shared")]
pub mod cd_shared;
#[cfg(feature = "cl_collision")]
pub mod cl_collision;
#[cfg(feature = "cl_demo")]
pub mod cl_demo;
#[cfg(feature = "cl_ents")]
pub mod cl_ents;
#[cfg(feature = "cl_ents4")]
pub mod cl_ents4;
#[cfg(feature = "cl_ents5")]
pub mod cl_ents5;
#[cfg(feature = "cl_ents_nq")]
pub mod cl_ents_nq;
#[cfg(feature = "cl_ents_qw")]
pub mod cl_ents_qw;
#[cfg(any(
    feature = "cl_collision",
    feature = "cl_ents",
    feature = "cl_ents4",
    feature = "cl_ents5",
    feature = "cl_ents_nq",
    feature = "cl_ents_qw",
    feature = "csprogs"
))]
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub mod client;
#[cfg(feature = "collision")]
pub mod collision;
#[cfg(feature = "com_crc16")]
pub mod com_crc16;
#[cfg(feature = "com_ents")]
pub mod com_ents;
#[cfg(feature = "com_ents4")]
pub mod com_ents4;
#[cfg(feature = "com_game")]
pub mod com_game;
#[cfg(feature = "com_infostring")]
pub mod com_infostring;
#[cfg(feature = "com_msg")]
pub mod com_msg;
#[cfg(feature = "csprogs")]
pub mod csprogs;
#[cfg(feature = "curves")]
pub mod curves;
#[cfg(feature = "cvar")]
pub mod cvar;
#[cfg(any(feature = "cl_ents", feature = "com_ents", feature = "sv_ents"))]
pub mod database;
#[cfg(any(feature = "cl_ents4", feature = "com_ents4", feature = "sv_ents4"))]
pub mod database4;
#[cfg(any(feature = "cl_demo", feature = "sv_demo"))]
mod demo;
#[cfg(feature = "dpvsimpledecode")]
pub mod dpvsimpledecode;
#[cfg(any(feature = "cl_collision", feature = "csprogs"))]
pub mod drawn;
#[cfg(any(
    feature = "cl_demo",
    feature = "csprogs",
    feature = "dpvsimpledecode",
    feature = "fs_files",
    feature = "image",
    feature = "model_alias",
    feature = "model_shared_materials",
    feature = "palette",
    feature = "prvm_cmds_buffers",
    feature = "prvm_edict",
    feature = "sv_save",
    feature = "wad"
))]
mod file;
#[cfg(feature = "filematch")]
pub mod filematch;
#[cfg(feature = "fractalnoise")]
pub mod fractalnoise;
#[cfg(feature = "fs_files")]
pub mod fs_files;
#[cfg(feature = "gl_rmain_framedata")]
pub mod gl_rmain_framedata;
#[cfg(feature = "hmac")]
pub mod hmac;
#[cfg(feature = "image")]
pub mod image;
#[cfg(any(
    feature = "mod_skeletal_animatevertices_generic",
    feature = "mod_skeletal_animatevertices_sse"
))]
mod lanes;
#[cfg(any(feature = "cap_ogg", feature = "snd_ogg", feature = "snd_xmp"))]
mod library;
#[cfg(any(feature = "model_alias", feature = "model_brush_quake3"))]
pub(crate) mod loading;
#[cfg(feature = "mathlib")]
pub mod mathlib;
#[cfg(feature = "matrixlib")]
pub mod matrixlib;
#[cfg(feature = "mdfour")]
pub mod mdfour;
#[cfg(feature = "meshqueue")]
pub mod meshqueue;
#[cfg(any(
    feature = "cl_collision",
    feature = "cl_demo",
    feature = "cl_ents",
    feature = "cl_ents4",
    feature = "cl_ents5",
    feature = "cl_ents_nq",
    feature = "cl_ents_qw",
    feature = "com_msg",
    feature = "csprogs",
    feature = "protocol",
    feature = "sv_demo",
    feature = "sv_ents",
    feature = "sv_ents4",
    feature = "sv_ents5",
    feature = "sv_ents_csqc",
    feature = "sv_ents_nq"
))]
pub mod message;
#[cfg(any(
    feature = "mod_skeletal_animatevertices_generic",
    feature = "mod_skeletal_animatevertices_sse"
))]
pub mod mod_skeletal;
#[cfg(feature = "mod_skeletal_animatevertices_generic")]
pub mod mod_skeletal_animatevertices_generic;
#[cfg(feature = "mod_skeletal_animatevertices_sse")]
pub mod mod_skeletal_animatevertices_sse;
#[cfg(any(
    feature = "cl_collision",
    feature = "cl_ents5",
    feature = "collision",
    feature = "csprogs",
    feature = "mod_skeletal_animatevertices_generic",
    feature = "mod_skeletal_animatevertices_sse",
    feature = "model_alias",
    feature = "model_brush_bsp",
    feature = "model_brush_portals",
    feature = "model_shared_geometry",
    feature = "model_shared_materials",
    feature = "model_shared_mesh",
    feature = "model_sprite",
    feature = "portals",
    feature = "r_lightning",
    feature = "r_sprites",
    feature = "r_stats",
    feature = "sv_ents5"
))]
pub mod model;
#[cfg(feature = "model_alias")]
pub mod model_alias;
#[cfg(feature = "model_brush_bsp")]
pub mod model_brush_bsp;
#[cfg(feature = "model_brush_hulls")]
pub mod model_brush_hulls;
#[cfg(feature = "model_brush_portals")]
pub mod model_brush_portals;
#[cfg(feature = "model_brush_quake3")]
pub mod model_brush_quake3;
#[cfg(feature = "model_brush_trace")]
pub mod model_brush_trace;
#[cfg(feature = "model_brush_tree")]
pub mod model_brush_tree;
#[cfg(feature = "model_shared_geometry")]
pub mod model_shared_geometry;
#[cfg(feature = "model_shared_materials")]
pub mod model_shared_materials;
#[cfg(feature = "model_shared_mesh")]
pub mod model_shared_mesh;
#[cfg(feature = "model_sprite")]
pub mod model_sprite;
#[cfg(feature = "palette")]
pub mod palette;
#[cfg(feature = "phys")]
pub mod phys;
#[cfg(feature = "polygon")]
pub mod polygon;
#[cfg(any(
    feature = "fs_files",
    feature = "model_alias",
    feature = "model_brush_portals",
    feature = "model_brush_tree",
    feature = "model_shared_geometry",
    feature = "model_shared_materials",
    feature = "prvm_cmds_buffers",
    feature = "prvm_edict",
    feature = "sv_save"
))]
pub mod pool;
#[cfg(feature = "portals")]
pub mod portals;
#[cfg(any(
    feature = "mod_skeletal_animatevertices_generic",
    feature = "mod_skeletal_animatevertices_sse",
    feature = "model_alias"
))]
pub mod poses;
#[cfg(any(
    feature = "cl_collision",
    feature = "csprogs",
    feature = "phys",
    feature = "prvm_cmds_buffers",
    feature = "prvm_edict",
    feature = "prvm_exec",
    feature = "sv_demo",
    feature = "sv_ents",
    feature = "sv_ents4",
    feature = "sv_ents5",
    feature = "sv_ents_csqc",
    feature = "sv_ents_nq",
    feature = "sv_move",
    feature = "sv_save",
    feature = "world"
))]
pub mod program;
#[cfg(feature = "protocol")]
pub mod protocol;
#[cfg(feature = "prvm_cmds_buffers")]
pub mod prvm_cmds_buffers;
#[cfg(feature = "prvm_edict")]
pub mod prvm_edict;
#[cfg(feature = "prvm_exec")]
pub mod prvm_exec;
#[cfg(feature = "r_explosion")]
pub mod r_explosion;
#[cfg(feature = "r_lightning")]
pub mod r_lightning;
#[cfg(feature = "r_modules")]
pub mod r_modules;
#[cfg(feature = "r_sky")]
pub mod r_sky;
#[cfg(feature = "r_sprites")]
pub mod r_sprites;
#[cfg(feature = "r_stats")]
pub mod r_stats;
#[cfg(any(feature = "cap_avi", feature = "cap_ogg"))]
pub mod recording;
#[cfg(any(
    feature = "protocol",
    feature = "sv_demo",
    feature = "sv_ents",
    feature = "sv_ents5",
    feature = "sv_ents_csqc",
    feature = "sv_ents_nq"
))]
pub mod server;
#[cfg(any(feature = "model_alias", feature = "model_shared_materials"))]
pub mod skins;
#[cfg(feature = "snd_mem")]
pub mod snd_mem;
#[cfg(feature = "snd_mix")]
pub mod snd_mix;
#[cfg(feature = "snd_ogg")]
pub mod snd_ogg;
#[cfg(feature = "snd_sdl")]
pub mod snd_sdl;
#[cfg(feature = "snd_wav")]
pub mod snd_wav;
#[cfg(feature = "snd_xmp")]
pub mod snd_xmp;
#[cfg(any(
    feature = "snd_mem",
    feature = "snd_mix",
    feature = "snd_ogg",
    feature = "snd_sdl",
    feature = "snd_wav",
    feature = "snd_xmp"
))]
pub mod sound;
#[cfg(feature = "sv_demo")]
pub mod sv_demo;
#[cfg(feature = "sv_ents")]
pub mod sv_ents;
#[cfg(feature = "sv_ents4")]
pub mod sv_ents4;
#[cfg(feature = "sv_ents5")]
pub mod sv_ents5;
#[cfg(feature = "sv_ents_csqc")]
pub mod sv_ents_csqc;
#[cfg(feature = "sv_ents_nq")]
pub mod sv_ents_nq;
#[cfg(feature = "sv_move")]
pub mod sv_move;
#[cfg(feature = "sv_save")]
pub mod sv_save;
#[cfg(feature = "svbsp")]
pub mod svbsp;
#[cfg(feature = "taskqueue")]
pub mod taskqueue;
#[cfg(any(
    feature = "prvm_cmds_buffers",
    feature = "prvm_edict",
    feature = "sv_save"
))]
pub mod text_list;
#[cfg(feature = "thread_sdl")]
pub mod thread_sdl;
#[cfg(feature = "utf8lib")]
pub mod utf8lib;
#[cfg(any(feature = "cap_ogg", feature = "snd_ogg"))]
pub mod vorbis;
#[cfg(feature = "wad")]
pub mod wad;
#[cfg(any(feature = "model_brush_bsp", feature = "model_brush_trace"))]
mod waiting;
#[cfg(feature = "world")]
pub mod world;
#[cfg(feature = "zone")]
pub mod zone;

/// Functions of the C code that the replacements call.
#[allow(dead_code, reason = "which ones are used depends on the features")]
mod engine {
    use core::cell::UnsafeCell;
    use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use core::ptr;
    use core::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

    /// `r_meshbuffer_t`, vertices or their numbers on the graphics card.
    #[repr(C)]
    #[derive(Debug)]
    pub struct MeshBuffer {
        _private: [u8; 0],
    }

    /// `cvar_t`, a setting. C code changes it when the user does.
    #[repr(C)]
    pub struct Setting {
        pub(crate) flags: c_uint,
        pub(crate) name: *const c_char,
        /// The value as it was entered.
        pub string: *const c_char,
        pub(crate) description: *const c_char,
        /// The value as a whole number.
        pub integer: c_int,
        /// The value.
        pub value: f32,
        vector: [f32; 3],
        pub(crate) default: *const c_char,
        /// Called after each change.
        pub(crate) callback: Option<unsafe extern "C" fn(*mut Setting)>,
        /// Other names, and a null pointer after them. Null if there are none.
        pub(crate) aliases: *mut *mut c_char,
        pub(crate) aliases_size: c_int,
        /// The value when the engine had started, or null.
        pub(crate) initial: *const c_char,
        /// For each QuakeC program the global variable that has the value, or -1.
        pub(crate) definitions: [c_int; 3],
        /// The numbers of their texts.
        pub(crate) texts: [c_int; 3],
        /// The list is sorted by name.
        pub(crate) next: *mut Setting,
    }

    impl Setting {
        /// For the client.
        pub const CLIENT: c_uint = 1 << 0;
        /// For the server.
        pub const SERVER: c_uint = 1 << 1;
        /// Saved to the configuration file.
        pub const ARCHIVE: c_uint = 1 << 5;
    }

    /// A setting that belongs to a Rust module.
    #[repr(transparent)]
    pub struct OwnSetting(UnsafeCell<Setting>);

    // SAFETY: numbers that other threads read are read atomically. Only the main thread uses the rest.
    unsafe impl Sync for OwnSetting {}

    impl OwnSetting {
        /// A setting with its default value. It does nothing until it is
        /// registered.
        pub const fn new(
            flags: c_uint,
            name: &'static CStr,
            value: &'static CStr,
            description: &'static CStr,
        ) -> Self {
            Self(UnsafeCell::new(Setting {
                flags,
                name: name.as_ptr(),
                string: value.as_ptr(),
                description: description.as_ptr(),
                integer: 0,
                value: 0.0,
                vector: [0.0; 3],
                default: ptr::null(),
                callback: None,
                aliases: ptr::null_mut(),
                aliases_size: 0,
                initial: ptr::null(),
                definitions: [0; 3],
                texts: [0; 3],
                next: ptr::null_mut(),
            }))
        }

        /// The value as a whole number.
        pub fn integer(&self) -> c_int {
            // SAFETY: always valid. Other threads read some settings while the engine changes
            // them.
            unsafe { AtomicI32::from_ptr(&raw mut (*self.0.get()).integer).load(Relaxed) }
        }

        /// The value.
        pub fn value(&self) -> f32 {
            // SAFETY: as above.
            let bits = unsafe {
                AtomicU32::from_ptr((&raw mut (*self.0.get()).value).cast()).load(Relaxed)
            };
            f32::from_bits(bits)
        }

        /// The value as it was entered.
        pub fn string(&self) -> *const c_char {
            // SAFETY: as above.
            unsafe { (*self.0.get()).string }
        }

        /// Adds it to the engine's list, which sets the value.
        pub fn register(&'static self) {
            // SAFETY: a complete setting that stays where it is.
            unsafe { Cvar_RegisterVariable(self.0.get()) };
        }

        /// Changes the value, as the user could. It has to be registered.
        pub fn change(&'static self, value: f32) {
            // SAFETY: as above.
            unsafe { Cvar_SetValueQuick(self.0.get(), value) };
        }
    }

    /// The start of `sys_t`: how the program was started.
    #[repr(C)]
    pub struct Program {
        argument_count: c_int,
        /// The name of the program, its arguments, and a null pointer.
        pub arguments: *const *const c_char,
    }

    /// `settingsview_t` in `rust/bridge_common.c`: what a source of commands can use.
    #[repr(C)]
    pub struct CommandSettings {
        /// `cvar_state_t`, which starts with a pointer to the first setting.
        pub settings: *mut *mut Setting,
        /// Which of them, as a flag.
        pub flags: c_uint,
    }

    unsafe extern "C" {
        /// The settings for a source of commands (`cmd_state_t`).
        pub fn Bridge_CommandSettings(command: *mut c_void) -> CommandSettings;
        /// Allocates cleared memory from a pool, or changes the size of `data` if
        /// that isn't null. The last two are where the call is, for messages.
        fn _Mem_Alloc(
            pool: *mut c_void,
            data: *mut c_void,
            size: usize,
            alignment: usize,
            file: *const c_char,
            line: c_int,
        ) -> *mut c_void;
        /// Frees memory from [`_Mem_Alloc`].
        fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
        /// The memory pool for everything without one of its own.
        pub static mut zonemempool: *mut c_void;
        /// Makes room at the end of a message (`sizebuf_t`) and returns where it is.
        /// If there is none, either starts the message again, or abandons the
        /// frame with `longjmp` and doesn't return.
        pub fn SZ_GetSpace(message: *mut c_void, length: c_int) -> *mut u8;
        /// Appends bytes to a message, in the same way.
        pub fn SZ_Write(message: *mut c_void, data: *const u8, length: c_int);
        /// Prints to the console.
        pub fn Con_Print(text: *const c_char);
        /// Prints to the console, in the manner of `printf`.
        pub fn Con_Printf(format: *const c_char, ...);
        /// Prints to the console if the user wants messages for developers.
        pub fn Con_DPrint(text: *const c_char);
        /// The same, in the manner of `printf`.
        pub fn Con_DPrintf(format: *const c_char, ...);
        /// Abandons the frame and the game with `longjmp`, with a message in the manner of
        /// `printf`.
        pub fn Host_Error(format: *const c_char, ...) -> !;
        /// Ends the engine, with a message in the manner of `printf`.
        pub fn Sys_Error(format: *const c_char, ...) -> !;
        /// How the program was started. The engine only changes it at the start.
        pub static mut sys: Program;
        /// The place of an argument of the program, or 0 if it isn't there.
        pub fn Sys_CheckParm(name: *const c_char) -> c_int;
        /// Copies a string. Prints a warning if it has to cut it off. The last two are
        /// where the call is.
        pub fn dp__strlcpy(
            to: *mut c_char,
            from: *const c_char,
            size: usize,
            function: *const c_char,
            line: c_uint,
        ) -> usize;
        /// Appends to a string, in the same way.
        pub fn dp__strlcat(
            to: *mut c_char,
            from: *const c_char,
            size: usize,
            function: *const c_char,
            line: c_uint,
        ) -> usize;
        /// Ends the QuakeC program because of an entity that it doesn't have, with
        /// `longjmp`. The last two are where the call is.
        pub fn PRVM_EDICT_NUM_ERROR(
            program: *mut c_void,
            entity: c_uint,
            file: *const c_char,
            line: c_int,
        ) -> c_uint;
        /// Prepares `collision.c` or its replacement.
        pub fn Collision_Init();
        /// Whether curved surfaces are solid.
        pub static mut mod_q3bsp_curves_collisions: Setting;
        /// Whether what is stuck in a wall can move out of it.
        pub static mut mod_q1bsp_traceoutofsolid: Setting;
        /// What is less wide than this counts as a point.
        pub static mut mod_q1bsp_zero_hullsize_cutoff: Setting;
        /// Whether lines through maps of Quake 1 find textures.
        pub static mut sv_gameplayfix_q1bsptracelinereportstexture: Setting;
        /// Whether boxes without a size are traced as lines.
        pub static mut mod_q3bsp_optimizedtraceline: Setting;
        /// Whether the brushes of a map block the view, and not only its leafs.
        pub static mut mod_q3bsp_tracelineofsight_brushes: Setting;
        /// Whether everything counts as visible.
        pub static mut r_novis: Setting;
        /// Whether to draw everything in a strange way.
        pub static mut r_trippy: Setting;
        /// The smallest size of a cell of the grid for finding entities.
        pub static mut sv_areagrid_mingridsize: Setting;
        /// The highest step that something can go up.
        pub static mut sv_stepheight: Setting;
        /// Whether monsters can't walk on steep slopes.
        pub static mut sv_gameplayfix_nostepmoveonsteepslopes: Setting;
        /// How much further traces of movements look than they go.
        pub static mut collision_extendmovelength: Setting;
        /// Reads the number at the start of a string, in the C library's way, or
        /// gives 0.
        pub fn atof(text: *const c_char) -> f64;
        /// The next number of the C library's random sequence, from 0 to
        /// [`RAND_MAX`].
        pub fn rand() -> c_int;
        /// Adds a setting to the list of all settings.
        fn Cvar_RegisterVariable(setting: *mut Setting);
        /// Changes the value of a setting.
        fn Cvar_SetValueQuick(setting: *mut Setting, value: f32);
        /// Like `snprintf`, but returns -1 and prints a warning if the text is too
        /// long.
        pub fn dpsnprintf(buffer: *mut c_char, size: usize, format: *const c_char, ...) -> c_int;
        /// The visible length of a text with color codes where each byte is a
        /// character. If `size` isn't 0, only that many bytes count.
        pub fn COM_StringLengthNoColors(
            text: *const c_char,
            size: usize,
            valid: *mut bool,
        ) -> usize;
        /// Memory for the transforms of a model's bones, aligned to 16 bytes. The
        /// next call reuses it.
        pub fn Mod_Skeletal_AnimateVertices_AllocBuffers(size: usize) -> *mut c_void;
        /// The bone to change for tests, or -1.
        pub static mut r_skeletal_debugbone: Setting;
        /// Which of the 12 numbers of its transform to change.
        pub static mut r_skeletal_debugbonecomponent: Setting;
        /// What to add to it.
        pub static mut r_skeletal_debugbonevalue: Setting;
        /// Factors for the positions of all bones.
        pub static mut r_skeletal_debugtranslatex: Setting;
        pub static mut r_skeletal_debugtranslatey: Setting;
        pub static mut r_skeletal_debugtranslatez: Setting;
        /// Whether to check more and print the results.
        pub static mut developer_extra: Setting;
        /// `r_refdef_t`, the state of the renderer. Only for [`count`].
        static mut r_refdef: c_void;
        /// How much to print about the entities that are sent.
        pub static mut developer_networkentities: Setting;
    }

    /// What follows an argument of the program. `None` if there is no such argument, or
    /// nothing follows it.
    pub fn argument(name: &CStr) -> Option<*const c_char> {
        // SAFETY: nothing changes the arguments meanwhile. The place is less than their
        // number.
        unsafe {
            let place = Sys_CheckParm(name.as_ptr());
            if place == 0 || place + 1 >= sys.argument_count {
                return None;
            }
            let value = *sys.arguments.add(place as usize + 1);
            (!value.is_null()).then_some(value)
        }
    }

    /// Allocates cleared memory for any type. The last two are where the call is,
    /// for messages.
    ///
    /// # Safety
    ///
    /// `pool` must be a memory pool of the engine.
    pub unsafe fn allocate(
        pool: *mut c_void,
        size: usize,
        file: &'static CStr,
        line: u32,
    ) -> *mut c_void {
        // SAFETY: the caller guarantees the pool.
        unsafe {
            _Mem_Alloc(
                pool,
                ptr::null_mut(),
                size,
                16,
                file.as_ptr(),
                line as c_int,
            )
        }
    }

    /// Changes the size of memory from [`allocate`], which moves. What is new is cleared.
    /// If `data` is null, this allocates memory.
    ///
    /// # Safety
    ///
    /// As for [`allocate`] and [`free`].
    pub unsafe fn reallocate(
        pool: *mut c_void,
        data: *mut c_void,
        size: usize,
        file: &'static CStr,
        line: u32,
    ) -> *mut c_void {
        // SAFETY: the caller guarantees this.
        unsafe { _Mem_Alloc(pool, data, size, 16, file.as_ptr(), line as c_int) }
    }

    /// Frees memory from [`allocate`].
    ///
    /// # Safety
    ///
    /// `data` must come from there, and not be used afterwards.
    pub unsafe fn free(data: *mut c_void, file: &'static CStr, line: u32) {
        // SAFETY: the caller guarantees this.
        unsafe { _Mem_Free(data, file.as_ptr(), line as c_int) };
    }

    /// Something that `r_speeds 1` shows, as its place in `r_refdef.stats`.
    #[derive(Clone, Copy, Debug)]
    pub enum Statistic {
        /// Traces that were in the cache.
        TracesKnown = 31,
        /// Traces that had to be done.
        TracesDone = 32,
    }

    /// Where `stats` is in `r_refdef_t`, which is large and changes often. The oracle
    /// compares this with the header.
    pub const STATISTICS: usize = 193_272;

    /// Adds one to a statistic. Only on 64-bit machines, because elsewhere it is in a
    /// different place.
    pub fn count(statistic: Statistic) {
        if cfg!(target_pointer_width = "64") {
            // SAFETY: only the main thread uses it, and the place is right.
            unsafe {
                let place = (&raw mut r_refdef).cast::<u8>().add(STATISTICS);
                *place.cast::<c_int>().add(statistic as usize) += 1;
            }
        }
    }

    /// The largest number that [`rand`] returns.
    pub const RAND_MAX: u32 = if cfg!(windows) { 0x7fff } else { 0x7fff_ffff };

    /// The most text that is handled in one piece, including a terminator.
    pub const MAX_INPUTLINE: c_int = 16384;
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
mod raw {
    use core::ffi::{CStr, c_char, c_int};
    use core::marker::PhantomData;

    /// The bytes of a C string up to its terminator. Unlike [`text`], this doesn't
    /// look for the terminator first.
    #[derive(Clone)]
    pub struct Bytes<'a> {
        next: *const u8,
        string: PhantomData<&'a [u8]>,
    }

    impl Bytes<'_> {
        /// # Safety
        ///
        /// `text` must be terminated, or never be read further than it goes, and
        /// nothing may write to it while this is in use.
        pub unsafe fn new(text: *const c_char) -> Self {
            Self {
                next: text.cast(),
                string: PhantomData,
            }
        }
    }

    impl Iterator for Bytes<'_> {
        type Item = u8;

        #[inline(always)]
        fn next(&mut self) -> Option<u8> {
            // SAFETY: this never goes past the terminator, and the caller of `new`
            // guarantees the rest.
            unsafe {
                let byte = *self.next;
                (byte != 0).then(|| {
                    self.next = self.next.add(1);
                    byte
                })
            }
        }
    }

    /// Borrows `len` values from C. A null pointer or zero length gives an empty
    /// slice, which C callers may pass but [`core::slice::from_raw_parts`]
    /// doesn't accept.
    ///
    /// # Safety
    ///
    /// Unless `data` is null, it must be readable for `len` values, and nothing
    /// may write to them while the slice is alive.
    pub unsafe fn slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
        if data.is_null() || len == 0 {
            return &[];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { core::slice::from_raw_parts(data, len) }
    }

    /// Like [`slice`], but writable.
    ///
    /// # Safety
    ///
    /// Unless `data` is null, it must be readable and writable for `len` values,
    /// and nothing else may use them while the slice is alive.
    pub unsafe fn slice_mut<'a, T>(data: *mut T, len: usize) -> &'a mut [T] {
        if data.is_null() || len == 0 {
            return &mut [];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { core::slice::from_raw_parts_mut(data, len) }
    }

    /// Borrows a C string without its terminator. A null pointer gives an empty
    /// one.
    ///
    /// # Safety
    ///
    /// Unless `text` is null, it must be terminated, and nothing may write to it
    /// while the slice is alive.
    pub unsafe fn text<'a>(text: *const c_char) -> &'a [u8] {
        if text.is_null() {
            return &[];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { CStr::from_ptr(text) }.to_bytes()
    }

    /// A C `int` length, with negative values read as zero.
    pub fn length(len: c_int) -> usize {
        usize::try_from(len).unwrap_or(0)
    }
}
