//! Replaces `cl_demo.c`; declared in `client.h`.
//!
//! The client records what the server sends to a file, and plays such files as if they were
//! a server. What goes on is in `cls`, which stays in C. The handler for a message can leave
//! with `longjmp`, and can start or end demos.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_net::demo::{self, END, FROM_CLIENT};
use dp_net::timedemo::{self, Speed, Timer};

use crate::demo as file;
use crate::engine::{self, Setting};
use crate::file::tempmempool;
use crate::message::Message;
use crate::raw;

/// Space for the name of a file in the game.
pub const PATH: usize = 128;
/// Space for the name of any file.
pub const LONG_PATH: usize = if cfg!(windows) {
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
/// How many demos can be played in turn.
pub const DEMOS: usize = 8;
/// Space for the name of one of these.
pub const DEMO_NAME: usize = 32;
/// Space for a command with a name.
const COMMAND: usize = 1024;

/// `ca_dedicated`: this is a server without a client.
pub const DEDICATED: c_int = 1;
/// `ca_connected`: the client gets messages from a server or a demo.
pub const CONNECTED: c_int = 3;
/// `SIGNONS`: the client has joined the game.
pub const JOINED: c_int = 4;
/// `PROTOCOL_QUAKE`
pub const QUAKE: c_int = 11;
/// `host_shutdown`: the engine ends.
pub const SHUTDOWN: c_int = 3;
/// `src_local`: a command comes from the user, not from a player on the server.
pub const LOCAL: c_int = 1;
/// `key_game`: keys control the game, not the console or the menu.
pub const KEYS_FOR_GAME: c_int = 0;

/// The start of `client_static_t`: what stays when the client joins another server.
#[repr(C)]
#[derive(Debug)]
pub struct Client {
    /// Whether it is connected.
    pub state: c_int,
    pools: [*mut c_void; 2],
    /// The next one of `demos` to play, or -1 for none.
    pub next: c_int,
    /// The names of those that are played in turn. The others are empty.
    pub demos: [[c_char; DEMO_NAME]; DEMOS],
    /// The name of the demo that is recorded or played.
    pub name: [c_char; PATH],
    /// Whether one is recorded.
    pub recording: bool,
    /// Which program for clients the demo has. Belongs to `csprogs.c`.
    pub program_size: i64,
    /// See above.
    pub program_checksum: c_int,
    /// Whether one is played.
    pub playing: bool,
    /// Whether one is about to be played.
    pub starting: bool,
    /// Whether one is played as fast as possible.
    pub timed: bool,
    /// The number of the music, or -1.
    pub track: c_int,
    /// The demo.
    pub file: *mut c_void,
    /// How fast it is played.
    pub timer: Timer,
}

/// `demoview_t` in `rust/bridge_common.c`: what else the client has for demos.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct View {
    /// The commands that wait.
    commands: *mut c_void,
    /// Whether the engine runs or ends.
    state: *mut c_int,
    /// Whether the engine doesn't wait between frames.
    restless: *mut bool,
    /// The time since the start of the engine.
    now: *const f64,
    /// Whether a server runs here.
    server: *const bool,
    /// How far joining the game has come.
    joined: *const c_int,
    protocol: *mut c_int,
    /// Whether recording or playing is paused.
    paused: *mut bool,
    /// Where the player looks.
    angles: *const [f32; 3],
    /// The same in the last two messages.
    message_angles: *mut [[f32; 3]; 2],
    /// The time in the game.
    time: *const f64,
    /// The time of the last message.
    message_time: *const f64,
    /// Whether the program for clients still has to be loaded.
    loading: *const bool,
    /// Whether a video is recorded.
    video: *mut Setting,
    /// Whether that ends with the demo.
    video_stops: *const Setting,
    /// Opens or closes the menu.
    menu: Option<unsafe extern "C" fn(mode: c_int)>,
}

/// A command. It gets the words that the user has entered.
type Command = unsafe extern "C" fn(command: *mut c_void);

unsafe extern "C" {
    static mut cls: Client;
    /// The last message from the server.
    static mut cl_message: Message;
    /// The commands of the user.
    static mut cmd_local: *mut c_void;
    static mut cl_autodemo: Setting;
    static mut cl_autodemo_nameformat: Setting;
    static mut cl_autodemo_delete: Setting;
    static mut cl_startdemos: Setting;
    static mut vid_vsync: Setting;
    /// The command that started the engine.
    static mut cmdline: Setting;
    /// The name and version of the engine, a C string.
    static engineversion: c_char;
    /// What keys do.
    static mut key_dest: c_int;
    static mut key_consoleactive: c_int;
    /// How much of the screen the console covers.
    static mut scr_con_current: c_uint;

    fn Bridge_Demos() -> View;
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    /// Never null.
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;

    /// Runs commands before those that wait.
    fn Cbuf_InsertText(commands: *mut c_void, text: *const c_char);
    /// Runs commands after those that wait.
    fn Cbuf_AddText(commands: *mut c_void, text: *const c_char);
    /// Runs all commands that wait.
    fn Cbuf_Execute(buffer: *mut c_void);
    /// Runs a command at once.
    fn Cmd_ExecuteString(
        command: *mut c_void,
        text: *const c_char,
        length: usize,
        source: c_int,
        lock: bool,
    );
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: Command,
        description: *const c_char,
    );
    fn Cvar_RegisterVariable(setting: *mut Setting);
    fn Cvar_SetQuick(setting: *mut Setting, value: *const c_char);
    /// Does what a change of the setting does.
    fn Cvar_Callback(setting: *mut Setting);

    fn CL_Disconnect();
    /// The same, with a reason in the manner of `printf`.
    fn CL_DisconnectEx(kicked: bool, reason: *const c_char, ...);
    /// Handles [`cl_message`]. May leave with `longjmp`.
    fn CL_ParseServerMessage();
    fn MSG_BeginReading(message: *mut Message);
    fn NetConn_UpdateSockets();

    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
    fn FS_OpenVirtualFile(path: *const c_char, quiet: bool) -> *mut c_void;
    /// Returns how much was read.
    fn FS_Read(file: *mut c_void, buffer: *mut c_void, size: usize) -> i64;
    /// The next byte, or -1.
    fn FS_Getc(file: *mut c_void) -> c_int;
    fn FS_Seek(file: *mut c_void, offset: i64, whence: c_int) -> c_int;

    /// Appends to a file, in the manner of `printf`.
    fn Log_Printf(file: *const c_char, format: *const c_char, ...);
    fn Sys_TimeString(buffer: *mut c_char, size: usize, format: *const c_char) -> usize;
    fn atoi(text: *const c_char) -> c_int;
    /// Starts the C library's random sequence.
    fn srand(seed: c_uint);
}

/// For positions that count from the current one.
const SEEK_CUR: c_int = 1;

/// The results of a benchmark, which plays a demo several times.
struct Runs {
    /// How many there were.
    count: usize,
    /// Memory for all results, or null.
    results: *mut Speed,
    /// How many there is space for.
    space: usize,
}

struct Benchmark(UnsafeCell<Runs>);

// SAFETY: only the main thread plays demos.
unsafe impl Sync for Benchmark {}

static BENCHMARK: Benchmark = Benchmark(UnsafeCell::new(Runs {
    count: 0,
    results: ptr::null_mut(),
    space: 0,
}));

fn has_parameter(name: &CStr) -> bool {
    // SAFETY: a C string.
    unsafe { engine::Sys_CheckParm(name.as_ptr()) != 0 }
}

/// Starts the next of the demos that are played in turn.
///
/// # Safety
///
/// Only for the main thread, like everything here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_NextDemo() {
    // SAFETY: the caller guarantees this, and the format fits the argument.
    unsafe {
        if cls.next == -1 {
            return;
        }
        let name = |number: c_int| {
            let names = (&raw const cls.demos).cast::<[c_char; DEMO_NAME]>();
            let number = usize::try_from(number).ok().filter(|&i| i < DEMOS)?;
            let name = names.add(number).cast::<c_char>();
            (*name != 0).then_some(name)
        };
        let found = name(cls.next).or_else(|| {
            cls.next = 0;
            name(0)
        });
        let Some(name) = found else {
            engine::Con_Print(c"No demos listed with startdemos\n".as_ptr());
            cls.next = -1;
            return;
        };
        insert_command(c"playdemo %s\n", name);
        cls.next += 1;
    }
}

/// Runs a command with a name before those that wait.
///
/// # Safety
///
/// The format must need one C string, and this must be it.
unsafe fn insert_command(format: &CStr, name: *const c_char) {
    let mut command = [0; COMMAND];
    // SAFETY: the caller guarantees this.
    unsafe {
        engine::dpsnprintf(command.as_mut_ptr(), COMMAND, format.as_ptr(), name);
        Cbuf_InsertText(cmd_local, command.as_ptr());
    }
}

/// Ends the demo that is played, if there is one. Only for `CL_Disconnect`.
///
/// # Safety
///
/// As for [`CL_NextDemo`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_StopPlayback() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let view = Bridge_Demos();
        if !view.video.is_null() && (*view.video_stops).integer != 0 {
            Cvar_SetQuick(view.video, c"0".as_ptr());
        }
        if !cls.playing {
            return;
        }
        file::FS_Close(cls.file);
        cls.playing = false;
        cls.file = ptr::null_mut();
        if cls.timed {
            finish_timing(&view);
        }
        if !cls.starting && (has_parameter(c"-demo") || has_parameter(c"-capturedemo")) {
            *view.state = SHUTDOWN;
        }
    }
}

/// Adds a message to the demo that is recorded.
///
/// # Safety
///
/// As for [`CL_NextDemo`]. A demo must be recorded, and `message` must be complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_WriteDemoMessage(message: *const Message) {
    // SAFETY: the caller guarantees this.
    unsafe { write(file::bytes(message)) };
}

/// # Safety
///
/// As for [`CL_WriteDemoMessage`].
unsafe fn write(message: &[u8]) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let view = Bridge_Demos();
        if !*view.paused && !cls.file.is_null() {
            file::write(cls.file, message, false, *view.angles);
        }
    }
}

/// Takes everything out of the demo that is recorded, so that something can come first.
/// Then [`CL_PasteDemo`] adds it again.
///
/// # Safety
///
/// As for [`CL_NextDemo`]. A demo must be recorded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_CutDemo(buf: *mut *mut u8, filesize: *mut i64) {
    // SAFETY: the caller guarantees this, and the size is for the memory.
    unsafe {
        *buf = ptr::null_mut();
        *filesize = 0;
        if cls.file.is_null() {
            return;
        }
        file::FS_Close(cls.file);
        let name = (&raw const cls.name).cast::<c_char>();
        *buf = FS_LoadFile(name, tempmempool, false, filesize);
        cls.file = file::open(name);
        if cls.file.is_null() {
            engine::Sys_Error(c"failed to reopen the demo file".as_ptr());
        }
        file::write_track(cls.file, cls.track);
    }
}

/// Adds the messages again that [`CL_CutDemo`] has taken out, and frees them.
///
/// # Safety
///
/// As for [`CL_CutDemo`], which must have set both.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_PasteDemo(buf: *mut *mut u8, filesize: *mut i64) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if (*buf).is_null() {
            return;
        }
        let size = usize::try_from(*filesize).unwrap_or(0);
        let messages = demo::messages(raw::slice(*buf, size));
        file::FS_Write(cls.file, messages.as_ptr().cast(), messages.len());
        engine::free((*buf).cast(), c"cl_demo.rs", line!());
        *buf = ptr::null_mut();
        *filesize = 0;
    }
}

/// Handles the messages of the demo that is played, until its time is that of the game.
///
/// # Safety
///
/// As for [`CL_NextDemo`]. This can leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_ReadDemoMessage() {
    // SAFETY: the caller guarantees this, and the message has space for its capacity.
    unsafe {
        let view = Bridge_Demos();
        if !cls.playing || *view.paused {
            return;
        }
        loop {
            // Everything comes at once until the client has joined.
            if *view.joined == JOINED {
                if cls.timed {
                    let timer = &raw mut cls.timer;
                    (*timer).frame(*view.now, *view.time);
                } else if *view.time < *view.message_time {
                    return;
                }
            }
            if *view.joined == 1 && *view.loading {
                return; // the next message needs the program
            }

            // At the end of the file, some of the old size stays.
            let mut size = cl_message.size.to_le_bytes();
            let read = FS_Read(cls.file, size.as_mut_ptr().cast(), size.len());
            let size = u32::from_le_bytes(size);
            cl_message.size = size as c_int;
            if read <= 0 && (size == 0 || size & FROM_CLIENT != 0) {
                CL_Disconnect(); // nothing is left to read
                return;
            }
            if size & FROM_CLIENT != 0 {
                let skipped = 12 + i64::from(size & !FROM_CLIENT);
                FS_Seek(cls.file, skipped, SEEK_CUR);
                continue;
            }
            let size = size as c_int;
            if size > cl_message.capacity {
                let reason = c"Demo message (%i) > cl_message.maxsize (%i)".as_ptr();
                CL_DisconnectEx(false, reason, size, cl_message.capacity);
                cl_message.size = 0;
                return;
            }

            let mut angles = [0; 12];
            let read = FS_Read(cls.file, angles.as_mut_ptr().cast(), angles.len());
            let angles = demo::angles(&angles[..usize::try_from(read).unwrap_or(0).min(12)]);
            *view.message_angles = [angles, (*view.message_angles)[0]];

            if FS_Read(cls.file, cl_message.data.cast(), size as usize) != i64::from(size) {
                CL_Disconnect();
                return;
            }
            MSG_BeginReading(&raw mut cl_message);
            CL_ParseServerMessage();
            if *view.joined != JOINED {
                Cbuf_Execute(view.commands); // the next message may need this
            }
            // The message may have ended the demo.
            if !cls.playing || cls.timed {
                return;
            }
        }
    }
}

/// Completes the demo that is recorded.
///
/// # Safety
///
/// As for [`CL_NextDemo`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_Stop_f(_cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if !cls.recording {
            engine::Con_Print(c"Not recording a demo.\n".as_ptr());
            return;
        }
        write(&[END]);
        let has_file = !cls.file.is_null();
        let is_deleted = cl_autodemo.integer != 0 && cl_autodemo_delete.integer & 1 != 0;
        let text = if is_deleted {
            if has_file {
                file::FS_RemoveOnClose(cls.file);
            }
            c"Completed and deleted demo\n"
        } else {
            c"Completed demo\n"
        };
        engine::Con_Print(text.as_ptr());
        if has_file {
            file::FS_Close(cls.file);
        }
        cls.file = ptr::null_mut();
        cls.recording = false;
    }
}

/// `record <demo> [<map> [<music>]]`
unsafe extern "C" fn record(command: *mut c_void) {
    // SAFETY: only the engine calls this, with the words of a command.
    unsafe {
        let print = |text: &CStr| engine::Con_Print(text.as_ptr());
        let count = Bridge_ArgumentCount(command);
        if !(2..=4).contains(&count) {
            return print(c"record <demoname> [<map> [cd track]]\n");
        }
        let argument = |number| Bridge_Argument(command, number);
        if raw::text(argument(1)).windows(2).any(|part| part == b"..") {
            return print(c"Relative pathnames are not allowed.\n");
        }
        if cls.state == CONNECTED {
            if count == 2 {
                return print(
                    c"Can not record - already connected to server\nClient demo recording must be started before connecting\n",
                );
            }
            CL_Disconnect();
        }
        let track = if count == 4 {
            let track = atoi(argument(3));
            // This is still the one from before.
            engine::Con_Printf(c"Forcing CD track to %i\n".as_ptr(), cls.track);
            track
        } else {
            -1
        };

        let name: [c_char; LONG_PATH] = file::file_name(argument(1), c"CL_Record_f");
        if count > 2 {
            let mut map = [0; COMMAND];
            let format = c"map %s".as_ptr();
            engine::dpsnprintf(map.as_mut_ptr(), COMMAND, format, argument(2));
            let length = raw::text(map.as_ptr()).len();
            Cmd_ExecuteString(command, map.as_ptr(), length, LOCAL, false);
        }

        engine::Con_Printf(c"recording to %s.\n".as_ptr(), name.as_ptr());
        cls.file = file::create(name.as_ptr());
        if cls.file.is_null() {
            return;
        }
        set_name(name.as_ptr(), c"CL_Record_f");
        cls.track = track;
        file::write_track(cls.file, track);
        cls.recording = true;
        cls.program_size = -1;
        cls.program_checksum = -1;
    }
}

/// Remembers the name of the demo.
///
/// # Safety
///
/// `name` must be a C string.
unsafe fn set_name(name: *const c_char, caller: &'static CStr) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let to = (&raw mut cls.name).cast();
        engine::dp__strlcpy(to, name, PATH, caller.as_ptr(), line!());
    }
}

/// Plays a demo.
///
/// # Safety
///
/// `demo` must be a C string.
unsafe fn play(demo: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let name: [c_char; PATH] = file::file_name(demo, c"CL_PlayDemo");
        let name = name.as_ptr();
        let file = FS_OpenVirtualFile(name, false);
        if file.is_null() {
            engine::Con_Printf(c"^1ERROR: couldn't open %s.\n".as_ptr(), name);
            cls.next = -1;
            return;
        }
        cls.starting = true;
        CL_Disconnect();
        NetConn_UpdateSockets(); // this is only necessary at the start of the engine
        *Bridge_Demos().protocol = QUAKE;

        engine::Con_Printf(c"Playing demo %s.\n".as_ptr(), name);
        cls.file = file;
        set_name(name, c"CL_PlayDemo");
        cls.playing = true;
        cls.state = CONNECTED;
        cls.track = demo::track(|| u8::try_from(FS_Getc(file)).ok());
        cls.starting = false;
    }
}

/// The name of the demo that a command is for. Prints its description if there isn't
/// exactly one word.
///
/// # Safety
///
/// `command` must be from the engine.
unsafe fn only_argument(command: *mut c_void, description: &CStr) -> Option<*const c_char> {
    // SAFETY: the caller guarantees this.
    unsafe {
        if Bridge_ArgumentCount(command) != 2 {
            engine::Con_Print(description.as_ptr());
            return None;
        }
        Some(Bridge_Argument(command, 1))
    }
}

/// `playdemo <demo>`
unsafe extern "C" fn play_demo(command: *mut c_void) {
    // SAFETY: only the engine calls this, with the words of a command.
    unsafe {
        if let Some(name) = only_argument(command, c"playdemo <demoname> : plays a demo\n") {
            play(name);
        }
    }
}

/// `timedemo <demo>`
unsafe extern "C" fn time_demo(command: *mut c_void) {
    // SAFETY: as above.
    unsafe {
        let description = c"timedemo <demoname> : gets demo speeds\n";
        let Some(name) = only_argument(command, description) else {
            return;
        };
        srand(0); // always the same, to compare the speeds
        play(name);

        // Hides the console at once.
        key_dest = KEYS_FOR_GAME;
        key_consoleactive = 0;
        scr_con_current = 0;

        cls.timed = true;
        *Bridge_Demos().restless = true;
        cls.timer.frames = -2; // loading everything doesn't count
        cls.next = -1;
        Cvar_Callback(&raw mut vid_vsync); // it can depend on this
    }
}

/// Prints how fast a demo was. `name` comes first.
fn print_speed(name: &CStr, speed: &Speed, seconds: c_int) {
    // SAFETY: the format fits the arguments.
    unsafe {
        engine::Con_Printf(
            c"%s%i frames %5.7f seconds %5.7f fps, one-second fps min/avg/max: %.0f %.0f %.0f (%i seconds)\n"
                .as_ptr(),
            name.as_ptr(),
            speed.frames,
            speed.time,
            speed.average,
            speed.slowest,
            speed.second,
            speed.fastest,
            seconds,
        );
    }
}

/// Reports how fast the demo was, and starts it again if this is a benchmark with several
/// runs.
///
/// # Safety
///
/// As for [`CL_NextDemo`].
unsafe fn finish_timing(view: &View) {
    // SAFETY: the caller guarantees this, and the format fits the arguments. Nothing here
    // plays the next demo at once, so nothing else uses the results meanwhile.
    unsafe {
        cls.timed = false;
        *view.restless = false;
        let seconds = cls.timer.seconds;
        let timer = &raw const cls.timer;
        let speed = (*timer).result(*view.now);
        print_speed(c"", &speed, seconds);

        let runs = &mut *BENCHMARK.0.get();
        let mut date = [0; 1024];
        Sys_TimeString(date.as_mut_ptr(), date.len(), c"%Y-%m-%d %H:%M:%S".as_ptr());
        Log_Printf(
            c"benchmark.log".as_ptr(),
            c"date %s | enginedate %s | demo %s | commandline %s | run %d | result %i frames %5.7f seconds %5.7f fps, one-second fps min/avg/max: %.0f %.0f %.0f (%i seconds)\n"
                .as_ptr(),
            date.as_ptr(),
            &raw const engineversion,
            (&raw const cls.name).cast::<c_char>(),
            cmdline.string,
            runs.count as c_int + 1,
            speed.frames,
            speed.time,
            speed.average,
            speed.slowest,
            speed.second,
            speed.fastest,
            seconds,
        );

        if has_parameter(c"-benchmark") {
            runs.count += 1;
            let wanted = engine::argument(c"-benchmarkruns").map(|text| raw::length(atoi(text)));
            if !wanted.is_some_and(|wanted| runs.add(speed, wanted, seconds)) {
                *view.state = SHUTDOWN;
            }
        }
        Cvar_Callback(&raw mut vid_vsync); // it can depend on this
    }
}

impl Runs {
    /// Keeps the result of a run. After as many as `wanted`, this prints a summary.
    /// Otherwise it starts the demo again. Returns whether it did.
    ///
    /// # Safety
    ///
    /// As for [`CL_NextDemo`].
    unsafe fn add(&mut self, speed: Speed, wanted: usize, seconds: c_int) -> bool {
        // SAFETY: the caller guarantees this. There is space for all runs, which is cleared,
        // and that is a valid result.
        unsafe {
            if self.results.is_null() {
                self.space = wanted.max(self.count);
                let size = self.space * size_of::<Speed>();
                self.results =
                    engine::allocate(engine::zonemempool, size, c"cl_demo.rs", line!()).cast();
            }
            let results = raw::slice_mut(self.results, self.space);
            results[self.count - 1] = speed;

            if wanted > self.count {
                let mut command = [0; COMMAND];
                let name = (&raw const cls.name).cast::<c_char>();
                let format = c"timedemo %s\n".as_ptr();
                engine::dpsnprintf(command.as_mut_ptr(), COMMAND, format, name);
                Cbuf_AddText(cmd_local, command.as_ptr());
                return true;
            }
            let first = usize::from(has_parameter(c"-benchmarkruns_skipfirst"));
            let results = results.get_mut(first..self.count).unwrap_or_default();
            for (name, speed) in [
                (c"MIN: ", timedemo::worst(results)),
                (c"MED: ", timedemo::median(results)),
                (c"MAX: ", timedemo::best(results)),
            ] {
                if let Some(speed) = speed {
                    print_speed(name, &speed, seconds);
                }
            }
            engine::free(self.results.cast(), c"cl_demo.rs", line!());
            self.results = ptr::null_mut();
            false
        }
    }
}

/// `startdemos <demo> ...`
unsafe extern "C" fn start_demos(command: *mut c_void) {
    // SAFETY: only the engine calls this, with the words of a command.
    unsafe {
        let other_uses = [c"-listen", c"-benchmark", c"-demo", c"-capturedemo"];
        if cls.state == DEDICATED || other_uses.into_iter().any(has_parameter) {
            return;
        }
        let mut count = Bridge_ArgumentCount(command) - 1;
        if count > DEMOS as c_int {
            let format = c"Max %i demos in demoloop\n".as_ptr();
            engine::Con_Printf(format, DEMOS as c_int);
            count = DEMOS as c_int;
        }
        engine::Con_DPrintf(c"%i demo(s) in loop\n".as_ptr(), count);
        for i in 0..DEMOS as c_int {
            let name = (&raw mut cls.demos[i as usize]).cast::<c_char>();
            if i < count {
                let from = Bridge_Argument(command, i + 1);
                let caller = c"CL_Startdemos_f".as_ptr();
                engine::dp__strlcpy(name, from, DEMO_NAME, caller, line!());
            } else {
                *name = 0;
            }
        }

        let view = Bridge_Demos();
        if *view.server || cls.next == -1 || cls.playing {
            cls.next = -1;
        } else if cl_startdemos.integer == 0 {
            cls.next = -1;
            if let Some(menu) = view.menu {
                menu(1);
            }
        } else {
            cls.next = 0;
            CL_NextDemo();
        }
    }
}

/// `demos`: goes on with the next one of those from `startdemos`.
unsafe extern "C" fn next_demo(_command: *mut c_void) {
    // SAFETY: only the engine calls this.
    unsafe {
        if cls.state == DEDICATED {
            return;
        }
        if cls.next == -1 {
            cls.next = 1;
        }
        CL_Disconnect();
        CL_NextDemo();
    }
}

/// `stopdemo`
unsafe extern "C" fn stop_demo(_command: *mut c_void) {
    // SAFETY: as above.
    unsafe {
        if cls.playing {
            CL_Disconnect();
        }
    }
}

/// `pausedemo`
unsafe extern "C" fn pause_demo(_command: *mut c_void) {
    // SAFETY: as above.
    unsafe {
        let paused = Bridge_Demos().paused;
        *paused = !*paused;
        let text = if *paused {
            c"Demo paused\n"
        } else {
            c"Demo unpaused\n"
        };
        engine::Con_Print(text.as_ptr());
    }
}

/// Registers the commands and settings.
///
/// # Safety
///
/// As for [`CL_NextDemo`], and only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CL_Demo_Init() {
    let commands: [(&CStr, Command, &CStr); 8] = [
        (c"record", record, c"record a demo"),
        (c"stop", CL_Stop_f, c"stop recording or playing a demo"),
        (c"playdemo", play_demo, c"watch a demo file"),
        (
            c"timedemo",
            time_demo,
            c"play back a demo as fast as possible and save statistics to benchmark.log",
        ),
        (
            c"startdemos",
            start_demos,
            c"start playing back the selected demos sequentially (used at end of startup script)",
        ),
        (
            c"demos",
            next_demo,
            c"restart looping demos defined by the last startdemos command",
        ),
        (
            c"stopdemo",
            stop_demo,
            c"stop playing or recording demo (like stop command) and return to looping demos",
        ),
        (
            c"pausedemo",
            pause_demo,
            c"pause demo playback (can also safely pause demo recording if using QUAKE, QUAKEDP or NEHAHRAMOVIE protocol, useful for making movies)",
        ),
    ];
    // SAFETY: the caller guarantees this, and the texts and settings stay.
    unsafe {
        for (name, function, description) in commands {
            let (name, description) = (name.as_ptr(), description.as_ptr());
            Cmd_AddCommand(Setting::CLIENT, name, function, description);
        }
        Cvar_RegisterVariable(&raw mut cl_autodemo);
        Cvar_RegisterVariable(&raw mut cl_autodemo_nameformat);
        Cvar_RegisterVariable(&raw mut cl_autodemo_delete);
        Cvar_RegisterVariable(&raw mut cl_startdemos);
    }
}
