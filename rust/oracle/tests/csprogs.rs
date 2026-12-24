//! `csprogs.c` against its Rust replacement: what the client tells its program, when it calls
//! which function of it, and what it makes of the program's entities.
//!
//! The functions of the program are made up in `engine.c`. They print what they get, and change
//! some of what a real program can change.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_int};
use std::mem::{MaybeUninit, offset_of};
use std::ptr::{addr_of, null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::com_crc16::CRC_Block;
use dp_ffi::csprogs::{FIELDS, GLOBALS, Required};
use dp_ffi::drawn::Drawn;
use dp_ffi::message::Message;
use dp_ffi::model::Model;
use dp_ffi::program::{Field, Global, Known, Private, Program};
use dp_math::matrix::Matrix;
use dp_net::download::{COMMAND, DATA};
use dp_oracle::com_msg::{oracle_error, oracle_message, oracle_message_state};
use dp_oracle::files::oracle_set_file;
use dp_oracle::meshqueue::oracle_catch_call;
use dp_oracle::{Rng, console, csprogs::*};
use dp_render::appearance::{effect, render, request};

const ENTITIES: usize = 12;
/// How many entities the server can have.
const SERVER: c_int = 32768;
const PROGRAM: &CStr = c"game.dat";
/// Which protocols there are, besides those that nothing here treats differently.
const DARKPLACES: c_int = 1;
const NEHAHRA_MOVIE: c_int = 10;
const QUAKEWORLD: c_int = 12;

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    let guard = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: only the holder of the lock uses these.
    unsafe {
        c_gamename = c"Storm".as_ptr();
        gamename = c"Storm".as_ptr();
    }
    guard
}

/// The sizes of the program: how many fields and global variables.
fn sizes() -> [usize; 2] {
    let (layout, _) = layout();
    let [.., fields, globals, _] = layout[..] else {
        unreachable!()
    };
    [fields, globals]
}

fn layout() -> (Vec<usize>, Vec<c_int>) {
    let (mut places, mut constants) = (vec![0; 200], vec![0; 100]);
    // SAFETY: there is enough space.
    unsafe {
        let count = oracle_csqc_layout(places.as_mut_ptr());
        places.truncate(count);
        let count = oracle_csqc_constants(constants.as_mut_ptr());
        constants.truncate(count);
    }
    (places, constants)
}

#[test]
fn layouts_match() {
    let (places, constants) = layout();
    let mut rust = vec![
        size_of::<Drawn>(),
        offset_of!(Drawn, matrix),
        offset_of!(Drawn, inverse),
        offset_of!(Drawn, alpha),
        offset_of!(Drawn, scale),
        offset_of!(Drawn, transparent_offset),
        offset_of!(Drawn, model),
        offset_of!(Drawn, number),
        offset_of!(Drawn, effects),
        offset_of!(Drawn, skin),
        offset_of!(Drawn, flags),
        offset_of!(Drawn, color),
        offset_of!(Drawn, glow),
        offset_of!(Drawn, animations),
        offset_of!(Drawn, changed),
        offset_of!(Drawn, mins),
        offset_of!(Drawn, maxs),
        offset_of!(Drawn, frames),
        offset_of!(Drawn, skeleton),
        offset_of!(Drawn, ambient_light),
        offset_of!(Drawn, diffuse_light),
        offset_of!(Drawn, light_direction),
        offset_of!(Drawn, light_origin),
        offset_of!(Drawn, allows_decals),
        offset_of!(Drawn, decals),
        offset_of!(Drawn, wave_parameters),
        offset_of!(Program, ready_time),
        offset_of!(Program, pool),
        offset_of!(Program, polygon_is_flat),
        offset_of!(Program, entity_count),
        offset_of!(Program, entity_limit),
        offset_of!(Program, reserved_entities),
        offset_of!(Program, entity_private_size),
        offset_of!(Program, extensions),
        offset_of!(Program, before_growth),
        offset_of!(Program, after_growth),
        offset_of!(Program, prepare_entity),
        offset_of!(Program, free_entity),
        offset_of!(Program, count_entities),
        offset_of!(Program, wants_entity),
        offset_of!(Program, start),
        offset_of!(Program, stop),
        size_of::<Private>(),
        offset_of!(Private, moved),
        offset_of!(Private, animations),
        offset_of!(Model, effects),
    ];
    let fields = [
        Field::Alpha,
        Field::CameraTransform,
        Field::ColorMap,
        Field::ColorMod,
        Field::Effects,
        Field::EntNum,
        Field::GlowMod,
        Field::Model,
        Field::PreDraw,
        Field::RenderFlags,
        Field::Scale,
        Field::ShaderTime,
        Field::Skin,
        Field::WaveParameter0,
        Field::WaveParameter1,
        Field::WaveParameter2,
        Field::WaveParameter3,
        Field::AmbientLight,
        Field::DiffuseLight,
        Field::LightDirection,
    ];
    let globals = [
        Global::ClientCommandFrame,
        Global::ClientTime,
        Global::Coop,
        Global::Deathmatch,
        Global::DamageOrigin,
        Global::DamageSaved,
        Global::DamageTaken,
        Global::FrameTime,
        Global::InputAngles,
        Global::InputButtons,
        Global::InputMovement,
        Global::ClientIntermission,
        Global::MapName,
        Global::MaxClients,
        Global::LocalEntity,
        Global::LocalPlayer,
        Global::MoveInWater,
        Global::MoveOnGround,
        Global::MoveOrigin,
        Global::MoveVelocity,
        Global::ShowScores,
        Global::ServerCommandFrame,
        Global::ServerDeltaTime,
        Global::ServerPreviousTime,
        Global::ServerTime,
        Global::TraceEnd,
        Global::TraceNetworkEntity,
        Global::TransparentOffset,
        Global::Forward,
        Global::Right,
        Global::Up,
        Global::ViewAngles,
        Global::ViewPunchAngle,
        Global::ViewPunchVector,
    ];
    let functions = [
        Known::ConsoleCommand,
        Known::EntityRemove,
        Known::EntitySpawn,
        Known::EntityUpdate,
        Known::EventSound,
        Known::Init,
        Known::InputEvent,
        Known::ParseCenterPrint,
        Known::ParsePrint,
        Known::ParseCommand,
        Known::ParseTempEntity,
        Known::Shutdown,
        Known::UpdateView,
        Known::DrawHud,
        Known::DrawScores,
    ];
    let int = size_of::<c_int>();
    rust.extend(fields.map(|field| field as usize * int));
    rust.extend(globals.map(|global| global as usize * int));
    rust.extend(functions.map(|function| function as usize * int));
    assert_eq!(places[..places.len() - 3], rust);
    assert_eq!(places[places.len() - 1], ENTITIES);

    let rust = [
        render::VIEW_MODEL,
        render::EXTERIOR,
        render::WORLD_OBJECT,
        render::CUSTOM_LIGHT,
        render::SHADOW,
        render::LIGHT,
        render::NO_SELF_SHADOW,
        render::NO_DEPTH_TEST,
        render::ADDITIVE,
        render::DOUBLE_SIDED,
        render::DYNAMIC_LIGHT,
        effect::ADDITIVE,
        effect::FULLBRIGHT,
        effect::NO_SHADOW,
        effect::NO_DEPTH_TEST,
        effect::DOUBLE_SIDED,
        effect::NO_SELF_SHADOW,
        effect::DYNAMIC_LIGHT,
        request::VIEW_MODEL,
        request::EXTERIOR,
        request::DEPTH_HACK,
        request::ADDITIVE,
        request::TRANSPARENT_OFFSET,
        request::WORLD_OBJECT,
        request::FULLBRIGHT,
        request::NO_SHADOW,
        request::CUSTOM_LIGHT,
        request::DYNAMIC_LIGHT,
        COMMAND.into(),
        DATA.into(),
    ];
    assert_eq!(constants, rust);
}

#[test]
fn programs_need_the_same() {
    let list = |required: &[Required]| -> Vec<(c_int, CString)> {
        // SAFETY: the names are strings.
        let entry = |r: &Required| (r.kind, unsafe { CStr::from_ptr(r.name) }.to_owned());
        required.iter().map(entry).collect()
    };
    // SAFETY: if C has fewer, the test with a whole program shows that.
    let [fields, globals] = unsafe {
        [
            std::slice::from_raw_parts(addr_of!(c_cl_reqfields), FIELDS.len()),
            std::slice::from_raw_parts(addr_of!(c_cl_reqglobals), GLOBALS.len()),
        ]
    };
    assert_eq!(list(fields), list(FIELDS));
    assert_eq!(list(globals), list(GLOBALS));
}

/// Something that the engine asks for.
#[derive(Clone, Debug)]
enum Action {
    HideTraces,
    Damage(c_int, c_int, [f32; 3]),
    NetworkTimes(f64, f64),
    Predraw(c_int),
    Think(c_int),
    Draw(c_int, bool),
    Input(c_int, f32, f32),
    View(f64),
    Hud(f64),
    Command(CString),
    Effect,
    ServerCommand(CString),
    Print(CString),
    CenterPrint(CString),
    Intermission(c_int),
    Scores(c_int),
    Sound(c_int, c_int, [f32; 7], c_int),
    ReadEntities,
    Start,
    Stop,
    SoundOrigin(c_int),
    Camera(c_int, u8, [f32; 16]),
    Viewer,
    Hook(c_int, c_int),
}

/// What [`perform`] does, and its result.
struct Step {
    functions: &'static Functions,
    is_c: bool,
    hooks: *const Program,
    action: Action,
    result: String,
}

thread_local! {
    /// Where to copy the program to after a test, or null.
    static KEEP: Cell<*mut Program> = const { Cell::new(null_mut()) };
}

static mut STEP: *mut Step = null_mut();

extern "C" fn perform() {
    // SAFETY: the holder of the lock has set it. If the engine leaves with an error, nothing
    // here has to be freed.
    unsafe {
        let step = &mut *STEP;
        let f = step.functions;
        let number = match &step.action {
            Action::HideTraces => {
                (f.CL_VM_PreventInformationLeaks)();
                0
            }
            Action::Damage(take, save, origin) => {
                (f.CL_VM_UpdateDmgGlobals)(*take, *save, origin);
                0
            }
            Action::NetworkTimes(new, old) => {
                (f.CSQC_UpdateNetworkTimes)(*new, *old);
                0
            }
            Action::Predraw(entity) => {
                (f.CSQC_Predraw)(oracle_shared_entity(*entity));
                0
            }
            Action::Think(entity) => {
                (f.CSQC_Think)(oracle_shared_entity(*entity));
                0
            }
            Action::Draw(entity, owned) => {
                let number = if *owned { *entity } else { 0 };
                (f.CSQC_AddRenderEdict)(oracle_shared_entity(*entity), number).into()
            }
            Action::Input(kind, x, y) => (f.CL_VM_InputEvent)(*kind, *x, *y).into(),
            Action::View(time) => (f.CL_VM_UpdateView)(*time).into(),
            Action::Hud(time) => {
                (f.CL_VM_DrawHud)(*time);
                0
            }
            Action::Command(text) => {
                (f.CL_VM_ConsoleCommand)(text.as_ptr(), text.count_bytes()).into()
            }
            Action::Effect => (f.CL_VM_Parse_TempEntity)().into(),
            Action::ServerCommand(text) => {
                (f.CL_VM_Parse_StuffCmd)(text.as_ptr(), text.count_bytes());
                0
            }
            Action::Print(text) => {
                (f.CSQC_AddPrintText)(text.as_ptr(), text.count_bytes());
                0
            }
            Action::CenterPrint(text) => {
                (f.CL_VM_Parse_CenterPrint)(text.as_ptr(), text.count_bytes());
                0
            }
            Action::Intermission(state) => {
                (f.CL_VM_UpdateIntermissionState)(*state);
                0
            }
            Action::Scores(shown) => {
                (f.CL_VM_UpdateShowingScoresState)(*shown);
                0
            }
            Action::Sound(sound, entity, [volume, attenuation, speed, channel, at @ ..], flags) => {
                (f.CL_VM_Event_Sound)(
                    *sound,
                    *volume,
                    *channel as c_int,
                    *attenuation,
                    *entity,
                    at,
                    *flags,
                    *speed,
                )
                .into()
            }
            Action::ReadEntities => {
                (f.CSQC_ReadEntities)();
                0
            }
            Action::Start => {
                (f.CL_VM_Init)();
                0
            }
            Action::Stop => {
                (f.CL_VM_ShutDown)();
                0
            }
            Action::SoundOrigin(number) => {
                let mut origin = [5.0; 3];
                let exists = (f.CL_VM_GetEntitySoundOrigin)(*number, &mut origin);
                step.result = format!("{:?}", origin.map(f32::to_bits));
                exists.into()
            }
            Action::Camera(entity, missing, numbers) => {
                let [a, b, c, d, e, g, h, i, j, k, l, m, plane @ ..] = *numbers;
                let mut matrix = Matrix::from_rows([[a, b, c, d], [e, g, h, i], [j, k, l, m]]);
                // C also has some bits for the signs of the normal, which stay as they are.
                let mut plane = (plane, [7_u32; 2]);
                let mut origin = [5.0; 3];
                let is_camera = (f.CL_VM_TransformView)(
                    *entity,
                    if missing & 1 != 0 {
                        null_mut()
                    } else {
                        &mut matrix
                    },
                    if missing & 2 != 0 {
                        null_mut()
                    } else {
                        &mut plane.0
                    },
                    if missing & 4 != 0 {
                        null_mut()
                    } else {
                        &mut origin
                    },
                );
                step.result = format!("{matrix:?} {plane:?} {origin:?}");
                is_camera.into()
            }
            Action::Viewer if step.is_c => c_CL_VM_GetViewEntity(),
            Action::Viewer => CL_VM_GetViewEntity(),
            Action::Hook(hook, entity) => {
                oracle_call_hook(step.hooks, *hook, *entity);
                0
            }
        };
        step.result += &format!(" -> {number}");
    }
}

/// The program, the entities and the message for a test. [`Setup`] has pointers to these.
struct Client {
    setup: Setup,
    globals: Vec<f32>,
    fields: Vec<f32>,
    free: [bool; ENTITIES],
    message: Vec<u8>,
    caught: Option<Vec<u8>>,
    names: CString,
    files: Vec<(CString, Vec<u8>)>,
    /// Whether the entities are in the world.
    linked: bool,
}

impl Client {
    /// Does this with both versions. Returns what they printed, and what has changed.
    fn compare(&mut self, actions: &[Action], hooks: &[Box<Program>; 2]) -> String {
        let versions = [(&C, true), (&RUST, false)];
        let [c, rust] = [0, 1].map(|i| {
            let (functions, is_c) = versions[i];
            self.run(functions, is_c, &raw const *hooks[i], actions)
        });
        if c != rust {
            let mut lines = c.lines().zip(rust.lines());
            let first = lines.position(|(c, rust)| c != rust);
            let first = first.unwrap_or(c.lines().count().min(rust.lines().count()));
            let part = |text: &str| -> String {
                let lines = text.lines().skip(first.saturating_sub(8)).take(12);
                lines
                    .map(|line| format!("  {}\n", &line[..line.len().min(300)]))
                    .collect()
            };
            panic!(
                "{actions:?}\n{:?}\nC:\n{}Rust:\n{}",
                self.setup,
                part(&c),
                part(&rust)
            );
        }
        c
    }

    fn run(
        &mut self,
        functions: &'static Functions,
        is_c: bool,
        hooks: *const Program,
        actions: &[Action],
    ) -> String {
        console();
        self.setup.globals = self.globals.as_ptr();
        self.setup.fields = self.fields.as_ptr();
        self.setup.free = self.free.as_ptr();
        self.setup.message = self.message.as_mut_ptr();
        self.setup.message_size = self.message.len() as c_int;
        self.setup.functionnames = self.names.as_ptr();
        (self.setup.caught, self.setup.caught_size) = match &self.caught {
            Some(data) => (data.as_ptr(), data.len() as c_int),
            None => (null(), 0),
        };
        let mut result = String::new();
        // SAFETY: everything that the setup points to lives until the end, and the lock makes
        // sure that this is the only test that runs.
        unsafe {
            for (name, data) in &self.files {
                oracle_set_file(name.as_ptr(), data.as_ptr(), data.len());
            }
            oracle_shared_client(&self.setup);
            if self.linked {
                oracle_link_shared();
            }
            for action in actions {
                let mut step = Step {
                    functions,
                    is_c,
                    hooks,
                    action: action.clone(),
                    result: String::new(),
                };
                STEP = &mut step;
                if oracle_catch_call(perform) {
                    let error = CStr::from_ptr(oracle_error()).to_string_lossy();
                    result += &format!("error {error}\n");
                } else {
                    result += &format!("{}\n", step.result);
                }
            }
            let keep = KEEP.get();
            if !keep.is_null() {
                oracle_keep_hooks(keep);
            }
            oracle_print_shared();
            for (name, _) in &self.files {
                oracle_set_file(name.as_ptr(), null(), 0);
            }
        }
        result += &String::from_utf8_lossy(&console());
        // The address of a program from a demo is never the same.
        let mut rest = result.as_str();
        let mut clean = String::with_capacity(result.len());
        while let Some(at) = rest.find("(buffered: ") {
            let (before, after) = rest.split_at(at + 11);
            clean += before;
            rest = after.trim_start_matches(|c: char| c != ',');
        }
        clean + rest
    }
}

fn float(rng: &mut Rng) -> f32 {
    match rng.below(4) {
        0 => [0.0, -0.0, 1.0, 0.5, 90.0, -1.0][rng.below(6)],
        _ => (rng.signed() as f32 * 2000.0).trunc() / 16.0,
    }
}

fn vector(rng: &mut Rng) -> [f32; 3] {
    [(); 3].map(|()| float(rng))
}

fn chance(rng: &mut Rng, one_in: usize) -> bool {
    rng.below(one_in) == 0
}

/// A client in a game, with a program that has most functions.
fn client(rng: &mut Rng) -> Client {
    let [fields, globals] = sizes();
    let mut client = Client {
        setup: Setup {
            seed: rng.bits() as u32,
            patience: if chance(rng, 6) {
                rng.below(12) as c_int
            } else {
                0
            },
            quiet: false,
            loaded: !chance(rng, 12),
            loads: !chance(rng, 12),
            world: false,
            showscores: chance(rng, 2),
            onground: chance(rng, 2),
            inwater: chance(rng, 2),
            demoplayback: false,
            demorecording: false,
            players: !chance(rng, 5),
            functions: [(); 16].map(|()| {
                if chance(rng, 7) {
                    0
                } else {
                    1 + rng.below(99) as c_int
                }
            }),
            time: 100.0 + rng.below(4000) as f64 / 32.0 + 1e-9,
            realtime: 5000.0 + rng.signed(),
            playerentity: rng.below(8) as c_int,
            viewentity: rng.below(8) as c_int,
            realplayerentity: rng.below(5) as c_int,
            maxclients: 1 + rng.below(4) as c_int,
            gametype: rng.below(3) as c_int,
            islocalgame: rng.below(2) as c_int,
            intermission: rng.below(4) as c_int / 2,
            health: [100, 1, 0, -20][rng.below(4)],
            protocol: [DARKPLACES, DARKPLACES, NEHAHRA_MOVIE][rng.below(3)],
            key_dest: rng.below(3) as c_int,
            numentities: rng.below(8) as c_int,
            maxentities: if chance(rng, 6) {
                rng.below(8) as c_int
            } else {
                8
            },
            numtempentities: 0,
            usedemoprogs: rng.below(2) as c_int,
            lowres: rng.below(2) as c_int,
            conwidth: 640,
            conheight: 480 + rng.below(9) as c_int,
            deathscoreboard: rng.below(2) as c_int,
            noplayershadow: rng.below(3) as c_int / 2,
            fullbright: rng.below(4) as c_int / 3,
            width: 1920,
            height: 1080,
            progcrc: 0,
            progsize: 0,
            servermovesequence: rng.bits() as u32,
            sequence: rng.bits() as u32,
            buttons: rng.bits() as c_int,
            text_length: if chance(rng, 2) {
                rng.below(40) as c_int
            } else {
                0
            },
            missing: 0,
            recorded_size: 0,
            recorded_crc: 0,
            caught: null(),
            caught_size: 0,
            functionnames: null(),
            globals: null(),
            fields: null(),
            free: null(),
            message: null_mut(),
            message_size: 0,
        },
        globals: (0..globals).map(|_| float(rng)).collect(),
        fields: (0..fields * ENTITIES).map(|_| float(rng)).collect(),
        free: [(); ENTITIES].map(|()| chance(rng, 6)),
        message: Vec::new(),
        caught: None,
        names: c"CSQC_Init\nCSQC_UpdateView".to_owned(),
        files: Vec::new(),
        linked: false,
    };
    client.globals[1..40].fill_with(|| float(rng));
    let time = client.setup.time as f32;
    client.globals[40 + 3 * Global::Time as usize] = time;
    // No numbers of entities that don't exist.
    client.globals[40 + 3 * Global::Current as usize] =
        f32::from_bits([rng.below(ENTITIES), 0x1_0003][rng.below(8) / 7] as u32);

    for i in 0..ENTITIES {
        let mut set = |field: Field, values: &[f32]| {
            let place = i * fields + field as usize * 3;
            client.fields[place..place + values.len()].copy_from_slice(values);
        };
        for field in [Field::Think, Field::PreDraw, Field::CameraTransform] {
            let function = if chance(rng, 3) { 0 } else { 1 + rng.below(99) };
            set(field, &[f32::from_bits(function as u32)]);
        }
        let after = f32::from_bits(time.to_bits() + 1);
        let next = [0.0, time, after, time - 1.0, time + 1.0, -1.0];
        set(Field::NextThink, &[next[rng.below(6)]]);
        let models = [1.0, 2.0, 3.0, 4.0, -1.0, -2.0, -3.0, 0.0, 77.0];
        set(Field::ModelIndex, &[models[rng.below(9)]]);
        let mut bits = |count: usize| match rng.below(4) {
            0 => 0.0,
            1 => (1 << rng.below(count)) as f32,
            _ => (rng.bits() & rng.bits() & ((1 << count) - 1)) as f32,
        };
        set(Field::RenderFlags, &[bits(14)]);
        set(Field::Effects, &[bits(18)]);
        let alphas = [0.0, 1.0, 0.99, 0.25, -1.0, 2.0, -0.0];
        set(Field::Alpha, &[alphas[rng.below(7)]]);
        set(Field::Scale, &[[0.0, 1.0, 2.5, -1.0][rng.below(4)]]);
        let colors = [0.0, 1.0, 2.9, 4.0, 5.0, -1.0, 1040.0, 0.7];
        set(Field::ColorMap, &[colors[rng.below(8)]]);
        set(Field::ShaderTime, &[[0.0, 50.5][rng.below(2)]]);
        set(Field::Solid, &[[0.0, 1.0, 2.0, 3.0, 4.0][rng.below(5)]]);
        for field in [Field::ColorMod, Field::GlowMod] {
            if chance(rng, 2) {
                // Not set, or only one color is.
                let mut color = [0.0, 0.0, [0.0, -0.0][rng.below(2)]];
                color[rng.below(3)] = [0.0, 0.0, 2.0][rng.below(3)];
                set(field, &color);
            }
        }
    }
    client
}

fn text(rng: &mut Rng, length: usize) -> CString {
    let letters = b"abc XYZ\"%\x81;0123";
    let bytes: Vec<u8> = (0..rng.below(length + 1))
        .map(|_| letters[rng.below(letters.len())])
        .collect();
    CString::new(bytes).unwrap()
}

/// A line, which can have its end in this or a later part.
fn line(rng: &mut Rng) -> CString {
    let mut bytes = text(rng, 30).into_bytes();
    match rng.below(4) {
        0 | 1 => bytes.push(b'\n'),
        2 => bytes.push(b'\r'),
        _ => bytes.push(b'x'),
    }
    CString::new(bytes).unwrap()
}

/// The part of the server's message with the entities of the program.
fn entities(rng: &mut Rng) -> Vec<u8> {
    let mut bytes = Vec::new();
    for _ in 0..rng.below(8) {
        let number = [1 + rng.below(9), 1 + rng.below(9), 0x7fff][rng.below(12) / 5] as u16;
        let removed = u16::from(chance(rng, 3)) << 15;
        bytes.extend((number | removed).to_le_bytes());
    }
    bytes.extend([0, 0]);
    if chance(rng, 6) {
        bytes.truncate(rng.below(bytes.len()));
    }
    bytes
}

fn action(rng: &mut Rng, client: &mut Client) -> Action {
    let entity = rng.below(ENTITIES) as c_int;
    let numbers = |rng: &mut Rng| [rng.below(200) as c_int - 50, rng.bits() as c_int][rng.below(2)];
    match rng.below(30) {
        0 => Action::HideTraces,
        1 => Action::Damage(numbers(rng), numbers(rng), vector(rng)),
        2 => Action::NetworkTimes(rng.signed() * 1e4, rng.signed() * 1e4),
        3 => Action::Predraw(entity),
        4 | 5 => Action::Think(entity),
        6..=11 => Action::Draw(entity, entity != 0 && !chance(rng, 4)),
        12 => Action::Input(rng.below(4) as c_int, float(rng), float(rng)),
        13 | 14 => Action::View(rng.signed()),
        15 | 16 => Action::Hud(rng.signed()),
        17 => Action::Command(text(rng, 40)),
        18 => {
            client.message = rng.bytes(8);
            Action::Effect
        }
        19 => {
            let prefix = ["", "", "csqc", "csqc_progcrc ", "csq", "Csqc", "csqx"][rng.below(7)];
            let rest = text(rng, 20).into_string().unwrap_or_default();
            Action::ServerCommand(CString::new(format!("{prefix}{rest}")).unwrap())
        }
        20 | 21 => Action::Print(line(rng)),
        22 => Action::CenterPrint(text(rng, 40)),
        23 => Action::Intermission(numbers(rng)),
        24 => Action::Scores(numbers(rng)),
        25 => {
            let sound = [0, 1, 3, 4, 4095][rng.below(5)];
            Action::Sound(
                sound,
                numbers(rng),
                [(); 7].map(|()| float(rng)),
                numbers(rng),
            )
        }
        26 | 27 => {
            client.message = entities(rng);
            Action::ReadEntities
        }
        28 => match rng.below(3) {
            0 => Action::Stop,
            1 => Action::Viewer,
            // One that doesn't exist, too.
            _ => Action::SoundOrigin(SERVER + [entity, entity, entity, -1, 12][rng.below(5)]),
        },
        _ => {
            let mut numbers = [(); 16].map(|()| float(rng));
            if chance(rng, 2) {
                // Straight.
                let row = |x, y, z| [x, y, z, 7.0];
                let rows = [row(1.0, 0.0, 0.0), row(0.0, 0.0, -1.0), row(0.0, 1.0, 0.0)];
                numbers[..12].copy_from_slice(rows.as_flattened());
            }
            let missing = if chance(rng, 5) {
                rng.below(8) as u8
            } else {
                0
            };
            Action::Camera(entity, missing, numbers)
        }
    }
}

/// What the engine calls when a program of each version has more or fewer entities.
fn hooks() -> [Box<Program>; 2] {
    let mut rng = Rng(1);
    let mut client = client(&mut rng);
    start(&mut client, vec![1, 2, 3], true);
    client.setup.loads = true;
    client.setup.patience = 0;
    [(&C, true), (&RUST, false)].map(|(functions, is_c)| {
        // It is too large for the stack.
        let mut hooks = Box::<Program>::new_uninit();

        KEEP.set(hooks.as_mut_ptr());
        client.run(functions, is_c, null(), &[Action::Start]);
        KEEP.set(null_mut());
        // SAFETY: a program that was loaded was copied there.
        unsafe { hooks.assume_init() }
    })
}

/// Gives the client a program to start, which the server or a demo wants.
fn start(client: &mut Client, data: Vec<u8>, is_known: bool) {
    // SAFETY: the data has this length.
    let crc = unsafe { CRC_Block(data.as_ptr(), data.len()) };
    client.setup.progcrc = crc.into();
    client.setup.progsize = data.len() as c_int;
    if is_known {
        client.files.push((PROGRAM.to_owned(), data));
    }
}

/// How often one of the texts must be there, so that the tests are worth something.
fn expect(counts: &[(&str, usize)], outputs: &str) {
    for &(text, count) in counts {
        let found = outputs.matches(text).count();
        assert!(found >= count, "{text:?} only {found} times");
    }
}

#[test]
fn games_are_the_same() {
    let _guard = lock();
    let hooks = hooks();
    let mut outputs = String::new();
    for seed in 0..12_000 {
        let mut rng = Rng(seed);
        let mut client = client(&mut rng);
        let actions: Vec<_> = (0..1 + rng.below(4))
            .map(|_| action(&mut rng, &mut client))
            .collect();
        outputs += &client.compare(&actions, &hooks);
    }
    expect(
        &[
            ("abandoned", 300),
            ("CSQC_Predraw: NULL function", 100),
            ("CSQC_Think: NULL function", 100),
            ("QC function CSQC_InputEvent", 100),
            ("QC function CSQC_UpdateView", 100),
            ("QC function CSQC_DrawHud", 100),
            ("QC function CSQC_DrawScores", 100),
            ("QC function CSQC_ConsoleCommand", 100),
            ("QC function CSQC_Parse_TempEntity", 100),
            ("QC function CSQC_Parse_StuffCmd", 100),
            ("QC function CSQC_Parse_Print", 100),
            ("temporary ", 100),
            ("QC function CSQC_Parse_CenterPrint", 100),
            ("QC function CSQC_Event_Sound", 100),
            ("QC function CSQC_Ent_Spawn", 100),
            ("QC function CSQC_Ent_Update", 100),
            ("QC function CSQC_Ent_Remove", 50),
            ("QC function CSQC_Shutdown", 30),
            ("QC function e.camera_transform", 100),
            ("CSQC_ReadEntities: CSQC is not loaded", 30),
            ("bad entity", 50),
            ("allocate", 30),
            ("center: ", 20),
            ("scores\n", 30),
            ("update 100", 100),
        ],
        &outputs,
    );
}

#[test]
fn long_lines_are_the_same() {
    /// `MAX_INPUTLINE`: the space for a line, with its end.
    const SPACE: usize = 16384;
    let _guard = lock();
    let hooks = hooks();
    let mut outputs = String::new();
    for seed in 0..400 {
        let mut rng = Rng(seed + 200_000);
        let mut client = client(&mut rng);
        client.setup.functions[Known::ParsePrint as usize] = 9;
        let left = rng.below(30);
        client.setup.text_length = (SPACE - 1 - left) as c_int;
        let mut text = vec![b'y'; 1 + rng.below(30)];
        if chance(&mut rng, 2) {
            text.truncate(left);
            if let Some(last) = text.last_mut() {
                *last = b'\n';
            } else {
                text.push(b'z');
            }
        }
        let actions = [Action::Print(CString::new(text).unwrap())];
        outputs += &client.compare(&actions, &hooks);
    }
    expect(&[("QC function CSQC_Parse_Print", 100)], &outputs);
}

#[test]
fn entities_are_the_same() {
    let _guard = lock();
    let hooks = hooks();
    let mut outputs = String::new();
    for seed in 0..600 {
        let mut rng = Rng(seed + 50_000);
        let mut client = client(&mut rng);
        (client.setup.world, client.linked) = (true, chance(&mut rng, 2));
        client.setup.loaded = true;
        let actions: Vec<_> = (0..1 + rng.below(4))
            .map(|_| Action::Hook(rng.below(6) as c_int, rng.below(ENTITIES) as c_int))
            .collect();
        outputs += &client.compare(&actions, &hooks);
    }
    expect(
        &[
            ("touch     :", 100),
            ("no bones for", 100),
            ("space for", 100),
            ("world ", 1000),
        ],
        &outputs,
    );
}

#[test]
fn programs_start_the_same() {
    let _guard = lock();
    let hooks = hooks();
    let mut outputs = String::new();
    for seed in 0..1500 {
        let mut rng = Rng(seed + 100_000);
        let mut client = client(&mut rng);
        let size = [0, 1, 300, 5000, 65528, 65529, 65530, 200_000][rng.below(8)];
        let mut data = rng.bytes(size);
        let has_no_sum = chance(&mut rng, 8);
        if has_no_sum {
            // With its own checksum at the end, the checksum of data is 0.
            // SAFETY: the data has this length.
            let crc = unsafe { CRC_Block(data.as_ptr(), data.len()) };
            data.extend(crc.to_be_bytes());
        }
        client.setup.demoplayback = chance(&mut rng, 3);
        client.setup.demorecording = chance(&mut rng, 3);
        start(&mut client, data.clone(), !chance(&mut rng, 4));
        let (size, crc) = (client.setup.progsize, client.setup.progcrc);
        assert!(!has_no_sum || crc == 0);
        let mut other = data.clone();
        if chance(&mut rng, 3) {
            // Another version, sometimes with another size.
            match other.first_mut() {
                Some(byte) if chance(&mut rng, 2) => *byte ^= 1,
                _ => other.push(1),
            }
        }
        if chance(&mut rng, 4) {
            let name = CString::new(format!("dlcache/game.dat.{size}.{crc}")).unwrap();
            client.files.push((name, other));
        } else if chance(&mut rng, 3) {
            client.caught = Some(other);
        }
        match rng.below(10) {
            0 => client.setup.progcrc = -1,
            1 => client.setup.progcrc ^= 1,
            2 => client.setup.progsize += 1,
            _ => {}
        }
        if chance(&mut rng, 2) {
            client.setup.recorded_size = size + c_int::from(chance(&mut rng, 4));
            client.setup.recorded_crc = crc ^ c_int::from(chance(&mut rng, 3));
        }
        if chance(&mut rng, 2) {
            client
                .files
                .push((c"recorded.dem".to_owned(), b"3\nold data".to_vec()));
        }
        if chance(&mut rng, 3) {
            client.setup.missing = 1 << rng.below(3);
        }
        client.names = [c"CSQC_Init", c"CSQC_UpdateView", c"a\nCSQC_DrawHud", c""]
            [[0, 1, 1, 1, 2, 2, 3][rng.below(7)]]
        .to_owned();
        let mut actions = vec![Action::Start];
        if chance(&mut rng, 3) {
            actions.extend([Action::Viewer, Action::Stop]);
        }
        outputs += &client.compare(&actions, &hooks);
    }
    expect(
        &[
            ("debug: Using buffered", 50),
            ("Not using buffered", 100),
            ("function found in", 50),
            ("requires CSQC, but", 50),
            ("is not the same version as the demo", 30),
            ("is not the same version as the server", 30),
            ("failed to load", 30),
            ("QC function CSQC_Init is missing", 100),
            ("text DarkPlaces Storm", 100),
            ("create recorded.dem wb", 200),
        ],
        &outputs,
    );
}

#[test]
fn downloads_are_the_same() {
    let _guard = lock();
    let mut rng = Rng(7);
    let mut data = rng.bytes(3000);
    let mut parts = 0;
    for _ in 0..4000 {
        let capacity = [8, 20, 57, 400, 1400][rng.below(5)];
        let size = match rng.below(3) {
            0 => (capacity as usize - 7) * rng.below(4),
            _ => rng.below(data.len()),
        }
        .min(data.len());
        let number = [
            rng.below(size / (capacity as usize - 7) + 4) as c_int,
            0,
            -1,
        ][rng.below(20) / 9 % 3];
        let protocol = [DARKPLACES, DARKPLACES, QUAKEWORLD][rng.below(9) / 4];
        let name = [c"csprogs.dat".to_owned(), text(&mut rng, 60)][rng.below(2)].clone();
        let name = if chance(&mut rng, 20) {
            CString::new(vec![b'n'; 1100]).unwrap()
        } else {
            name
        };
        let crc = rng.bits() as u16;
        let may_overflow = chance(&mut rng, 2);
        let [c, rust] = [&C, &RUST].map(|functions| {
            let mut bytes = vec![7; capacity as usize];
            let mut message = MaybeUninit::<Message>::zeroed();
            let mut state = [0; 5];
            // SAFETY: the message uses `bytes`, and all else is valid.
            unsafe {
                oracle_message(
                    message.as_mut_ptr(),
                    bytes.as_mut_ptr(),
                    capacity,
                    may_overflow,
                );
                DOWNLOAD = Some(Download {
                    make: functions.MakeDownloadPacket,
                    name: name.as_ptr(),
                    data: data.as_mut_ptr(),
                    size,
                    crc: crc.into(),
                    number,
                    message: message.as_mut_ptr(),
                    protocol,
                    result: false,
                });
                let failed = oracle_catch_call(make);
                oracle_message_state(message.as_ptr(), &mut state);
                let result = (*addr_of!(DOWNLOAD))
                    .as_ref()
                    .map(|download| download.result);
                (failed, result, state, bytes, console())
            }
        });
        assert_eq!(c, rust, "{size} {capacity} {number} {protocol} {name:?}");
        parts += usize::from(c.1 == Some(true));
    }
    assert!(parts > 1000);
}

/// A call of `MakeDownloadPacket`.
struct Download {
    make: unsafe extern "C" fn(
        *const std::ffi::c_char,
        *mut u8,
        usize,
        c_int,
        c_int,
        *mut Message,
        c_int,
    ) -> bool,
    name: *const std::ffi::c_char,
    data: *mut u8,
    size: usize,
    crc: c_int,
    number: c_int,
    message: *mut Message,
    protocol: c_int,
    result: bool,
}

static mut DOWNLOAD: Option<Download> = None;

extern "C" fn make() {
    // SAFETY: the holder of the lock has set it.
    unsafe {
        let download = &raw mut DOWNLOAD;
        if let Some(d) = &mut *download {
            d.result = (d.make)(
                d.name, d.data, d.size, d.crc, d.number, d.message, d.protocol,
            );
        }
    }
}
