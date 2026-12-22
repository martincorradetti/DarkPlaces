# Rust in DarkPlaces

Parts of the engine are being moved from C to Rust one file at a time. The C
build is the default and needs no Rust toolchain.

    make sv-release                         # everything from C
    make sv-release DP_RUST=enabled         # every available Rust replacement
    make sv-release DP_RUST="com_crc16"     # only the ones listed

`DP_RUST` works with every target of the GNU makefile. Switching it relinks the
engine and needs no `make clean`. It has only been tested on x86-64 Linux.

The plan is in [docs/ROADMAP.md](docs/ROADMAP.md) and the current state in
[docs/PROGRESS.md](docs/PROGRESS.md).

## Layout

| Path | Contents |
| --- | --- |
| `crates/dp-hash` | CRC-16 and MD4. No `unsafe`, no dependencies. |
| `crates/dp-geometry` | Convex polygon splitting. No `unsafe`, no dependencies. |
| `crates/dp-ffi` | The C entry points. The only engine code with `unsafe`. Built as the static library the engine links, with one cargo feature per replaced C file. |
| `oracle` | Compiles the original C files under other names and compares them with the replacements: tests and benchmarks. A separate workspace, so its one third-party dependency (`cc`) is never needed to build the engine. |
| `smoke` | Runs a generated map in the dedicated server. |
| `docs`, `tools` | Roadmap, progress, the analysis of the C code, and the scripts that generate its tables. |

## Checks

    cd rust && cargo test && cargo clippy --all-targets
    cd rust/oracle && cargo test --release && cargo bench
    python3 rust/smoke/smoke.py <server built from C> <server built with Rust>

The last one needs `fteqcc`.

## Replacing a C file

1. Write the logic in a safe crate, with an interface that suits Rust callers.
   `dp-ffi` adapts it to the C signatures.
2. Add a feature named after the C file to `dp-ffi`, and the file to `MIGRATED`
   in `makefile`, to `OBJ_MIGRATED` in `BSDmakefile`, and out of `OBJ_COMMON`
   in `makefile.inc`.
3. Add the C file to `oracle/build.rs`, with comparison tests that demand
   identical results, bit for bit for floating point, and benchmarks.
4. Compare both engine builds with `smoke.py`.
5. Commit it on its own. The C file stays until its replacement has been
   used in real games and made the default.
