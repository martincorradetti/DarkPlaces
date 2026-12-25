//! Replaces the memory and buffers for one frame in `gl_rmain.c`; declared in `render.h`.
//!
//! The renderer gets memory from here without freeing it, and copies vertices and their numbers
//! into buffers of the graphics device. [`R_FrameData_NewFrame`] and [`R_BufferData_NewFrame`]
//! take all of it back.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;

use dp_render::frame_memory::{
    ALIGNMENT, Space, aligned, buffer_megabytes, buffer_size, memory_size, more_memory,
};
use dp_render::stats::place;

use crate::engine::{OwnSetting, Sys_Error, allocate, free};

const FILE: &CStr = c"gl_rmain_framedata.rs";

/// `R_BUFFERDATA_COUNT`: vertices, their numbers with 16 and 32 bits, and values for shaders.
pub const KINDS: usize = 4;

/// `R_BUFFERDATA_UNIFORM`, values for shaders.
const FOR_SHADERS: usize = 3;

/// The graphics device may still draw from the buffers of the last frames, so they take turns.
const TURNS: usize = 3;

/// Places in `r_refdef.stats`: what is used of the memory and its size, and the same for the first
/// kind of buffers. Those of the others come after them.
const MEMORY_USED: usize = place(c"framedatacurrent");
const MEMORY_SIZE: usize = place(c"framedatasize");
const BUFFER_USED: usize = place(c"bufferdatacurrent_vertex");
const BUFFER_SIZE: usize = place(c"bufferdatasize_vertex");

/// `r_meshbuffer_t`
#[repr(C)]
pub struct MeshBuffer {
    _private: [u8; 0],
}

unsafe extern "C" {
    static r_framedatasize: OwnSetting;
    static r_buffermegs: [OwnSetting; KINDS];
    static mut r_uniformbufferalignment: c_int;
    static mut r_main_mempool: *mut c_void;

    /// `r_refdef.stats`
    fn Bridge_StatisticsList() -> *mut c_int;
    fn R_Mesh_CreateMeshBuffer(
        data: *const c_void,
        size: usize,
        name: *const c_char,
        is_index_buffer: bool,
        is_uniform_buffer: bool,
        is_dynamic: bool,
        is_index16: bool,
    ) -> *mut MeshBuffer;
    fn R_Mesh_UpdateMeshBuffer(
        buffer: *mut MeshBuffer,
        data: *const c_void,
        size: usize,
        is_part: bool,
        offset: usize,
    );
    fn R_Mesh_DestroyMeshBuffer(buffer: *mut MeshBuffer);
}

/// Memory of the engine. This is at its start, and the rest is for the frame.
struct Memory {
    /// What was used before in this frame, or null.
    older: *mut Memory,
    space: Space,
    /// See [`R_FrameData_SetMark`].
    mark: usize,
    /// How much was allocated.
    allocated: usize,
}

/// Where the memory for the frame starts. The C version needs this much for itself.
const FRONT: usize = (6 * size_of::<usize>()).next_multiple_of(ALIGNMENT);
const _: () = assert!(size_of::<Memory>() <= FRONT);

/// A buffer of the graphics device.
struct Buffer {
    /// What was used before in this frame, or null.
    older: *mut Buffer,
    space: Space,
    buffer: *mut MeshBuffer,
}

/// What there is now. All pointers are null or from [`allocate`].
struct State {
    memory: UnsafeCell<*mut Memory>,
    buffers: UnsafeCell<[[*mut Buffer; KINDS]; TURNS]>,
    turn: UnsafeCell<usize>,
}

// SAFETY: only the main thread draws.
unsafe impl Sync for State {}

static STATE: State = State {
    memory: UnsafeCell::new(ptr::null_mut()),
    buffers: UnsafeCell::new([[ptr::null_mut(); KINDS]; TURNS]),
    turn: UnsafeCell::new(0),
};

/// Frees memory and all that is older.
///
/// # Safety
///
/// `first` must be from [`resize`] or null, and nothing may use it anymore.
unsafe fn free_memory(first: &mut *mut Memory) {
    while !first.is_null() {
        // SAFETY: the caller guarantees this.
        unsafe {
            let memory = *first;
            *first = (*memory).older;
            free(memory.cast(), FILE, line!());
        }
    }
}

/// Makes new memory if the user wants another size, or if there has to be more.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn resize(must_grow: bool) {
    // SAFETY: the caller guarantees this, and the memory has the size of its start and more.
    unsafe {
        let older = *STATE.memory.get();
        let size = memory_size(r_framedatasize.value());
        if older.is_null() || (*older).allocated != size || must_grow {
            let memory = allocate(r_main_mempool, size, FILE, line!()).cast::<Memory>();
            memory.write(Memory {
                older,
                space: Space {
                    size: size - FRONT,
                    used: 0,
                },
                mark: 0,
                allocated: size,
            });
            *STATE.memory.get() = memory;
        }
    }
}

/// Notes the largest value of the frame.
///
/// # Safety
///
/// Only the main thread may call this, with places of statistics.
unsafe fn count(used: usize, size: usize, space: Space) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let list = Bridge_StatisticsList();
        for (place, value) in [(used, space.used), (size, space.size)] {
            let place = list.add(place);
            *place = (*place).max(value as c_int);
        }
    }
}

/// Frees all memory for frames.
///
/// # Safety
///
/// Only the main thread may call this, when nothing uses the memory anymore.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_Reset() {
    // SAFETY: the caller guarantees this.
    unsafe { free_memory(&mut *STATE.memory.get()) };
}

/// Takes back all memory.
///
/// # Safety
///
/// The same.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_NewFrame() {
    // SAFETY: the caller guarantees this, and there is memory after resizing.
    unsafe {
        resize(false);
        let memory = &mut **STATE.memory.get();
        free_memory(&mut memory.older);
        memory.space.used = 0;
        memory.mark = 0;
    }
}

/// Memory for this frame, which starts at a multiple of 16 bytes. It isn't cleared.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_Alloc(size: usize) -> *mut c_void {
    let size = aligned(size, ALIGNMENT);
    // SAFETY: the caller guarantees this.
    unsafe {
        loop {
            // Not a reference, because that couldn't be used for what comes after the start.
            let memory = *STATE.memory.get();
            if !memory.is_null() {
                if let Some(start) = size.and_then(|size| (*memory).space.take(size)) {
                    count(MEMORY_USED, MEMORY_SIZE, (*memory).space);
                    return memory.byte_add(FRONT + start).cast();
                }
            }
            // This ends when the system has no more memory.
            r_framedatasize.change(more_memory(r_framedatasize.value()));
            resize(true);
        }
    }
}

/// Copies something to memory for this frame. If `data` is null, this only allocates.
///
/// # Safety
///
/// The same, and `data` must have this size.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_Store(size: usize, data: *const c_void) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    unsafe {
        let to = R_FrameData_Alloc(size);
        if !data.is_null() {
            ptr::copy_nonoverlapping(data.cast::<u8>(), to.cast(), size);
        }
        to
    }
}

/// From now on, [`R_FrameData_ReturnToMark`] takes back what is allocated.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_SetMark() {
    // SAFETY: the caller guarantees this.
    if let Some(memory) = unsafe { (*STATE.memory.get()).as_mut() } {
        memory.mark = memory.space.used;
    }
}

/// Takes back what was allocated after the mark. If there is other memory since then, that is all
/// of it.
///
/// # Safety
///
/// The same, and nothing may use what was allocated since.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_FrameData_ReturnToMark() {
    // SAFETY: the caller guarantees this.
    if let Some(memory) = unsafe { (*STATE.memory.get()).as_mut() } {
        memory.space.used = memory.mark;
    }
}

/// Frees a buffer and all that are older.
///
/// # Safety
///
/// `first` must be from [`resize_buffer`] or null, and nothing may use it anymore.
unsafe fn free_buffers(first: *mut *mut Buffer) {
    // SAFETY: the caller guarantees this.
    unsafe {
        while !(*first).is_null() {
            let buffer = *first;
            *first = (*buffer).older;
            if !(*buffer).buffer.is_null() {
                R_Mesh_DestroyMeshBuffer((*buffer).buffer);
            }
            free(buffer.cast(), FILE, line!());
        }
    }
}

/// The place for the newest buffer of this kind for this frame.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn newest(kind: usize) -> *mut *mut Buffer {
    // SAFETY: the caller guarantees this.
    unsafe { &raw mut (*STATE.buffers.get())[*STATE.turn.get()][kind] }
}

/// Makes a new buffer if the user wants another size, or if it has to be larger.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn resize_buffer(kind: usize, must_grow: bool, needed: usize) {
    let (name, is_index_buffer) = [
        (c"dynamicbuffervertex", false),
        (c"dynamicbufferindex16", true),
        (c"dynamicbufferindex32", true),
        (c"dynamicbufferuniform", false),
    ][kind];
    // SAFETY: the caller guarantees this, and the name is a constant.
    unsafe {
        let place = newest(kind);
        let older = *place;
        let setting = &r_buffermegs[kind];
        let wanted = setting.value();
        let megabytes = buffer_megabytes(wanted, must_grow && !older.is_null(), needed);
        if wanted != megabytes {
            setting.change(megabytes);
        }
        let size = buffer_size(megabytes);
        if older.is_null() || (*older).space.size != size || must_grow {
            let buffer = allocate(r_main_mempool, size_of::<Buffer>(), FILE, line!());
            let buffer = buffer.cast::<Buffer>();
            buffer.write(Buffer {
                older,
                space: Space { size, used: 0 },
                buffer: R_Mesh_CreateMeshBuffer(
                    ptr::null(),
                    size,
                    name.as_ptr(),
                    is_index_buffer,
                    kind == FOR_SHADERS,
                    true,
                    kind == 1,
                ),
            });
            *place = buffer;
        }
    }
}

/// Frees all buffers for frames.
///
/// # Safety
///
/// Only the main thread may call this, when nothing uses the buffers anymore.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_BufferData_Reset() {
    for turn in 0..TURNS {
        for kind in 0..KINDS {
            // SAFETY: the caller guarantees this.
            unsafe { free_buffers(&raw mut (*STATE.buffers.get())[turn][kind]) };
        }
    }
}

/// Goes to the buffers that were used the longest time ago, and empties them.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_BufferData_NewFrame() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let turn = STATE.turn.get();
        *turn = (*turn + 1) % TURNS;
        for kind in 0..KINDS {
            if (*newest(kind)).is_null() {
                continue;
            }
            resize_buffer(kind, false, 131_072);
            let buffer = *newest(kind);
            free_buffers(&raw mut (*buffer).older);
            (*buffer).space.used = 0;
        }
    }
}

/// Copies something to a buffer, and returns that and where it is there.
///
/// # Safety
///
/// Only the main thread may call this. `data` must have this size, `kind` be one of
/// `r_bufferdata_type_t`, and `offset` be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn R_BufferData_Store(
    size: usize,
    data: *const c_void,
    kind: c_int,
    offset: *mut c_int,
) -> *mut MeshBuffer {
    let kind = kind as usize;
    // SAFETY: the caller guarantees this.
    unsafe {
        *offset = 0;
        let alignment = if kind == FOR_SHADERS {
            r_uniformbufferalignment as usize
        } else {
            ALIGNMENT
        };
        let needed = aligned(size, alignment).unwrap_or(usize::MAX);
        let take = || (*newest(kind)).as_mut()?.space.take(needed);
        let start = take().or_else(|| {
            resize_buffer(kind, true, needed);
            take()
        });
        let Some(start) = start else {
            let text = c"R_BufferData_Store: failed to create a new buffer of sufficient size\n";
            Sys_Error(text.as_ptr())
        };
        let Buffer { space, buffer, .. } = **newest(kind);
        if start == 0 {
            // The driver can give the buffer other memory, so that this doesn't wait.
            R_Mesh_UpdateMeshBuffer(buffer, ptr::null(), space.size, false, 0);
        }
        R_Mesh_UpdateMeshBuffer(buffer, data, size, true, start);
        count(BUFFER_USED + kind, BUFFER_SIZE + kind, space);
        *offset = start as c_int;
        buffer
    }
}
