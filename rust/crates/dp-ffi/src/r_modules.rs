//! Replaces `r_modules.c`; declared in `r_modules.h`.
//!
//! The parts of the renderer say here what to call when it starts or stops, when there is a
//! new map, and when the graphics device was lost or restored.
//!
//! Those functions may use this file again, and leave with `longjmp`. So while they run,
//! nothing here may have a destructor or borrow the list.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};

use dp_render::modules::{Error, Modules, Start};

use crate::engine::{Con_DPrintf, Con_Print, Con_Printf, Setting, Sys_Error};

/// The most modules that there can be.
pub const MAX_MODULES: usize = 20;

/// Something to do for a module. Only the main thread calls it.
pub type Callback = unsafe extern "C" fn();

/// A part of the renderer.
#[derive(Clone, Copy, Debug)]
pub struct Module {
    /// A C string that is never gone.
    name: *const c_char,
    start: Callback,
    shutdown: Callback,
    new_map: Callback,
    device_lost: Option<Callback>,
    device_restored: Option<Callback>,
}

/// The list of all modules.
pub struct List(UnsafeCell<Modules<Module, MAX_MODULES>>);

// SAFETY: only the main thread uses it.
unsafe impl Sync for List {}

/// All modules.
pub static MODULES: List = List(UnsafeCell::new(Modules::new()));

impl List {
    /// Uses the list, which `run` must not do in another way.
    ///
    /// # Safety
    ///
    /// Only the main thread may call this.
    pub unsafe fn with<R>(&self, run: impl FnOnce(&mut Modules<Module, MAX_MODULES>) -> R) -> R {
        // SAFETY: the caller guarantees this, and `run` is done before anything else.
        run(unsafe { &mut *self.0.get() })
    }
}

unsafe extern "C" {
    /// Adds a command for the console.
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: unsafe extern "C" fn(*mut c_void),
        description: *const c_char,
    );
    /// Opens the window, if there is none.
    fn CL_StartVideo();
    /// Shows that the engine is loading something.
    fn SCR_BeginLoadingPlaque(startup: bool);
    /// From now on, notes which textures are used.
    fn R_SkinFrame_PrepareForPurge();
    /// Frees the textures that weren't used since then.
    fn R_SkinFrame_Purge();
}

/// Adds the command `r_restart`.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_Init() {
    // SAFETY: C strings, and a function that can always be called for a command.
    unsafe {
        Cmd_AddCommand(
            Setting::CLIENT,
            c"r_restart".as_ptr(),
            R_Modules_Restart_f,
            c"restarts renderer".as_ptr(),
        );
    }
}

/// Adds a part of the renderer, unless there is one with the same name. It doesn't start
/// before the next [`R_Modules_Start`].
///
/// # Safety
///
/// Only the main thread may call this. `name` must be a C string that is never gone. It
/// must be possible to call the functions whenever the renderer starts, and so on.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_RegisterModule(
    name: *const c_char,
    start: Callback,
    shutdown: Callback,
    newmap: Callback,
    devicelost: Option<Callback>,
    devicerestored: Option<Callback>,
) {
    let module = Module {
        name,
        start,
        shutdown,
        new_map: newmap,
        device_lost: devicelost,
        device_restored: devicerestored,
    };
    // SAFETY: the caller guarantees the thread, and that all names are C strings.
    let result = unsafe {
        let is_same = |old: &Module| CStr::from_ptr(old.name) == CStr::from_ptr(name);
        MODULES.with(|modules| modules.add(module, is_same))
    };
    // SAFETY: the values are what the formats say.
    unsafe {
        match result {
            Ok(()) => {}
            Err(Error::Twice) => Con_Printf(
                c"R_RegisterModule: module \"%s\" registered twice\n".as_ptr(),
                name,
            ),
            Err(Error::Full) => Sys_Error(
                c"R_RegisterModule: ran out of renderer module slots (%i)".as_ptr(),
                MAX_MODULES as c_int,
            ),
        }
    }
}

/// Starts all modules that aren't active.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_Start() {
    for place in 0..MAX_MODULES {
        // SAFETY: the caller guarantees this, and `R_RegisterModule` the module.
        unsafe {
            match MODULES.with(|modules| modules.start(place)) {
                Some(Start::Now(module)) => {
                    Con_DPrintf(c"Starting render module \"%s\"\n".as_ptr(), module.name);
                    (module.start)();
                }
                Some(Start::Already(module)) => Con_Printf(
                    c"R_Modules_Start: module \"%s\" already active\n".as_ptr(),
                    module.name,
                ),
                None => {}
            }
        }
    }
}

/// Stops all active modules, the last one first.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_Shutdown() {
    for place in (0..MAX_MODULES).rev() {
        // SAFETY: the caller guarantees this, and `R_RegisterModule` the module.
        unsafe {
            if let Some(module) = MODULES.with(|modules| modules.stop(place)) {
                Con_DPrintf(c"Stopping render module \"%s\"\n".as_ptr(), module.name);
                (module.shutdown)();
            }
        }
    }
}

/// The command `r_restart`: stops the renderer and starts it again. The argument, a
/// `cmd_state_t`, isn't used.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_Restart_f(_cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        CL_StartVideo();
        Con_Print(c"Restarting renderer\n".as_ptr());
        SCR_BeginLoadingPlaque(false);
        R_Modules_Shutdown();
        R_Modules_Start();
    }
}

/// Calls one of the functions of each active module, if it has it.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
unsafe fn call_active(function: impl Fn(&Module) -> Option<Callback>) {
    for place in 0..MAX_MODULES {
        // SAFETY: the caller guarantees this, and `R_RegisterModule` the function.
        unsafe {
            let module = MODULES.with(|modules| modules.active(place));
            if let Some(function) = module.as_ref().and_then(&function) {
                function();
            }
        }
    }
}

/// Tells all active modules that there is a new map, and frees the textures that aren't
/// used any more.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_NewMap() {
    // SAFETY: the caller guarantees this.
    unsafe {
        R_SkinFrame_PrepareForPurge();
        call_active(|module| Some(module.new_map));
        R_SkinFrame_Purge();
    }
}

/// Tells all active modules that the graphics device was lost.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_DeviceLost() {
    // SAFETY: the caller guarantees this.
    unsafe { call_active(|module| module.device_lost) };
}

/// Tells all active modules that the graphics device is there again.
///
/// # Safety
///
/// Only the main thread may call this. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_Modules_DeviceRestored() {
    // SAFETY: the caller guarantees this.
    unsafe { call_active(|module| module.device_restored) };
}
