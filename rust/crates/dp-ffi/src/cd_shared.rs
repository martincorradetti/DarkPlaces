//! Replaces `cd_shared.c`; declared in `cdaudio.h`.
//!
//! Plays the music of a map or of a list, which comes from sound files instead of a CD. The
//! server has this too, but never plays anything.

use core::cell::{Cell, UnsafeCell};
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};

use dp_audio::music::{self, Command};

use crate::engine::{self, Con_DPrintf, Con_Printf, OwnSetting, Setting, dp__strlcpy};

/// Space for the name of a file in the game (`MAX_QPATH`).
const PATH: usize = 128;
/// How many tracks can get another name (`MAXTRACKS`).
const TRACKS: usize = 256;
/// How many lists there are (`MAX_PLAYLISTS`).
const LISTS: usize = 10;

/// `CF_READONLY`: the user can't change it.
const READ_ONLY: c_uint = 1 << 6;
/// `CF_CLIENT_FROM_SERVER`: servers can use this command.
const FROM_SERVER: c_uint = 1 << 2;

/// `CHANNELFLAG_FORCELOOP`: repeats the sound.
const REPEATED: c_int = 1 << 1;
/// `CHANNELFLAG_LOCALSOUND`: the sound comes from the client itself.
const LOCAL: c_int = 1 << 2;
/// `CHANNELFLAG_PAUSED`
const PAUSED: c_uint = 1 << 3;
/// `CHANNELFLAG_FULLVOLUME`: the volume of other sounds doesn't change it.
const FULL_VOLUME: c_int = 1 << 4;

/// Whether music is possible. The menu shows this.
#[unsafe(no_mangle)]
pub static cdaudioinitialized: OwnSetting = OwnSetting::new(
    Setting::CLIENT | READ_ONLY,
    c"cdaudioinitialized",
    c"0",
    c"indicates if CD Audio system is active",
);

/// Which list is played.
static LIST_NUMBER: OwnSetting = OwnSetting::new(
    Setting::CLIENT,
    c"music_playlist_index",
    c"-1",
    c"selects which of the music_playlist_ variables is the active one, -1 disables playlists",
);

/// The settings of a list.
struct List {
    tracks: OwnSetting,
    /// The number of the track that is played.
    current: OwnSetting,
    /// Whether any track can be the next.
    random: OwnSetting,
    /// Where to continue in the track, in seconds, or negative to always start again.
    position: OwnSetting,
}

macro_rules! list {
    ($number:literal) => {
        List {
            tracks: list!(
                $number,
                "music_playlist_list",
                c"",
                c"list of tracks to play"
            ),
            current: list!(
                $number,
                "music_playlist_current",
                c"0",
                c"current track index to play in list"
            ),
            random: list!(
                $number,
                "music_playlist_random",
                c"0",
                c"enables random play order if 1, 0 is sequential play"
            ),
            position: list!(
                $number,
                "music_playlist_sampleposition",
                c"-1",
                c"resume position for track, -1 restarts every time"
            ),
        }
    };
    ($number:literal, $name:literal, $value:literal, $description:literal) => {
        OwnSetting::new(
            Setting::CLIENT,
            match CStr::from_bytes_with_nul(concat!($name, $number, "\0").as_bytes()) {
                Ok(name) => name,
                Err(_) => unreachable!(),
            },
            $value,
            $description,
        )
    };
}

static ALL_LISTS: [List; LISTS] = [
    list!(0),
    list!(1),
    list!(2),
    list!(3),
    list!(4),
    list!(5),
    list!(6),
    list!(7),
    list!(8),
    list!(9),
];

/// Whether a list is played.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    No,
    Yes,
    /// None of its tracks could be played.
    Failed,
}

/// What is played.
struct Player {
    /// Whether the sound system has started.
    started: Cell<bool>,
    /// Whether there can be music.
    enabled: Cell<bool>,
    playing: Cell<bool>,
    /// Whether it was playing before a pause.
    was_playing: Cell<bool>,
    repeated: Cell<bool>,
    /// The lowest 8 bits of the track's number, or 0 for a name.
    track: Cell<u8>,
    /// The channel of the sound.
    channel: Cell<Option<c_uint>>,
    volume: Cell<f32>,
    /// The number of the list that is played.
    list: Cell<Option<usize>>,
    progress: Cell<Progress>,
    /// [`LIST_NUMBER`] when a list was started last.
    last_list: Cell<c_int>,
    /// Other names for tracks, or empty.
    names: UnsafeCell<[[c_char; PATH]; TRACKS]>,
}

// SAFETY: only the main thread uses it.
unsafe impl Sync for Player {}

static PLAYER: Player = Player {
    started: Cell::new(false),
    enabled: Cell::new(false),
    playing: Cell::new(false),
    was_playing: Cell::new(false),
    repeated: Cell::new(false),
    track: Cell::new(0),
    channel: Cell::new(None),
    volume: Cell::new(0.0),
    list: Cell::new(None),
    progress: Cell::new(Progress::No),
    last_list: Cell::new(-1),
    names: UnsafeCell::new([[0; PATH]; TRACKS]),
};

unsafe extern "C" {
    /// The volume that the user has chosen for music.
    static bgmvolume: Setting;
    static vec3_origin: [f32; 3];
    /// The last word from [`COM_ParseToken_Console`], a C string.
    static com_token: c_char;

    /// Finds the next word in a text, and moves on behind it.
    fn COM_ParseToken_Console(text: *mut *const c_char) -> bool;
    /// Where a file is, or null if there is none.
    fn FS_FileExists(name: *const c_char) -> *const c_char;
    /// Starts the video output, if it hasn't been started.
    fn CL_StartVideo();
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: unsafe extern "C" fn(*mut c_void),
        description: *const c_char,
    );
    fn atoi(text: *const c_char) -> c_int;

    /// Finds a sound, or returns null.
    fn S_PrecacheSound(name: *const c_char, complain: bool, level: bool) -> *mut c_void;
    /// Plays it. Returns the number of the channel, or -1.
    fn S_StartSound_StartPosition_Flags(
        entity: c_int,
        entity_channel: c_int,
        sound: *mut c_void,
        origin: *const f32,
        volume: f32,
        attenuation: f32,
        position: f32,
        flags: c_int,
        speed: f32,
    ) -> c_int;
    fn S_StopChannel(channel: c_uint, lock: bool, free: bool);
    fn S_SetChannelFlag(channel: c_uint, flag: c_uint, value: bool) -> bool;
    fn S_SetChannelVolume(channel: c_uint, volume: f32);
    /// In seconds, or -1 if the sound has ended.
    fn S_GetChannelPosition(channel: c_uint) -> f32;

    // These are in `rust/bridge_common.c`.
    fn Bridge_IsDedicated() -> bool;
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    /// Never null.
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
}

/// Where the file for a track with a number can be.
const NUMBERED_FILES: [&CStr; 8] = [
    c"sound/cdtracks/track%03u.wav",
    c"sound/cdtracks/track%03u.ogg",
    c"music/track%03u.ogg",
    c"music/cdtracks/track%03u.ogg",
    c"sound/cdtracks/track%02u.wav",
    c"sound/cdtracks/track%02u.ogg",
    c"music/track%02u.ogg",
    c"music/cdtracks/track%02u.ogg",
];

/// Where the file for a track with a name can be.
const NAMED_FILES: [&CStr; 11] = [
    c"%s",
    c"%s.wav",
    c"%s.ogg",
    c"sound/%s",
    c"sound/%s.wav",
    c"sound/%s.ogg",
    c"sound/cdtracks/%s",
    c"sound/cdtracks/%s.wav",
    c"sound/cdtracks/%s.ogg",
    c"music/%s.ogg",
    c"music/cdtracks/%s.ogg",
];

fn volume_setting() -> f32 {
    // SAFETY: always valid, and only the main thread changes it.
    unsafe { bgmvolume.value }
}

/// The place for another name of a track, which always holds a C string.
fn other_name(track: usize) -> Option<*mut c_char> {
    let names = PLAYER.names.get().cast::<[c_char; PATH]>();
    // SAFETY: the track is inside of the list.
    (track < TRACKS).then(|| unsafe { names.add(track).cast() })
}

fn forget_names() {
    for name in (0..TRACKS).map_while(other_name) {
        // SAFETY: a valid place, that only the main thread uses.
        unsafe { *name = 0 };
    }
}

fn has_parameter(name: &CStr) -> bool {
    // SAFETY: a C string.
    unsafe { engine::Sys_CheckParm(name.as_ptr()) != 0 }
}

/// Finds the file for a track, and starts it. Returns the channel.
///
/// # Safety
///
/// `name` must be a C string.
unsafe fn start(name: *const c_char, track: c_uint, repeated: bool, position: f32) -> c_int {
    let mut file = [0; PATH];
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let mut exists = |format: &CStr| {
            let file = file.as_mut_ptr();
            if track >= 1 {
                engine::dpsnprintf(file, PATH, format.as_ptr(), track);
            } else {
                engine::dpsnprintf(file, PATH, format.as_ptr(), name);
            }
            !FS_FileExists(file).is_null()
        };
        let formats: &[&CStr] = match track {
            0 => &NAMED_FILES,
            _ => &NUMBERED_FILES,
        };
        if !formats.iter().any(|format| exists(format)) {
            return -1;
        }
        let sound = S_PrecacheSound(file.as_ptr(), false, false);
        if sound.is_null() {
            return -1;
        }
        let flags = if repeated { REPEATED } else { 0 } | FULL_VOLUME | LOCAL;
        let (origin, volume) = (vec3_origin.as_ptr(), PLAYER.volume.get());
        S_StartSound_StartPosition_Flags(-1, 0, sound, origin, volume, 0.0, position, flags, 1.0)
    }
}

/// Plays a track, also if a list is active. If it can have a number, that can stand for
/// another name.
///
/// # Safety
///
/// Only for the main thread. `name` must be a C string.
unsafe fn play(mut name: *const c_char, repeated: bool, can_be_number: bool, position: f32) {
    // SAFETY: the caller guarantees this. Other names are C strings, too.
    unsafe {
        CL_StartVideo();
        if !PLAYER.enabled.get() {
            return;
        }

        let is_number = |name| can_be_number && music::is_number(CStr::from_ptr(name).to_bytes());
        if is_number(name) {
            let track = atoi(name) as usize;
            if let Some(other) = other_name(track).filter(|&other| track > 0 && *other != 0) {
                name = other;
            }
        }
        let mut track = 0;
        if is_number(name) {
            track = atoi(name) as c_uint;
            if track == 0 {
                Con_DPrintf(c"CDAudio: Bad track number %u.\n".as_ptr(), track);
                return;
            }
        }

        CDAudio_Stop();
        let channel = start(name, track, repeated, position);
        PLAYER
            .channel
            .set((channel != -1).then_some(channel as c_uint));
        let formats = match channel {
            -1 => [
                c"Could not load BGM track %u.\n",
                c"Could not load BGM track %s.\n",
            ],
            _ => [c"BGM track %u playing...\n", c"BGM track %s playing...\n"],
        };
        if track >= 1 {
            Con_DPrintf(formats[0].as_ptr(), track);
        } else {
            Con_DPrintf(formats[1].as_ptr(), name);
        }
        if channel == -1 {
            return;
        }

        PLAYER.repeated.set(repeated);
        PLAYER.track.set(track as u8);
        PLAYER.playing.set(true);
        if PLAYER.volume.get() == 0.0 || volume_setting() == 0.0 {
            CDAudio_Pause();
        }
    }
}

/// Plays the track with this number, unless a list is active.
///
/// # Safety
///
/// Only for the main thread, like everything here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Play(track: c_int, looping: bool) {
    if LIST_NUMBER.integer() >= 0 {
        return;
    }
    let mut name = [0; 20];
    // SAFETY: the caller guarantees this, and the format fits the argument.
    unsafe {
        engine::dpsnprintf(name.as_mut_ptr(), name.len(), c"%d".as_ptr(), track);
        play(name.as_ptr(), looping, true, 0.0);
    }
}

/// Where the track is, in seconds, or -1 if it has ended or there is none.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_GetPosition() -> f32 {
    match PLAYER.channel.get() {
        // SAFETY: the caller guarantees this.
        Some(channel) => unsafe { S_GetChannelPosition(channel) },
        None => -1.0,
    }
}

/// Stops the track, and the list that it is from.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Stop() {
    if !PLAYER.enabled.get() {
        return;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        stop_list();
        if let Some(channel) = PLAYER.channel.get() {
            S_StopChannel(channel, true, true);
            PLAYER.channel.set(None);
        }
    }
    PLAYER.was_playing.set(false);
    PLAYER.playing.set(false);
}

/// Stops the track, so that it can continue.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Pause() {
    if !PLAYER.enabled.get() || !PLAYER.playing.get() {
        return;
    }
    if let Some(channel) = PLAYER.channel.get() {
        // SAFETY: the caller guarantees this.
        unsafe { S_SetChannelFlag(channel, PAUSED, true) };
        PLAYER.was_playing.set(true);
        PLAYER.playing.set(false);
    }
}

/// Continues with a track after a pause.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Resume() {
    if !PLAYER.enabled.get() || PLAYER.playing.get() || !PLAYER.was_playing.get() {
        return;
    }
    if let Some(channel) = PLAYER.channel.get() {
        // SAFETY: the caller guarantees this.
        unsafe { S_SetChannelFlag(channel, PAUSED, false) };
        PLAYER.playing.set(true);
    }
}

/// The command `cd`.
///
/// # Safety
///
/// As for [`CDAudio_Play`]. `command` must be what the engine calls commands with.
unsafe extern "C" fn control(command: *mut c_void) {
    // SAFETY: the caller guarantees this.
    let action = unsafe {
        let word = CStr::from_ptr(Bridge_Argument(command, 1));
        let action = Command::parse(word.to_bytes());
        if action != Some(Command::Remap) {
            CL_StartVideo();
        }
        action
    };
    let Some(action) = action else {
        print_help();
        return;
    };
    if action.is_for_single_tracks() && LIST_NUMBER.integer() >= 0 {
        return;
    }
    // SAFETY: as above.
    unsafe {
        match action {
            Command::On => PLAYER.enabled.set(true),
            Command::Off => {
                CDAudio_Stop();
                PLAYER.enabled.set(false);
            }
            Command::Reset => {
                PLAYER.enabled.set(true);
                CDAudio_Stop();
                forget_names();
            }
            Command::Rescan => {
                CDAudio_Shutdown();
                CDAudio_Startup();
            }
            Command::Remap => rename(command),
            Command::Play | Command::Loop => {
                let position = match Bridge_ArgumentCount(command) {
                    ..4 => 0.0,
                    _ => engine::atof(Bridge_Argument(command, 3)) as f32,
                };
                let name = Bridge_Argument(command, 2);
                play(name, action == Command::Loop, true, position);
            }
            Command::Stop => CDAudio_Stop(),
            Command::Pause => CDAudio_Pause(),
            Command::Resume => CDAudio_Resume(),
            Command::Eject if PLAYER.channel.get().is_none() => CDAudio_Stop(),
            Command::Eject | Command::Close => {}
            Command::Info => print_state(),
        }
    }
}

/// Gives names to the first tracks, or prints them if there are no more words.
///
/// # Safety
///
/// As for [`control`].
unsafe fn rename(command: *mut c_void) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let count = Bridge_ArgumentCount(command) - 2;
        if count <= 0 {
            for track in 1..TRACKS {
                if let Some(name) = other_name(track).filter(|&name| *name != 0) {
                    Con_Printf(c"  %u -> %s\n".as_ptr(), track as c_uint, name);
                }
            }
            return;
        }
        for track in 1..=count {
            if let Some(name) = other_name(track as usize) {
                let word = Bridge_Argument(command, track + 1);
                dp__strlcpy(name, word, PATH, c"CD_f".as_ptr(), line!());
            }
        }
    }
}

fn print_state() {
    let kind = if PLAYER.repeated.get() {
        c"looping"
    } else {
        c"playing"
    };
    let (kind, track) = (kind.as_ptr(), c_uint::from(PLAYER.track.get()));
    let volume = PLAYER.volume.get();
    // SAFETY: the formats fit the arguments.
    unsafe {
        if PLAYER.playing.get() {
            Con_Printf(c"Currently %s track %u\n".as_ptr(), kind, track);
        } else if PLAYER.was_playing.get() {
            Con_Printf(c"Paused %s track %u\n".as_ptr(), kind, track);
        }
        if volume >= 0.0 {
            Con_Printf(c"Volume is %f\n".as_ptr(), f64::from(volume));
        } else {
            Con_Printf(c"Can't get CD volume\n".as_ptr());
        }
    }
}

fn print_help() {
    const LINES: [&CStr; 14] = [
        c"CD commands:\n",
        c"cd on - enables CD audio system\n",
        c"cd off - stops and disables CD audio system\n",
        c"cd reset - resets CD audio system (clears track remapping and re-reads disc information)\n",
        c"cd rescan - rescans disks in drives (to use another disc)\n",
        c"cd remap <remap1> [remap2] [remap3] [...] - chooses emulated CD tracks to play when a map asks for a particular track, this has many uses\n",
        c"cd close - closes CD tray\n",
        c"cd eject - stops playing music and opens CD tray to allow you to change disc\n",
        c"cd play <tracknumber> <startposition> - plays selected track in remapping table\n",
        c"cd loop <tracknumber> <startposition> - plays and repeats selected track in remapping table\n",
        c"cd stop - stops playing current CD track\n",
        c"cd pause - pauses CD playback\n",
        c"cd resume - unpauses CD playback\n",
        c"cd info - prints basic disc information (number of tracks, currently playing track, volume level)\n",
    ];
    for line in LINES {
        // SAFETY: a C string without anything to replace.
        unsafe { Con_Printf(line.as_ptr()) };
    }
}

/// Changes the volume. There is a pause while it is 0.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
unsafe fn set_volume(volume: f32) {
    let old = PLAYER.volume.get();
    if volume == old {
        return;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        if volume <= 0.0 {
            CDAudio_Pause();
        } else {
            if old <= 0.0 {
                CDAudio_Resume();
            }
            if let Some(channel) = PLAYER.channel.get() {
                S_SetChannelVolume(channel, volume);
            }
        }
    }
    PLAYER.volume.set(volume);
}

/// Remembers where the track of the list is, if it should continue there. The list isn't
/// active any more then.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
unsafe fn stop_list() {
    if let Some(list) = PLAYER.list.get() {
        let setting = &ALL_LISTS[list].position;
        if setting.value() >= 0.0 {
            // SAFETY: the caller guarantees this.
            let position = unsafe { CDAudio_GetPosition() };
            setting.change(if position >= 0.0 { position } else { 0.0 });
        }
    }
    PLAYER.list.set(None);
    PLAYER.progress.set(Progress::No);
}

/// Goes to the next word of a list, or returns false at its end.
///
/// # Safety
///
/// `rest` must point to a C string.
unsafe fn next_word(rest: &mut *const c_char) -> bool {
    // SAFETY: the caller guarantees this. There is a C string after each word, too.
    unsafe { COM_ParseToken_Console(rest) }
}

/// Copies the word from [`next_word`].
fn copy_word(name: &mut [c_char; PATH]) {
    let caller = c"CDAudio_StartPlaylist".as_ptr();
    // SAFETY: always a C string, and the size is right.
    unsafe {
        let word = &raw const com_token;
        dp__strlcpy(name.as_mut_ptr(), word, PATH, caller, line!());
    }
}

/// Plays a track of the list that the user has chosen: the one from before, or the next one.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
unsafe fn start_list(resume: bool) {
    // SAFETY: the caller guarantees this.
    unsafe {
        CDAudio_Stop();
        let number = usize::try_from(LIST_NUMBER.integer());
        let number = number.ok().filter(|&number| number < LISTS);
        if let Some(number) = number.filter(|_| volume_setting() > 0.0) {
            play_from_list(number, resume);
        }
    }
    PLAYER.progress.set(match PLAYER.list.get() {
        Some(_) => Progress::Yes,
        None => Progress::Failed,
    });
}

/// # Safety
///
/// As for [`start_list`].
unsafe fn play_from_list(number: usize, resume: bool) {
    let list = &ALL_LISTS[number];
    let tracks = list.tracks.string();
    let (mut current, mut position) = (list.current.integer(), list.position.value());
    // SAFETY: the caller guarantees this. The engine keeps the text of the setting while this
    // only changes others.
    unsafe {
        let mut name = [0; PATH];
        if tracks.is_null() || *tracks == 0 {
            return;
        }
        let (mut rest, mut count) = (tracks, 0);
        while next_word(&mut rest) {
            if count == 0 {
                copy_word(&mut name); // stays if the number is negative
            }
            count += 1;
        }
        if count == 0 {
            return;
        }
        if resume {
            if position < 0.0 {
                position = 0.0;
            }
            current = music::keep_inside(current, count);
        } else {
            position = 0.0;
            let random = (list.random.integer() != 0)
                .then(|| (f64::from(engine::rand()) + 0.5) / (f64::from(engine::RAND_MAX) + 1.0));
            current = music::next_track(current, count, random);
        }
        list.current.change(current as f32);
        if current >= 0 {
            rest = tracks;
            if (0..=current).all(|_| next_word(&mut rest)) {
                copy_word(&mut name);
            }
        }
        if name[0] != 0 {
            play(name.as_ptr(), false, false, position);
            if PLAYER.channel.get().is_some() {
                PLAYER.list.set(Some(number));
            }
        }
    }
}

/// Follows the volume and the chosen list, and starts the next track if one has ended.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Update() {
    if !PLAYER.enabled.get() {
        return;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        set_volume(volume_setting());
        let progress = PLAYER.progress.get();
        let wanted = LIST_NUMBER.integer();
        if progress == Progress::Yes && CDAudio_GetPosition() < 0.0 {
            start_list(false);
        } else if PLAYER.last_list.get() != wanted
            || (volume_setting() > 0.0 && progress == Progress::No && wanted >= 0)
        {
            start_list(true);
        } else {
            return;
        }
    }
    PLAYER.last_list.set(LIST_NUMBER.integer());
}

/// Adds the settings and the command `cd`. Returns -1 if there is no music.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Init() -> c_int {
    // SAFETY: the caller guarantees this.
    if unsafe { Bridge_IsDedicated() } || has_parameter(c"-nocdaudio") {
        return -1;
    }
    forget_names();
    cdaudioinitialized.register();
    cdaudioinitialized.change(1.0);
    PLAYER.enabled.set(true);

    LIST_NUMBER.register();
    for list in &ALL_LISTS {
        list.tracks.register();
        list.current.register();
        list.random.register();
        list.position.register();
    }
    // SAFETY: C strings and a command, which stay.
    unsafe {
        Cmd_AddCommand(
            Setting::CLIENT | FROM_SERVER,
            c"cd".as_ptr(),
            control,
            c"execute a CD drive command (cd on/off/reset/remap/close/play/loop/stop/pause/resume/eject/info) - use cd by itself for usage".as_ptr(),
        );
    }
    0
}

/// When the sound system starts. Returns -1 if there is no music.
#[unsafe(no_mangle)]
pub extern "C" fn CDAudio_Startup() -> c_int {
    if has_parameter(c"-nocdaudio") {
        return -1;
    }
    PLAYER.started.set(true);
    // SAFETY: a C string.
    unsafe { engine::Con_Print(c"CD Audio Initialized\n".as_ptr()) };
    0
}

/// When the sound system ends.
///
/// # Safety
///
/// As for [`CDAudio_Play`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CDAudio_Shutdown() {
    if PLAYER.started.get() {
        // SAFETY: the caller guarantees this.
        unsafe { CDAudio_Stop() };
        PLAYER.started.set(false);
    }
}
