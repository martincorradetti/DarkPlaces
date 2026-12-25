//! `progs.dat` and other files with a program.
//!
//! Nothing here allocates memory.

#![allow(missing_docs, reason = "named like in pr_comp.h, or simple")]

/// `ev_void`, `ev_string` and so on: the types of variables.
pub mod kind {
    pub const VOID: u32 = 0;
    pub const STRING: u32 = 1;
    pub const FLOAT: u32 = 2;
    pub const VECTOR: u32 = 3;
    pub const ENTITY: u32 = 4;
    /// The last one that the engine knows.
    pub const LAST: u32 = 7;
    /// `DEF_SAVEGLOBAL`: this bit says that a global variable is saved with the game.
    pub const SAVED: u32 = 1 << 15;
}

/// `OP_...`: instructions that the engine treats in their own way when it loads a program.
pub mod instruction {
    pub const DONE: i32 = 0;
    pub const RETURN: i32 = 43;
    pub const IF: i32 = 49;
    pub const IFNOT: i32 = 50;
    pub const CALL0: i32 = 51;
    pub const GOTO: i32 = 61;
    pub const BOUNDCHECK: i32 = 211;
}

/// The versions of the format. The second is that of the compiler FTEQCC.
pub const VERSION: i32 = 6;
pub const EXTENDED: i32 = 7;

/// `dprograms_t`: how many numbers the header has, and that of the second version.
const HEADER: usize = 15;
const EXTENDED_HEADER: usize = 23;

/// How numbers in statements and definitions are saved.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Width {
    Short,
    Long,
}

/// A file with a program.
#[derive(Clone, Copy, Debug)]
pub struct File<'a>(&'a [u8]);

/// What a file has. The counts fit the sizes, so they aren't negative.
#[derive(Clone, Copy, Debug)]
pub struct Sections<'a> {
    width: Width,
    statements: &'a [u8],
    globals: &'a [u8],
    fields: &'a [u8],
    functions: &'a [u8],
    /// All texts, each with a zero after it.
    pub strings: &'a [u8],
    values: &'a [u8],
    /// How many numbers an entity has.
    pub entity_size: i32,
}

/// Which part of a file isn't in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Missing {
    Strings,
    Other,
}

/// `mdef_t`: the name of a variable or field, and where it is.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Definition {
    /// See [`kind`].
    pub kind: u32,
    pub place: u32,
    pub name: i32,
}

/// A function as a file has it. A negative statement stands for a function of the engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Function {
    pub first_statement: i32,
    pub first_local: i32,
    pub locals: i32,
    pub name: i32,
    pub file: i32,
    pub parameter_count: i32,
    pub parameter_sizes: [u8; 8],
}

/// An instruction and what it works on. After [`check`](Self::check), unused operands are -1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Statement {
    pub operation: i32,
    pub operands: [i32; 3],
}

/// Why a statement is wrong.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Invalid {
    Branch,
    Goto,
    /// A global variable that doesn't exist, in an instruction with three of them.
    Global,
    /// The same in other instructions.
    GlobalOfFewer,
}

/// Something in a statement that isn't as it should be, but that doesn't matter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Oddity {
    /// The instruction isn't known. It stops the program when it gets there.
    Unknown,
    /// The rest have operands that they don't use.
    Binary,
    Unary,
    Call,
}

fn word(bytes: &[u8], place: usize) -> i32 {
    let start = place * 4;
    let bytes = bytes.get(start..start + 4);
    bytes.map_or(0, |x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn short(bytes: &[u8], place: usize) -> u16 {
    u16::from_le_bytes([bytes[place * 2], bytes[place * 2 + 1]])
}

impl<'a> File<'a> {
    /// Takes the contents of a file, if there is a header.
    pub fn new(contents: &'a [u8]) -> Option<Self> {
        (contents.len() >= HEADER * 4).then_some(Self(contents))
    }

    /// [`VERSION`] and [`EXTENDED`] can be used.
    pub fn version(&self) -> i32 {
        word(self.0, 0)
    }

    /// The checksum of the names that the program shares with the engine.
    pub fn checksum(&self) -> i32 {
        word(self.0, 1)
    }

    /// How the numbers of an extended file are saved. `None` if it is for another engine.
    pub fn width(&self) -> Option<Width> {
        const COMPILER: u32 = u32::from_le_bytes(*b"1FTE");
        const SHORT: u32 = COMPILER ^ u32::from_le_bytes(*b"PROG");
        const LONG: u32 = COMPILER ^ u32::from_le_bytes(*b"32B ");
        match word(self.0, EXTENDED_HEADER - 1) as u32 {
            SHORT => Some(Width::Short),
            LONG => Some(Width::Long),
            _ => None,
        }
    }

    /// Whether an extended file has something that the engine can't use: functions of other
    /// files, descriptions of types, or compressed parts.
    pub fn is_unsupported(&self) -> bool {
        [18, 20, 21].iter().any(|&place| word(self.0, place) != 0)
    }

    /// The counts as they are in the header: statements, global variables and fields with a
    /// name, functions, bytes of texts, values of global variables, and those of an entity.
    pub fn counts(&self) -> [i32; 7] {
        [3, 5, 7, 9, 11, 13, 14].map(|place| word(self.0, place))
    }

    /// The parts of the file.
    pub fn sections(&self, width: Width) -> Result<Sections<'a>, Missing> {
        let find = |place: usize, size: usize| {
            let count = usize::try_from(word(self.0, place + 1)).ok()?;
            let start = word(self.0, place) as u32 as usize;
            let size = count.checked_mul(size)?;
            if size == 0 {
                return Some(&self.0[..0]);
            }
            self.0.get(start..)?.get(..size)
        };
        let strings = find(10, 1).ok_or(Missing::Strings)?;
        let (statement, definition) = match width {
            Width::Short => (8, 8),
            Width::Long => (16, 12),
        };
        let rest = || {
            let entity_size = word(self.0, HEADER - 1);
            Some(Sections {
                width,
                statements: find(2, statement)?,
                globals: find(4, definition)?,
                fields: find(6, definition)?,
                functions: find(8, 36)?,
                strings,
                values: find(12, 4)?,
                entity_size: (entity_size >= 0).then_some(entity_size)?,
            })
        };
        rest().ok_or(Missing::Other)
    }
}

impl<'a> Sections<'a> {
    /// The names of global variables.
    pub fn globals(&self) -> impl Iterator<Item = Definition> + 'a {
        definitions(self.globals, self.width)
    }

    /// The names of fields.
    pub fn fields(&self) -> impl Iterator<Item = Definition> + 'a {
        definitions(self.fields, self.width)
    }

    /// The functions.
    pub fn functions(&self) -> impl Iterator<Item = Function> + 'a {
        self.functions.chunks_exact(36).map(|bytes| Function {
            first_statement: word(bytes, 0),
            first_local: word(bytes, 1),
            locals: word(bytes, 2),
            // The fourth is only for the engine.
            name: word(bytes, 4),
            file: word(bytes, 5),
            parameter_count: word(bytes, 6),
            parameter_sizes: core::array::from_fn(|i| bytes[28 + i]),
        })
    }

    /// The bits of the global variables.
    pub fn values(&self) -> impl Iterator<Item = i32> + 'a {
        self.values.chunks_exact(4).map(|bytes| word(bytes, 0))
    }

    /// The statements as they are in the file.
    pub fn statements(&self) -> impl Iterator<Item = Statement> + 'a {
        let width = self.width;
        let size = match width {
            Width::Short => 8,
            Width::Long => 16,
        };
        (self.statements.chunks_exact(size)).map(move |bytes| match width {
            Width::Short => Statement {
                operation: i32::from(short(bytes, 0) as i16),
                operands: [1, 2, 3].map(|place| i32::from(short(bytes, place))),
            },
            Width::Long => Statement {
                operation: word(bytes, 0),
                operands: [1, 2, 3].map(|place| word(bytes, place)),
            },
        })
    }
}

fn definitions(bytes: &[u8], width: Width) -> impl Iterator<Item = Definition> + '_ {
    let size = match width {
        Width::Short => 8,
        Width::Long => 12,
    };
    bytes.chunks_exact(size).map(move |bytes| match width {
        Width::Short => Definition {
            kind: short(bytes, 0).into(),
            place: short(bytes, 1).into(),
            name: word(bytes, 1),
        },
        Width::Long => Definition {
            kind: word(bytes, 0) as u32,
            place: word(bytes, 1) as u32,
            name: word(bytes, 2),
        },
    })
}

/// How many numbers a variable of this type has.
pub fn size(kind: u32) -> usize {
    if kind & !kind::SAVED == kind::VECTOR {
        3
    } else {
        1
    }
}

impl Definition {
    /// The type without the bit for saved games.
    pub fn plain_kind(&self) -> u32 {
        self.kind & !kind::SAVED
    }

    /// The same definition, or one without a name and type if it doesn't fit into `count`
    /// numbers. If the engine doesn't know the type, the result only has a name.
    pub fn fitting(mut self, count: usize) -> Self {
        if self.place as usize + size(self.kind) > count {
            return Self::default();
        }
        if self.plain_kind() > kind::LAST {
            self.kind &= kind::SAVED;
        }
        self
    }
}

impl Statement {
    /// Checks the statement at `place` in a program with this many statements and values of
    /// global variables.
    pub fn check(
        self,
        place: i32,
        statements: i32,
        globals: i32,
    ) -> Result<(Self, Option<Oddity>), Invalid> {
        let Self {
            operation,
            operands: [a, b, c],
        } = self;
        let is_global = |x: i32| (0..globals).contains(&x);
        // Only 16 bits of the distance count, also if there are more.
        let is_target = |distance: i32| (0..statements).contains(&(place + distance));
        let (operands, is_valid, error, oddity) = match operation {
            instruction::IF | instruction::IFNOT => {
                let b = i32::from(b as i16);
                let is_valid = is_global(a) && is_target(b);
                let oddity = (c != 0).then_some(Oddity::Binary);
                ([a, b, -1], is_valid, Invalid::Branch, oddity)
            }
            instruction::GOTO => {
                let a = i32::from(a as i16);
                let oddity = (b != 0 || c != 0).then_some(Oddity::Unary);
                ([a, -1, -1], is_target(a), Invalid::Goto, oddity)
            }
            // They read two and write the third.
            1..=30
            | 37..=42
            | 62..=65
            | 116..=123
            | 126..=127
            | 130..=135
            | 138..=139
            | 141..=151
            | 153..=174
            | 179..=181
            | 183..=203
            | 205..=211
            | 216
            | 225..=228 => {
                let is_valid = is_global(a) && is_global(b) && is_global(c);
                ([a, b, c], is_valid, Invalid::Global, None)
            }
            // They read one and write another.
            44..=48 => {
                let is_valid = is_global(a) && is_global(c);
                let oddity = (b != 0).then_some(Oddity::Binary);
                ([a, -1, c], is_valid, Invalid::GlobalOfFewer, oddity)
            }
            // The same, with other operands.
            31..=36 | 60 | 113 | 152 => {
                let is_valid = is_global(a) && is_global(b);
                let oddity = (c != 0).then_some(Oddity::Binary);
                ([a, b, -1], is_valid, Invalid::GlobalOfFewer, oddity)
            }
            instruction::DONE | instruction::RETURN | 51..=59 => {
                let oddity = (b != 0 || c != 0).then_some(Oddity::Call);
                ([a, -1, -1], is_global(a), Invalid::GlobalOfFewer, oddity)
            }
            // This one stops the program when it gets there, and prints the number.
            _ => {
                let statement = Self {
                    operation: instruction::BOUNDCHECK,
                    operands: [0, operation, operation],
                };
                return Ok((statement, Some(Oddity::Unknown)));
            }
        };
        if !is_valid {
            return Err(error);
        }
        let statement = Self {
            operation,
            operands,
        };
        Ok((statement, oddity))
    }

    /// Whether the instruction is one of those for arrays that compilers hardly ever use in the
    /// right way.
    pub fn is_deprecated(&self) -> bool {
        matches!(self.operation, 197..=203 | 205..=210 | 216)
    }

    /// Whether nothing after this statement is run, unless something else goes there.
    pub fn ends(&self) -> bool {
        matches!(
            self.operation,
            instruction::RETURN | instruction::GOTO | instruction::DONE
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(numbers: &[i32]) -> Vec<u8> {
        numbers.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    /// A file where the parts are in the order of the header, with one of each.
    fn file(width: Width) -> Vec<u8> {
        let short = |x: [u16; 2]| i32::from(x[0]) | i32::from(x[1]) << 16;
        let (statement, definition) = match width {
            Width::Short => (vec![short([51, 7]), short([0, 0xFFFF])], 8),
            Width::Long => (vec![51, 7, 0, -1], 12),
        };
        let define = |[kind, place, name]: [u16; 3]| match width {
            Width::Short => vec![short([kind, place]), name.into()],
            Width::Long => vec![kind.into(), place.into(), name.into()],
        };
        let global = define([0x8003, 28, 2]);
        let field = define([4, 65535, 3]);
        let function = [0, 28, 3, 99, 4, 5, 2, 0x0403_0201, 0x0807_0605];
        let mut parts = Vec::new();
        for part in [&statement, &global, &field, &function[..], &[0x0061_6200]] {
            parts.push(bytes(part));
        }
        parts.push(bytes(&[1, 0x3F80_0000, -5]));
        let mut offset = EXTENDED_HEADER * 4;
        let mut header = vec![7, 1234];
        for (part, size) in parts.iter().zip([0, definition, definition, 36, 1, 4]) {
            let count = part.len().checked_div(size).unwrap_or(1);
            header.extend([offset as i32, count as i32]);
            offset += part.len();
        }
        header.push(100);
        header.resize(EXTENDED_HEADER, 0);
        [bytes(&header), parts.concat()].concat()
    }

    #[test]
    fn all_parts() {
        for width in [Width::Short, Width::Long] {
            let data = file(width);
            let file = File::new(&data).unwrap();
            assert_eq!((file.version(), file.checksum()), (EXTENDED, 1234));
            assert_eq!(file.counts(), [1, 1, 1, 1, 4, 3, 100]);
            let sections = file.sections(width).unwrap();
            assert_eq!(sections.strings, b"\0ba\0");
            assert_eq!(sections.entity_size, 100);
            assert!(sections.values().eq([1, 0x3F80_0000, -5]));
            let definition = |kind, place, name| Definition { kind, place, name };
            assert!(sections.globals().eq([definition(0x8003, 28, 2)]));
            assert!(sections.fields().eq([definition(4, 65535, 3)]));
            assert!(sections.functions().eq([Function {
                first_statement: 0,
                first_local: 28,
                locals: 3,
                name: 4,
                file: 5,
                parameter_count: 2,
                parameter_sizes: [1, 2, 3, 4, 5, 6, 7, 8],
            }]));
            let last = if width == Width::Short { 65535 } else { -1 };
            assert!(sections.statements().eq([Statement {
                operation: instruction::CALL0,
                operands: [7, 0, last],
            }]));
        }
    }

    #[test]
    fn parts_outside_of_the_file() {
        let data = file(Width::Short);
        let sections = |data: &[u8]| File::new(data).unwrap().sections(Width::Short).map(|_| ());
        assert_eq!(sections(&data), Ok(()));
        assert_eq!(sections(&data[..data.len() - 1]), Err(Missing::Other));
        for part in 0..6 {
            let error = if part == 4 {
                Missing::Strings
            } else {
                Missing::Other
            };
            for (place, value) in [(0, -1), (0, data.len() as i32), (1, -1), (1, i32::MAX)] {
                let mut data = data.clone();
                let start = (2 + part * 2 + place) * 4;
                data[start..start + 4].copy_from_slice(&value.to_le_bytes());
                assert_eq!(sections(&data), Err(error));
            }
            // It doesn't matter where something is that isn't there.
            let mut data = data.clone();
            let start = (2 + part * 2) * 4;
            data[start..start + 8].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
            assert_eq!(sections(&data), Ok(()));
        }
        let mut data = data;
        data[14 * 4 + 3] = 0x80;
        assert_eq!(sections(&data), Err(Missing::Other));
        assert!(File::new(&data[..59]).is_none());
    }

    #[test]
    fn extended_files() {
        let mut data = file(Width::Short);
        assert_eq!(File::new(&data).unwrap().width(), None);
        assert_eq!(File::new(&data[..60]).unwrap().width(), None);
        for (code, width) in [(0x021B_1461_u32, Width::Short), (0x6516_7402, Width::Long)] {
            data[88..92].copy_from_slice(&code.to_le_bytes());
            assert_eq!(File::new(&data).unwrap().width(), Some(width));
        }
        for place in 15..22 {
            let mut data = data.clone();
            data[place * 4] = 1;
            let is_unsupported = [18, 20, 21].contains(&place);
            assert_eq!(File::new(&data).unwrap().is_unsupported(), is_unsupported);
        }
    }

    #[test]
    fn definitions_that_do_not_fit() {
        for (kind, size) in [
            (kind::FLOAT, 1),
            (kind::VECTOR, 3),
            (kind::VECTOR | 1 << 15, 3),
        ] {
            let definition = Definition {
                kind,
                place: 10,
                name: 5,
            };
            assert_eq!(definition.fitting(10 + size), definition);
            assert_eq!(definition.fitting(9 + size), Definition::default());
        }
        let definition = Definition {
            place: u32::MAX,
            ..Definition::default()
        };
        assert_eq!(definition.fitting(1000), Definition::default());
        let kinds = [7, 0x8007, 8, 0x8008, 0x1_8003].map(|kind| {
            let definition = Definition {
                kind,
                place: 1,
                name: 2,
            };
            definition.fitting(1000)
        });
        assert!(kinds.iter().all(|x| x.place == 1 && x.name == 2));
        assert_eq!(kinds.map(|x| x.kind), [7, 0x8007, 0, 0x8000, 0x8000]);
    }

    #[test]
    fn statements() {
        let check = |operation, operands| {
            let statement = Statement {
                operation,
                operands,
            };
            (statement.check(5, 10, 100)).map(|(x, oddity)| (x.operation, x.operands, oddity))
        };
        // Three global variables.
        assert_eq!(check(1, [0, 1, 99]), Ok((1, [0, 1, 99], None)));
        for operands in [[100, 1, 1], [1, 100, 1], [1, 1, 100], [-1, 1, 1]] {
            assert_eq!(check(1, operands), Err(Invalid::Global));
        }
        // The first and the last.
        assert_eq!(
            check(44, [1, 500, 2]),
            Ok((44, [1, -1, 2], Some(Oddity::Binary)))
        );
        assert_eq!(check(44, [1, 0, 100]), Err(Invalid::GlobalOfFewer));
        // The first two.
        assert_eq!(check(31, [1, 2, 0]), Ok((31, [1, 2, -1], None)));
        assert_eq!(check(31, [1, 100, 0]), Err(Invalid::GlobalOfFewer));
        // One.
        assert_eq!(
            check(59, [1, 0, 7]),
            Ok((59, [1, -1, -1], Some(Oddity::Call)))
        );
        assert_eq!(check(0, [-1, 0, 0]), Err(Invalid::GlobalOfFewer));
        // Places to go to.
        assert_eq!(check(49, [1, 0xFFFB, 0]), Ok((49, [1, -5, -1], None)));
        assert_eq!(
            check(50, [1, 4, 1]),
            Ok((50, [1, 4, -1], Some(Oddity::Binary)))
        );
        for operands in [[1, 5, 0], [1, 0xFFFA, 0], [100, 1, 0], [-1, 1, 0]] {
            assert_eq!(check(49, operands), Err(Invalid::Branch));
        }
        assert_eq!(
            check(61, [4, 0, 1]),
            Ok((61, [4, -1, -1], Some(Oddity::Unary)))
        );
        assert_eq!(check(61, [5, 0, 0]), Err(Invalid::Goto));
        // Others.
        for operation in [-1, 66, 204, 282, 1000] {
            assert_eq!(
                check(operation, [500, 1, 2]),
                Ok((211, [0, operation, operation], Some(Oddity::Unknown)))
            );
        }
    }

    #[test]
    fn special_statements() {
        let statement = |operation| Statement {
            operation,
            operands: [0; 3],
        };
        let find = |check: fn(&Statement) -> bool| {
            let places = (0..300).filter(|&operation| check(&statement(operation)));
            places.collect::<Vec<_>>()
        };
        assert_eq!(find(Statement::ends), [0, 43, 61]);
        assert_eq!(
            find(Statement::is_deprecated),
            [
                197, 198, 199, 200, 201, 202, 203, 205, 206, 207, 208, 209, 210, 216
            ]
        );
    }
}
