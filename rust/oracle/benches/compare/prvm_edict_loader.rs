use dp_oracle::prvm_edict_loader::*;
use dp_oracle::scripts::*;
use dp_oracle::{Rng, console};

use crate::Bench;

/// A program as large as that of a small game.
fn game(format: Format) -> Script {
    let mut rng = Rng(1);
    let mut script = Script::new(format);
    for i in 0..3000 {
        let kind = [FLOAT, STRING, VECTOR, ENTITY][i % 4];
        let text = script.text(&format!("text {i}"));
        let value = if kind == STRING { text } else { 0 };
        let values = [value; 3];
        let values = &values[..if kind == VECTOR { 3 } else { 1 }];
        let start = if i % 50 < 4 { "autocvar_" } else { "" };
        script.global(kind, &format!("{start}variable{i}"), values);
    }
    for i in 0..300 {
        script.field([FLOAT, STRING, ENTITY][i % 3], &format!("field{i}"));
    }
    let globals = script.values.len();
    script.statements = (0..30_000)
        .map(|i| match random_statement(&mut rng, i, 30_000, globals) {
            // Others can print something.
            statement @ [0..=30 | 49..=50 | 61, ..] => statement,
            _ => [2, 40, 41, 42],
        })
        .collect();
    script.statements.push([0; 4]);
    for i in 0..1000 {
        script.function(i * 30, &format!("function{i}"));
    }
    script
}

pub fn run(bench: &Bench) {
    let options = Options {
        entities: [1, 256, 1000, 4],
        ..Options::default()
    };
    // SAFETY: only this thread uses the programs.
    unsafe {
        for (name, format) in [
            ("PRVM_Prog_Load, 30000 statements", Format::Usual),
            ("the same with 32 bits", Format::Long),
        ] {
            let file = game(format).file(None);
            let load = |version: Version| {
                oracle_loader_start(1.0, 0.05);
                assert!(!version.load(&options, Some(&file)));
                version.reset(version.program(0));
                console();
            };
            bench.compare(name, &mut || load(Version::C), &mut || load(Version::Rust));
        }

        let file = game(Format::Usual).file(None);
        for version in [Version::C, Version::Rust] {
            oracle_loader_start(1.0, 0.05);
            assert!(!version.load(&options, Some(&file)));
            oracle_fill_program(version.program(0), 1, false);
        }
        set("prvm_garbagecollection_enable", c"1");
        set("prvm_garbagecollection_strings", c"1");
        set("prvm_garbagecollection_scan_limit", c"50000");
        // Several frames, so that all steps are measured.
        let clean = |version: Version| {
            for _ in 0..50 {
                version.clean(version.program(0));
            }
            console();
        };
        let name = "PRVM_GarbageCollection, 50 frames";
        bench.compare(name, &mut || clean(Version::C), &mut || {
            clean(Version::Rust)
        });
        for version in [Version::C, Version::Rust] {
            version.reset(version.program(0));
        }
        console();
    }
}
