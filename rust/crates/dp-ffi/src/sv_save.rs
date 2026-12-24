//! Replaces `sv_save.c`; declared in `server.h`.
//!
//! The commands `save` and `load`. The entities and global variables of the game are written
//! and read by `prvm_edict.c`, and the rest here. Loading starts the map anew, and then puts
//! everything in the state that it had. Errors in the entities leave with `longjmp`.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_text::savegame::{self, Entry};

use crate::engine::{self, MAX_INPUTLINE, Setting};
use crate::file::tempmempool;
use crate::program::{
    Entity, ExpandableArray, Field, Global, PRVM_GetString, Program, server_program,
};
use crate::raw;

/// The format of the files, the same as in Quake.
const VERSION: c_int = 5;
/// How long the comment is, which menus show.
pub const COMMENT: usize = 39;
/// How many parameters of the first player are saved.
pub const PARAMETERS: usize = 16;
/// Space for the name of a file.
pub const PATH: usize = 128;
/// Space for how a light flickers.
pub const LIGHT_STYLE: usize = 64;
/// How many of these there can be.
pub const LIGHT_STYLES: usize = 256;
/// How many of these Quake has.
const QUAKE_LIGHT_STYLES: usize = 64;
/// How many models.
pub const MODELS: usize = 8192;
/// How many sounds.
pub const SOUNDS: usize = 4096;
/// How many entities.
pub const MAX_ENTITIES: c_int = 32768;

/// How many texts a list can have.
const MAX_TEXTS: c_int = 1 << 30;

/// In `flags` of a list of texts: it is saved.
pub const SAVED: c_uint = 1;
/// The list isn't in use, but others with higher numbers are.
pub const TEMPORARY: u8 = 128;
/// The flags that games can choose.
pub const FLAGS_OF_GAMES: c_int = 1;

const SAVE: &CStr = c"SV_Savegame_f";
const LOAD: &CStr = c"SV_Loadgame_f";

/// `savedserver_t` in `rust/bridge_common.c`: what the server has besides its entities.
#[repr(C)]
#[derive(Debug)]
pub struct SavedServer {
    /// Whether it runs.
    pub active: *mut bool,
    /// Whether time stands still.
    pub paused: *mut bool,
    /// Whether a saved game was loaded.
    pub loaded: *mut bool,
    /// The time in the game.
    pub time: *mut f64,
    /// The name of the map.
    pub map: *const c_char,
    /// The name of its file.
    pub map_file: *const c_char,
    /// The grid with the entities.
    pub world: *mut c_void,
    /// How lights flicker: a letter for each moment.
    pub light_styles: *mut [c_char; LIGHT_STYLE],
    /// The files of the models.
    pub model_names: *mut [c_char; PATH],
    /// The models themselves.
    pub models: *mut *mut c_void,
    /// The files of the sounds.
    pub sound_names: *mut [c_char; PATH],
    /// What the first player had at the start of the level.
    pub parameters: *mut f32,
    /// The time since the engine was started.
    pub now: f64,
}

/// `prvm_stringbuffer_t`: a list of texts that belongs to a game.
#[repr(C)]
#[derive(Debug)]
pub struct TextList {
    /// How many texts there is space for.
    pub space: c_int,
    /// Behind the last one.
    pub count: c_int,
    /// The texts. Some may be null.
    pub texts: *mut *const c_char,
    /// Which function of the game has created it, or null.
    pub origin: *const c_char,
    /// Whether it is saved, and whether it is in use.
    pub flags: u8,
}

unsafe extern "C" {
    /// The last word that was read from a text.
    static mut com_token: [c_char; MAX_INPUTLINE as usize];
    /// How difficult the game is.
    static mut current_skill: c_int;
    static mut skill: Setting;
    static mut developer_entityparsing: Setting;

    /// Reads the next word of a text to [`com_token`], and moves `text` behind it. At the end of
    /// the text, the word is empty, `text` becomes null, and this returns false.
    fn COM_ParseToken_Simple(
        text: *mut *const c_char,
        newlines: bool,
        backslashes: bool,
        comments: bool,
    ) -> bool;
    fn atoi(text: *const c_char) -> c_int;
    /// Abandons the frame and ends the game. Leaves with `longjmp`.
    fn Host_Error(format: *const c_char, ...) -> !;
    fn Cvar_SetValueQuick(setting: *mut Setting, value: f32);

    /// Creates a file in the directory of the player. Returns null if that doesn't work.
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    fn FS_Printf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
    /// Adds an extension to a name that has none.
    fn FS_DefaultExtension(path: *mut c_char, extension: *const c_char, size: usize);

    fn PRVM_ED_WriteGlobals(program: *mut Program, file: *mut c_void);
    fn PRVM_ED_Write(program: *mut Program, file: *mut c_void, entity: *mut Entity);
    fn PRVM_ED_ParseGlobals(program: *mut Program, text: *const c_char);
    fn PRVM_ED_ParseEdict(
        program: *mut Program,
        text: *const c_char,
        entity: *mut Entity,
        saved: bool,
    ) -> *const c_char;
    /// Makes space for more entities.
    fn PRVM_MEM_IncreaseEdicts(program: *mut Program);

    /// Behind the last number of a list.
    fn Mem_ExpandableArray_IndexRange(array: *const ExpandableArray) -> usize;
    /// The list with a number, or null.
    fn Mem_ExpandableArray_RecordAtIndex(
        array: *const ExpandableArray,
        index: usize,
    ) -> *mut c_void;
    fn BufStr_FindCreateReplace(
        program: *mut Program,
        index: c_int,
        flags: c_uint,
        format: *const c_char,
    ) -> *mut TextList;
    fn BufStr_Set(program: *mut Program, list: *mut TextList, index: c_int, text: *const c_char);
    fn BufStr_Del(program: *mut Program, list: *mut TextList);
    /// Removes all lists.
    fn BufStr_Flush(program: *mut Program);

    /// Whether the only player is the one who started the server: 1 if so.
    fn SV_IsLocalServer() -> c_int;
    fn SV_SpawnServer(map: *const c_char);
    fn SV_LinkEdict(entity: *mut Entity);
    fn World_UnlinkAll(world: *mut c_void);
    fn Mod_ForName(
        name: *const c_char,
        crash: bool,
        check: bool,
        parent: *const c_char,
    ) -> *mut c_void;

    // These are in `rust/bridge_common.c`.
    fn Bridge_SavedServer() -> SavedServer;
    /// The entity of a player, or null.
    fn Bridge_ActivePlayer(client: c_int) -> *mut Entity;
    fn Bridge_MaxClients() -> c_int;
    fn Bridge_LeaveGame();
    fn Bridge_JoinGame();
    fn Bridge_UpdateAutoCvars(program: *mut Program);
    fn Bridge_CloseSavedGame(file: *mut c_void);
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
}

/// Copies a string that may be too long. `function` is for the warning then.
macro_rules! copy_string {
    ($to:expr, $size:expr, $from:expr, $function:expr) => {
        engine::dp__strlcpy($to.cast(), $from, $size, $function.as_ptr(), line!())
    };
}

/// All lists of texts of a program, with their numbers.
///
/// # Safety
///
/// The program must be loaded. Lists can be removed meanwhile, but not added.
unsafe fn text_lists(program: *mut Program) -> impl Iterator<Item = (c_int, *mut TextList)> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let array = &raw const (*program).string_buffers;
        let count = Mem_ExpandableArray_IndexRange(array) as c_int;
        (0..count).filter_map(move |number| {
            let list = Mem_ExpandableArray_RecordAtIndex(array, number as usize).cast::<TextList>();
            (!list.is_null()).then_some((number, list))
        })
    }
}

/// Writes a line for each name in a list, except for the first one.
///
/// # Safety
///
/// The file must be open, and the list must have so many names. The format needs a number and
/// a text.
unsafe fn write_names<const SIZE: usize>(
    file: *mut c_void,
    format: &CStr,
    names: *mut [c_char; SIZE],
    range: core::ops::Range<usize>,
) {
    for number in range {
        // SAFETY: the caller guarantees this.
        unsafe {
            let name = names.add(number).cast::<c_char>();
            if *name != 0 {
                FS_Printf(file, format.as_ptr(), number as c_int, name);
            }
        }
    }
}

/// Writes the texts that the game wants to save.
///
/// # Safety
///
/// The file must be open, and the program loaded.
unsafe fn write_text_lists(file: *mut c_void, program: *mut Program) {
    let mut line = [0; MAX_INPUTLINE as usize];
    // SAFETY: the caller guarantees this, and the lists have so many texts.
    unsafe {
        for (number, list) in text_lists(program) {
            let flags = c_uint::from((*list).flags);
            if flags & SAVED == 0 {
                continue;
            }
            FS_Printf(
                file,
                c"sv.buffer %i %i \"string\"\n".as_ptr(),
                number,
                flags as c_int & FLAGS_OF_GAMES,
            );
            for place in 0..(*list).count {
                let text = *(*list).texts.add(place as usize);
                if text.is_null() {
                    continue;
                }
                let length = savegame::escape(raw::text(text), &mut line);
                line[length] = 0;
                FS_Printf(
                    file,
                    c"sv.bufstr %i %i \"%s\"\n".as_ptr(),
                    number,
                    place,
                    line.as_ptr(),
                );
            }
        }
    }
}

/// Writes the state of a program to a file, also after an error in it. Only that of the
/// server can be loaded.
///
/// # Safety
///
/// `prog` must be loaded, and `name` a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_Savegame_to(prog: *mut Program, name: *const c_char) {
    // SAFETY: the caller guarantees this, and the engine has all of the server's state. The
    // formats fit the arguments. Nothing here has a destructor.
    unsafe {
        let server = Bridge_SavedServer();
        let is_server = prog == server_program();
        let has_style = |style: usize| (*server.light_styles.add(style))[0] != 0;
        // More than Quake has, if necessary.
        let styles = (QUAKE_LIGHT_STYLES..LIGHT_STYLES)
            .rfind(|&style| has_style(style))
            .map_or(QUAKE_LIGHT_STYLES, |last| last + 1);

        engine::Con_Printf(c"Saving game to %s...\n".as_ptr(), name);
        let file = FS_OpenRealFile(name, c"wb".as_ptr(), false);
        if file.is_null() {
            engine::Con_Print(c"^1ERROR: couldn't open.\n".as_ptr());
            return;
        }
        FS_Printf(file, c"%i\n".as_ptr(), VERSION);

        let mut comment = [0_u8; COMMENT + 1];
        let (text, size) = (comment.as_mut_ptr().cast(), comment.len());
        if is_server {
            let map = Program::integer(prog, (*prog).entities, Field::Message);
            let monsters = [Global::KilledMonsters, Global::TotalMonsters]
                .map(|global| Program::global_float(prog, global) as c_int);
            engine::dpsnprintf(
                text,
                size,
                c"%-21.21s kills:%3i/%3i".as_ptr(),
                PRVM_GetString(prog, map),
                monsters[0],
                monsters[1],
            );
        } else {
            let format = c"(crash dump of %s progs)".as_ptr();
            engine::dpsnprintf(text, size, format, (*prog).name);
        }
        savegame::clean_comment(&mut comment[..COMMENT]);
        comment[COMMENT] = 0;
        FS_Printf(file, c"%s\n".as_ptr(), comment.as_ptr());

        for i in 0..PARAMETERS {
            if is_server {
                let parameter = f64::from(*server.parameters.add(i));
                FS_Printf(file, c"%f\n".as_ptr(), parameter);
            } else {
                FS_Printf(file, c"(dummy)\n".as_ptr());
            }
        }
        let (difficulty, map, time) = if is_server {
            (current_skill, server.map, *server.time)
        } else {
            (0, c"(dummy)".as_ptr(), server.now)
        };
        FS_Printf(file, c"%d\n".as_ptr(), difficulty);
        FS_Printf(file, c"%s\n".as_ptr(), map);
        FS_Printf(file, c"%f\n".as_ptr(), time);
        for style in 0..styles {
            let text = if is_server && has_style(style) {
                server.light_styles.add(style).cast()
            } else {
                c"m".as_ptr()
            };
            FS_Printf(file, c"%s\n".as_ptr(), text);
        }

        PRVM_ED_WriteGlobals(prog, file);
        let mut number = 0;
        while number < (*prog).entity_count {
            FS_Printf(file, c"// edict %d\n".as_ptr(), number);
            PRVM_ED_Write(prog, file, Program::entity(prog, number));
            number += 1;
        }

        // What Quake doesn't know.
        FS_Printf(file, c"/*\n// DarkPlaces extended savegame\n".as_ptr());
        if is_server {
            let format = c"sv.lightstyles %i %s\n";
            write_names(file, format, server.light_styles, 0..LIGHT_STYLES);
        }
        let format = c"sv.model_precache %i %s\n";
        write_names(file, format, server.model_names, 1..MODELS);
        let format = c"sv.sound_precache %i %s\n";
        write_names(file, format, server.sound_names, 1..SOUNDS);
        write_text_lists(file, prog);
        FS_Printf(file, c"*/\n".as_ptr());

        Bridge_CloseSavedGame(file);
        engine::Con_Print(c"done.\n".as_ptr());
    }
}

/// The command `save`.
///
/// # Safety
///
/// Only the main thread may call this, with a command that the engine has read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_Savegame_f(cmd: *mut c_void) {
    let program = server_program();
    // SAFETY: the caller guarantees this. The program is loaded if the server is active.
    unsafe {
        if !*Bridge_SavedServer().active {
            engine::Con_Print(c"^1Can't save - no server running.\n".as_ptr());
            return;
        }
        if Bridge_ArgumentCount(cmd) != 2 {
            engine::Con_Print(c"save <savename> : save a game\n".as_ptr());
            return;
        }
        let argument = Bridge_Argument(cmd, 1);
        if raw::text(argument).windows(2).any(|part| part == b"..") {
            engine::Con_Print(c"^1Relative pathnames are not allowed.\n".as_ptr());
            return;
        }
        for client in 0..Bridge_MaxClients() {
            let player = Bridge_ActivePlayer(client);
            if !player.is_null() && Program::floats(program, player, Field::DeadFlag) != [0.0] {
                engine::Con_Print(c"^1Can't savegame with a dead player\n".as_ptr());
                return;
            }
        }
        if Program::global_float(program, Global::Intermission) != 0.0 {
            engine::Con_Print(c"^1Can't save in intermission.\n".as_ptr());
            return;
        }
        if SV_IsLocalServer() != 1 {
            engine::Con_Print(c"^3Warning: saving a multiplayer game may have strange results when restored (to properly resume, all players must join in the same player slots and then the game can be reloaded).\n".as_ptr());
        }

        let mut name: [c_char; PATH] = [0; PATH];
        copy_string!(name.as_mut_ptr(), PATH, argument, SAVE);
        FS_DefaultExtension(name.as_mut_ptr(), c".sav".as_ptr(), PATH);
        SV_Savegame_to(program, name.as_ptr());
    }
}

/// Reads the words of a text. Each one is in [`com_token`] until the next.
struct Reader {
    /// Where the next one starts. Null at the end.
    next: *const c_char,
}

impl Reader {
    /// Goes to the next word. Returns whether there is one.
    ///
    /// # Safety
    ///
    /// The text must still be there.
    unsafe fn advance(&mut self) -> bool {
        // SAFETY: the caller guarantees this.
        unsafe { COM_ParseToken_Simple(&mut self.next, false, false, true) }
    }

    /// Goes to the next line.
    ///
    /// # Safety
    ///
    /// As for [`advance`](Self::advance).
    unsafe fn skip_line(&mut self) {
        // SAFETY: the caller guarantees this. A line break is a word here.
        unsafe {
            while COM_ParseToken_Simple(&mut self.next, true, false, true) && !is_word(b"\n") {}
        }
    }
}

/// The word that was read last.
fn word() -> *const c_char {
    (&raw const com_token).cast()
}

/// Whether it is this one.
fn is_word(text: &[u8]) -> bool {
    let first = word().cast::<u8>();
    let mut letters = text.iter().chain(&[0]).enumerate();
    // SAFETY: it is always terminated, this stops at its end or before, and nothing changes it
    // meanwhile.
    letters.all(|(place, &letter)| unsafe { *first.add(place) == letter })
}

/// Whether it starts with a brace, as the global variables and each entity do.
fn is_brace() -> bool {
    // SAFETY: as above.
    unsafe { *word() == b'{' as c_char }
}

/// The word as a whole number.
fn word_as_integer() -> c_int {
    // SAFETY: as above.
    unsafe { atoi(word()) }
}

/// The word as a number.
fn word_as_float() -> f64 {
    // SAFETY: as above.
    unsafe { engine::atof(word()) }
}

/// Prints what is done next, if the user wants to know.
fn report(what: &CStr) {
    // SAFETY: the engine has the setting, and the format fits the arguments.
    unsafe {
        if developer_entityparsing.integer != 0 {
            let format = c"%s: %s\n".as_ptr();
            engine::Con_Printf(format, LOAD.as_ptr(), what.as_ptr());
        }
    }
}

/// Reads the global variables and all entities. Returns the place behind them, and how many
/// entities there are. If something is wrong, this frees `text` and leaves with `longjmp`.
///
/// # Safety
///
/// The server must run, and `reader` read `text`.
unsafe fn load_entities(
    program: *mut Program,
    reader: &mut Reader,
    text: *mut c_char,
) -> (*const c_char, c_int) {
    let mut end = reader.next;
    // The global variables come first.
    let mut number = -1;
    // SAFETY: the caller guarantees this, and the numbers of entities are checked. Nothing here
    // has a destructor.
    unsafe {
        loop {
            let mut start = Reader { next: reader.next };
            while reader.advance() && !is_word(b"}") {}
            if !start.advance() {
                return (end, number);
            }
            if !is_word(b"{") {
                engine::free(text.cast(), c"sv_save.rs", line!());
                Host_Error(c"%s: first token isn't a brace".as_ptr(), LOAD.as_ptr());
            }
            if number == -1 {
                report(c"loading globals");
                PRVM_ED_ParseGlobals(program, start.next);
                Bridge_UpdateAutoCvars(program);
            } else {
                if number >= MAX_ENTITIES {
                    engine::free(text.cast(), c"sv_save.rs", line!());
                    let format =
                        c"%s: too many edicts in save file (reached MAX_EDICTS %i)".as_ptr();
                    Host_Error(format, LOAD.as_ptr(), MAX_ENTITIES);
                }
                let space = || (*program).max_entities;
                while number >= space() {
                    PRVM_MEM_IncreaseEdicts(program);
                }
                let entity = Program::entity(program, number);
                (*entity)
                    .fields
                    .write_bytes(0, raw::length((*program).entity_size));
                (*entity).free = false;
                if developer_entityparsing.integer != 0 {
                    let format = c"%s: loading edict %d\n".as_ptr();
                    engine::Con_Printf(format, LOAD.as_ptr(), number);
                }
                PRVM_ED_ParseEdict(program, start.next, entity, true);
                if !(*entity).free {
                    SV_LinkEdict(entity);
                }
            }
            end = reader.next;
            number += 1;
        }
    }
}

/// The rest of a line about a list of texts, or about a text in it.
///
/// # Safety
///
/// The server must run, and the text of `reader` still be there.
unsafe fn load_text(program: *mut Program, reader: &mut Reader, entry: Entry) {
    let format = c"string".as_ptr();
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if entry == Entry::Buffer {
            if !reader.advance() {
                engine::Con_Printf(
                    c"^3unexpected end of line when parsing sv.buffer (expected buffer index)\n"
                        .as_ptr(),
                );
                return;
            }
            let number = word_as_integer();
            if number < 0 {
                let format = c"^3unsupported stringbuffer index %i \"%s\"\n".as_ptr();
                engine::Con_Printf(format, number, word());
                return;
            }
            let mut flags = SAVED;
            if reader.advance() {
                flags |= word_as_integer() as c_uint;
            }
            if BufStr_FindCreateReplace(program, number, flags, format).is_null() {
                engine::Con_Printf(c"^1failed to create stringbuffer %i\n".as_ptr(), number);
            }
            return;
        }

        if !reader.advance() {
            engine::Con_Printf(c"^3unexpected end of line when parsing sv.bufstr\n".as_ptr());
            return;
        }
        let number = word_as_integer();
        let list = BufStr_FindCreateReplace(program, number, SAVED, format);
        if list.is_null() {
            let format = c"^1failed to create stringbuffer %i \"%s\"\n".as_ptr();
            engine::Con_Printf(format, number, word());
            return;
        }
        if !reader.advance() {
            engine::Con_Printf(
                c"^3unexpected end of line when parsing sv.bufstr (expected strindex)\n".as_ptr(),
            );
            return;
        }
        let place = word_as_integer();
        if !reader.advance() {
            engine::Con_Printf(
                c"^3unexpected end of line when parsing sv.bufstr (expected string)\n".as_ptr(),
            );
            return;
        }
        if place < MAX_TEXTS {
            BufStr_Set(program, list, place, word());
        }
    }
}

/// Reads what Quake doesn't know, which replaces what the start of the map has set.
///
/// # Safety
///
/// As for [`load_text`].
unsafe fn load_extended(program: *mut Program, server: &SavedServer, reader: &mut Reader) {
    // SAFETY: the caller guarantees this. The lists have so many names, and the formats fit the
    // arguments.
    unsafe {
        server.light_styles.write_bytes(0, LIGHT_STYLES);
        server.model_names.write_bytes(0, MODELS);
        server.sound_names.write_bytes(0, SOUNDS);
        BufStr_Flush(program);

        while reader.advance() {
            let entry = Entry::from_word(raw::text(word()));
            let (limit, kind) = match entry {
                Some(Entry::LightStyle) => (LIGHT_STYLES, c"lightstyle"),
                Some(Entry::Model) => (MODELS, c"model"),
                Some(Entry::Sound) => (SOUNDS, c"sound"),
                Some(entry) => {
                    load_text(program, reader, entry);
                    reader.skip_line();
                    continue;
                }
                None => {
                    reader.skip_line();
                    continue;
                }
            };
            reader.advance();
            let number = word_as_integer();
            reader.advance();
            match usize::try_from(number) {
                Ok(place) if place < limit => match entry {
                    Some(Entry::LightStyle) => {
                        let style = server.light_styles.add(place);
                        copy_string!(style, LIGHT_STYLE, word(), LOAD);
                    }
                    Some(Entry::Sound) => {
                        copy_string!(server.sound_names.add(place), PATH, word(), LOAD);
                    }
                    _ => {
                        let name = server.model_names.add(place).cast::<c_char>();
                        copy_string!(name, PATH, word(), LOAD);
                        // A part of the map.
                        let parent = if *name == b'*' as c_char {
                            server.map_file
                        } else {
                            ptr::null()
                        };
                        *server.models.add(place) = Mod_ForName(name, true, false, parent);
                    }
                },
                _ => {
                    let format = c"^3unsupported %s %i \"%s\"\n".as_ptr();
                    engine::Con_Printf(format, kind.as_ptr(), number, word());
                }
            }
            reader.skip_line();
        }
    }
}

/// The command `load`.
///
/// # Safety
///
/// Only the main thread may call this, with a command that the engine has read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_Loadgame_f(cmd: *mut c_void) {
    let program = server_program();
    // SAFETY: the caller guarantees this. The program is loaded when the server is active, and
    // the text ends with a zero. Starting the server and reading entities can leave with
    // `longjmp`, and nothing here has a destructor.
    unsafe {
        if Bridge_ArgumentCount(cmd) != 2 {
            engine::Con_Print(c"load <savename> : load a game\n".as_ptr());
            return;
        }
        let mut name: [c_char; PATH] = [0; PATH];
        copy_string!(name.as_mut_ptr(), PATH, Bridge_Argument(cmd, 1), LOAD);
        FS_DefaultExtension(name.as_mut_ptr(), c".sav".as_ptr(), PATH);
        engine::Con_Printf(c"Loading game from %s...\n".as_ptr(), name.as_ptr());
        Bridge_LeaveGame();

        let text: *mut c_char =
            FS_LoadFile(name.as_ptr(), tempmempool, false, ptr::null_mut()).cast();
        if text.is_null() {
            engine::Con_Print(c"^1ERROR: couldn't open.\n".as_ptr());
            return;
        }
        let free = |line| engine::free(text.cast(), c"sv_save.rs", line);
        let mut reader = Reader { next: text };
        report(c"loading version");
        reader.advance();
        let version = word_as_integer();
        if version != VERSION {
            free(line!());
            let format = c"^1Savegame is version %i, not %i\n".as_ptr();
            engine::Con_Printf(format, version, VERSION);
            return;
        }
        report(c"loading description");
        reader.advance();
        let mut parameters = [0.0; PARAMETERS];
        for parameter in &mut parameters {
            reader.advance();
            *parameter = word_as_float() as f32;
        }
        // Old versions of Quake write this with a fraction.
        reader.advance();
        current_skill = (word_as_float() + 0.5) as c_int;
        Cvar_SetValueQuick(&raw mut skill, current_skill as f32);
        report(c"loading mapname");
        reader.advance();
        let mut map: [c_char; PATH] = [0; PATH];
        copy_string!(map.as_mut_ptr(), PATH, word(), LOAD);
        report(c"loading time");
        reader.advance();
        let time = word_as_float() as f32;

        report(c"spawning server");
        SV_SpawnServer(map.as_ptr());
        let server = Bridge_SavedServer();
        if !*server.active {
            free(line!());
            engine::Con_Printf(c"^1Couldn't load map \"%s\"\n".as_ptr(), map.as_ptr());
            return;
        }
        // Until all players are there.
        *server.paused = true;
        *server.loaded = true;

        report(c"loading light styles");
        for style in 0..LIGHT_STYLES {
            let start = reader.next;
            reader.advance();
            // Quake has fewer of them.
            if is_brace() {
                reader.next = start;
                break;
            }
            copy_string!(server.light_styles.add(style), LIGHT_STYLE, word(), LOAD);
        }
        // Later versions may have something else here.
        report(c"skipping until globals");
        loop {
            let start = reader.next;
            if !reader.advance() {
                break;
            }
            if is_brace() {
                reader.next = start;
                break;
            }
        }

        World_UnlinkAll(server.world);
        let (mut end, count) = load_entities(program, &mut reader, text);
        (*program).entity_count = count;
        *server.time = time.into();
        let first_player = server.parameters.cast::<[f32; PARAMETERS]>();
        first_player.write(parameters);

        report(c"skipping until extended data");
        if !end.is_null() {
            let byte = |place| *end.add(place) as u8;
            let mut place = 0;
            while matches!(byte(place), b'\r' | b'\n') {
                place += 1;
            }
            if byte(place) == b'/'
                && byte(place + 1) == b'*'
                && matches!(byte(place + 2), b'\r' | b'\n')
            {
                report(c"loading extended data");
                engine::Con_Printf(c"Loading extended DarkPlaces savegame\n".as_ptr());
                end = end.add(place + 2);
                load_extended(program, &server, &mut Reader { next: end });
            }
        }
        free(line!());

        for (_, list) in text_lists(program) {
            if (*list).flags & TEMPORARY != 0 {
                BufStr_Del(program, list);
            }
        }
        report(c"finished");
        // The player joins the game again.
        Bridge_JoinGame();
    }
}
