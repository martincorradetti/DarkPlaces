//! QuakeC programs that a test makes up, and what loads them.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::{null, null_mut};

use dp_ffi::program::Program;
use dp_ffi::prvm_edict::*;

use crate::Rng;
use crate::prvm_edict_loader::*;
use crate::prvm_edict_strings::{Host_Error, oracle_catch_call};

/// `ev_void`, `ev_string` and so on.
pub const STRING: u32 = 1;
#[allow(missing_docs)]
pub const FLOAT: u32 = 2;
#[allow(missing_docs)]
pub const VECTOR: u32 = 3;
#[allow(missing_docs)]
pub const ENTITY: u32 = 4;
#[allow(missing_docs)]
pub const FUNCTION: u32 = 6;
/// The variable is saved with the game.
pub const SAVED: u32 = 1 << 15;

/// The formats: that of all compilers, and those of FTEQCC with numbers of 16 and 32 bits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Format {
    Usual,
    Short,
    Long,
}

/// What is in a file with a program.
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct Script {
    pub format: Format,
    /// The numbers at the start of the file that come first and last.
    pub version: i32,
    pub compiler: u32,
    /// Those for parts that aren't supported.
    pub extras: [i32; 7],
    pub checksum: i32,
    /// The instruction and what it works on.
    pub statements: Vec<[i32; 4]>,
    /// Type, place and name.
    pub globals: Vec<(u32, u32, i32)>,
    pub fields: Vec<(u32, u32, i32)>,
    /// First statement, first local variable, how many, a number for the engine, name, file, and
    /// how many arguments.
    pub functions: Vec<([i32; 7], [u8; 8])>,
    pub strings: Vec<u8>,
    pub values: Vec<i32>,
    pub entity_size: i32,
    /// Counts that are different from what is in the file, by their place.
    pub counts: Vec<(usize, i32)>,
}

impl Script {
    /// A program that only ends.
    pub fn new(format: Format) -> Self {
        Self {
            format,
            version: if format == Format::Usual { 6 } else { 7 },
            compiler: match format {
                Format::Usual => 0,
                Format::Short => 0x021B_1461,
                Format::Long => 0x6516_7402,
            },
            extras: [0; 7],
            checksum: 5927,
            statements: vec![[0; 4]],
            globals: Vec::new(),
            fields: Vec::new(),
            functions: vec![([0; 7], [0; 8])],
            strings: vec![0],
            values: vec![0; 40],
            entity_size: 4,
            counts: Vec::new(),
        }
    }

    /// Adds a text and returns its number.
    pub fn text(&mut self, text: &str) -> i32 {
        let number = self.strings.len() as i32;
        self.strings.extend(text.bytes());
        self.strings.push(0);
        number
    }

    /// Adds a global variable with these values. Returns its place.
    pub fn global(&mut self, kind: u32, name: &str, values: &[i32]) -> usize {
        let (name, place) = (self.text(name), self.values.len());
        self.globals.push((kind, place as u32, name));
        self.values.extend(values);
        place
    }

    /// Adds a field.
    pub fn field(&mut self, kind: u32, name: &str) {
        let name = self.text(name);
        self.fields.push((kind, self.entity_size as u32, name));
        self.entity_size += if kind == VECTOR { 3 } else { 1 };
    }

    /// Adds a function that begins with this statement.
    pub fn function(&mut self, statement: i32, name: &str) -> usize {
        let name = self.text(name);
        self.functions
            .push(([statement, 28, 0, 7, name, 0, 0], [0; 8]));
        self.functions.len() - 1
    }

    /// The file. The parts have a random order and distance if there is something random.
    pub fn file(&self, rng: Option<&mut Rng>) -> Vec<u8> {
        let is_long = self.format == Format::Long;
        let words = |x: &[i32]| x.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let halves =
            |x: &[i32]| (x.iter().flat_map(|&x| (x as u16).to_le_bytes())).collect::<Vec<u8>>();
        let define = |list: &[(u32, u32, i32)]| {
            let one = |&(kind, place, name): &(u32, u32, i32)| {
                let numbers = [kind as i32, place as i32];
                let start = if is_long {
                    words(&numbers)
                } else {
                    halves(&numbers)
                };
                [start, words(&[name])].concat()
            };
            list.iter().flat_map(one).collect::<Vec<_>>()
        };
        let statement = |x: &[i32; 4]| if is_long { words(x) } else { halves(x) };
        let function = |x: &([i32; 7], [u8; 8])| [words(&x.0), x.1.to_vec()].concat();
        let parts = [
            (
                self.statements.len(),
                self.statements.iter().flat_map(statement).collect(),
            ),
            (self.globals.len(), define(&self.globals)),
            (self.fields.len(), define(&self.fields)),
            (
                self.functions.len(),
                self.functions.iter().flat_map(function).collect(),
            ),
            (self.strings.len(), self.strings.clone()),
            (self.values.len(), words(&self.values)),
        ];

        let size = if self.format == Format::Usual { 60 } else { 92 };
        let mut header = vec![0; 23];
        header[0] = self.version;
        header[1] = self.checksum;
        header[14] = self.entity_size;
        header[15..22].copy_from_slice(&self.extras);
        header[22] = self.compiler as i32;
        let mut order = [0, 1, 2, 3, 4, 5];
        let mut gaps = [0; 6];
        if let Some(rng) = rng {
            for i in 0..5 {
                order.swap(i, i + rng.below(6 - i));
            }
            gaps = gaps.map(|_: usize| rng.below(3) * 4);
        }
        let mut body: Vec<u8> = Vec::new();
        for (part, gap) in order.into_iter().zip(gaps) {
            body.resize(body.len().next_multiple_of(4) + gap, 0xAA);
            header[2 + part * 2] = (size + body.len()) as i32;
            header[3 + part * 2] = parts[part].0 as i32;
            body.extend(&parts[part].1);
        }
        for &(place, number) in &self.counts {
            header[place] = number;
        }
        let mut file = words(&header);
        file.truncate(size);
        file.extend(body);
        file
    }

    /// The file with the lines of the statements.
    pub fn lines(&self, columns: bool, more: usize) -> Vec<u8> {
        let count = self.statements.len() as i32;
        let counts = [&self.globals.len(), &self.values.len(), &self.fields.len()];
        let mut numbers = vec![i32::from_le_bytes(*b"LNOF"), 1];
        numbers.extend(counts.map(|&x| x as i32));
        numbers.push(count);
        numbers.extend((0..count).map(|x| x * 2 + 10));
        if columns {
            numbers.extend((0..count).map(|x| x % 7 + 1));
        }
        numbers.extend((0..more).map(|x| x as i32 + 1000));
        numbers.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
}

/// Instructions by how many global variables they use, and where: all three, the first two, or
/// the first and the last.
const THREE: [std::ops::RangeInclusive<i32>; 16] = [
    1..=30,
    37..=42,
    62..=65,
    116..=123,
    126..=127,
    130..=135,
    138..=139,
    141..=151,
    153..=174,
    179..=181,
    183..=196,
    197..=203,
    205..=210,
    211..=211,
    216..=216,
    225..=228,
];

/// A statement at this place in a program with so many of them, and so many global variables.
/// Sometimes an operand isn't used, and very seldom the instruction isn't known.
pub fn random_statement(rng: &mut Rng, place: usize, count: usize, globals: usize) -> [i32; 4] {
    let [a, b, c] = [0; 3].map(|_| rng.below(globals) as i32);
    let target = |rng: &mut Rng| rng.below(count) as i32 - place as i32;
    let odd = |rng: &mut Rng, x: i32| if rng.below(20) == 0 { x } else { 0 };
    match rng.below(200) {
        0..70 => {
            let range = &THREE[rng.below(16)];
            let deprecated = [11, 12, 14];
            let range = if deprecated.iter().any(|&i| THREE[i] == *range) && rng.below(20) != 0 {
                &THREE[0]
            } else {
                range
            };
            let size = range.end() - range.start() + 1;
            [range.start() + rng.below(size as usize) as i32, a, b, c]
        }
        70..95 => [44 + rng.below(5) as i32, a, odd(rng, b), c],
        95..120 => {
            let operations = [31, 32, 33, 34, 35, 36, 60, 113, 152];
            [operations[rng.below(9)], a, b, odd(rng, c)]
        }
        120..160 => {
            let operations = [0, 43, 51, 52, 53, 54, 55, 56, 57, 58, 59, 51];
            [operations[rng.below(12)], a, odd(rng, b), odd(rng, c)]
        }
        160..180 => [49 + rng.below(2) as i32, a, target(rng), odd(rng, c)],
        180..198 => [61, target(rng), odd(rng, b), odd(rng, c)],
        _ => {
            let operations = [
                66, 90, 112, 114, 124, 136, 175, 182, 204, 217, 229, 300, 30000,
            ];
            [operations[rng.below(13)], a, b, c]
        }
    }
}

/// C (0) or Rust (1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(missing_docs)]
pub enum Version {
    C,
    Rust,
}

/// What else a program is loaded with.
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct Options {
    /// Which program: of the server, the client or the menu.
    pub number: usize,
    pub name: CString,
    /// Variables that the engine needs.
    pub fields: Vec<(c_int, CString)>,
    pub globals: Vec<(c_int, CString)>,
    /// How many entities there are, can be at first, and can ever be, and how many are always in
    /// use.
    pub entities: [c_int; 4],
    pub private_size: c_int,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            number: 0,
            name: c"progs.dat".into(),
            fields: Vec::new(),
            globals: Vec::new(),
            entities: [1, 10, 1000, 4],
            private_size: 64,
        }
    }
}

/// Calls something that may leave with an error. Returns whether it did.
///
/// # Safety
///
/// `run` can't have anything with a destructor when it leaves, and only one thread does this.
pub unsafe fn attempt(mut run: impl FnMut()) -> bool {
    static mut RUN: *mut c_void = null_mut();
    unsafe extern "C" fn call<F: FnMut()>() {
        // SAFETY: the function below has set it.
        unsafe { (*RUN.cast::<F>())() };
    }
    fn typed<F: FnMut()>(_: &F) -> unsafe extern "C" fn() {
        call::<F>
    }
    let function = typed(&run);
    // SAFETY: the caller guarantees this.
    unsafe {
        RUN = (&raw mut run).cast();
        oracle_catch_call(function)
    }
}

impl Version {
    /// One of the programs.
    pub fn program(self, number: usize) -> *mut Program {
        match self {
            Self::C => (&raw mut c_prvm_prog_list)
                .cast::<Program>()
                .wrapping_add(number),
            Self::Rust => {
                let list = (&raw const prvm_prog_list).cast_mut().cast::<Program>();
                list.wrapping_add(number)
            }
        }
    }

    /// Prepares a program and loads it. Returns whether it failed.
    ///
    /// # Safety
    ///
    /// Only one thread uses the programs, and the program is empty.
    pub unsafe fn load(self, options: &Options, data: Option<&[u8]>) -> bool {
        let lists = [&options.fields, &options.globals].map(|list| {
            let required = |(kind, name): &(c_int, CString)| Required {
                kind: *kind,
                name: name.as_ptr(),
            };
            list.iter().map(required).collect::<Vec<_>>()
        });
        let program = self.program(options.number);
        let mut data = data.map(<[u8]>::to_vec);
        let size = data.as_ref().map_or(0, Vec::len) as i64;
        let data = data.as_mut().map_or(null_mut(), |x| x.as_mut_ptr());
        let (init, load) = match self {
            Self::C => (
                c_PRVM_Prog_Init as unsafe extern "C" fn(_, _),
                c_PRVM_Prog_Load as LoadFunction,
            ),
            Self::Rust => (
                PRVM_Prog_Init as unsafe extern "C" fn(_, _),
                PRVM_Prog_Load as LoadFunction,
            ),
        };
        // SAFETY: the caller guarantees this, and the lists have these lengths.
        unsafe {
            init(program, oracle_loader_console(self as c_int));
            let p = &mut *program;
            p.name = [c"server", c"client", c"menu"][options.number].as_ptr();
            p.pool = oracle_loader_pool(self as c_int);
            p.error = Host_Error;
            p.start = Some(oracle_program_event);
            p.stop = Some(oracle_program_event);
            p.before_growth = Some(oracle_program_event);
            p.after_growth = Some(oracle_program_event);
            [
                p.entity_count,
                p.max_entities,
                p.entity_limit,
                p.reserved_entities,
            ] = options.entities;
            p.entity_private_size = options.private_size;
            let (fields, globals) = (&lists[0], &lists[1]);
            attempt(|| {
                load(
                    program,
                    options.name.as_ptr(),
                    data,
                    size,
                    oracle_check_program,
                    fields.len() as c_int,
                    if fields.is_empty() {
                        null()
                    } else {
                        fields.as_ptr()
                    },
                    globals.len() as c_int,
                    if globals.is_empty() {
                        null()
                    } else {
                        globals.as_ptr()
                    },
                );
            })
        }
    }

    /// Forgets the program.
    ///
    /// # Safety
    ///
    /// Only one thread uses the programs.
    pub unsafe fn reset(self, program: *mut Program) -> bool {
        // SAFETY: the caller guarantees this.
        unsafe {
            attempt(|| match self {
                Self::C => c_PRVM_Prog_Reset(program),
                Self::Rust => PRVM_Prog_Reset(program),
            })
        }
    }

    /// Searches for texts that aren't used, for one frame.
    ///
    /// # Safety
    ///
    /// The program must be loaded, and only one thread uses it.
    pub unsafe fn clean(self, program: *mut Program) {
        // SAFETY: the caller guarantees this.
        unsafe {
            match self {
                Self::C => c_PRVM_GarbageCollection(program),
                Self::Rust => PRVM_GarbageCollection(program),
            }
        }
    }
}

/// `PRVM_Prog_Load`
pub type LoadFunction = unsafe extern "C" fn(
    *mut Program,
    *const c_char,
    *mut u8,
    i64,
    Check,
    c_int,
    *const Required,
    c_int,
    *const Required,
);

/// Changes the settings of both versions.
///
/// # Safety
///
/// Only one thread uses the programs.
pub unsafe fn set(name: &str, value: &'static CStr) {
    let number = value.to_str().unwrap().parse::<f32>().unwrap_or(0.0);
    macro_rules! settings {
        ($($name:ident $c:ident)*) => {
            match name {
                $(stringify!($name) => [&raw mut $c, (&raw const $name).cast_mut().cast()],)*
                _ => panic!("{name}"),
            }
        };
    }
    let both = settings! {
        prvm_language c_prvm_language
        prvm_leaktest c_prvm_leaktest
        prvm_leaktest_follow_targetname c_prvm_leaktest_follow_targetname
        prvm_leaktest_ignore_classnames c_prvm_leaktest_ignore_classnames
        prvm_garbagecollection_enable c_prvm_garbagecollection_enable
        prvm_garbagecollection_notify c_prvm_garbagecollection_notify
        prvm_garbagecollection_scan_limit c_prvm_garbagecollection_scan_limit
        prvm_garbagecollection_strings c_prvm_garbagecollection_strings
    };
    for setting in both {
        // SAFETY: the caller guarantees this.
        unsafe {
            (*setting).string = value.as_ptr();
            (*setting).integer = number as c_int;
            (*setting).value = number;
        }
    }
}

/// `CF_CLIENT` and `CF_SERVER`.
pub const BOTH: c_uint = 3;
/// `CF_PRIVATE`
pub const PRIVATE: c_uint = 1 << 11;
