# Rust in DarkPlaces

Parts of the engine are being moved from C to Rust one file at a time. The C
build is the default and needs no Rust toolchain.

    make sv-release                         # everything from C
    make sv-release DP_RUST=enabled         # every available Rust replacement
    make sv-release DP_RUST="com_crc16"     # only the ones listed

`DP_RUST` works with every target of the GNU makefile. Switching it relinks the
engine and needs no `make clean`. For Windows, add `DP_MAKE_TARGET=mingw`. When
cross-compiling for anything else, set `RUST_TARGET` to the Rust target name.
[BUILD_STATUS.md](../BUILD_STATUS.md) lists the platforms that have been tested.

The plan is in [docs/ROADMAP.md](docs/ROADMAP.md) and the current state in
[docs/PROGRESS.md](docs/PROGRESS.md).

## Layout

| Path | Contents |
| --- | --- |
| `crates/dp-hash` | CRC-16, MD4 and HMAC. No `unsafe`, no dependencies. |
| `crates/dp-geometry` | Convex polygon splitting, curved surfaces, shadow volumes, the collision tree. No `unsafe`, no dependencies. |
| `crates/dp-text` | Info strings of players and servers. No `unsafe`, no dependencies. |
| `crates/dp-ffi` | The C entry points. The only engine code with `unsafe`. Built as the static library the engine links, with one cargo feature per replaced C file. |
| `oracle` | Compiles the original C files under other names and compares them with the replacements: tests and benchmarks. A separate workspace, so its one third-party dependency (`cc`) is never needed to build the engine. |
| `smoke` | Runs a generated map in the dedicated server and the client. |
| `difftest` | Plays the same demos in both builds and compares every frame, see [its README](difftest/README.md). |
| `docs`, `tools` | Roadmap, progress, the analysis of the C code, and the scripts that generate its tables. |

## Checks

    rust/tools/verify.py

runs everything on Linux in about four minutes: consistent file lists, Rust lints
and unit tests, compiling and linking both configurations, comparison with the
original C functions, running both, playing the same demos in both, a clean
build, and benchmarks. The first time it downloads a free game of 115 MB. Name checks to
run only those, for example `verify.py compile link`. It needs `libsdl2-dev`,
`libjpeg-dev`, `fteqcc`, `xvfb` and Mesa's software OpenGL.

GitHub runs the same checks on Linux and Windows for every push to
`rust-migration`, see `.github/workflows/rust-migration.yml`.

## Replacing a C file

Start only if the last push to `rust-migration` passed on GitHub. If it didn't,
fix that first.

1. Write the logic in a safe crate, with an interface that suits Rust callers.
   `dp-ffi` adapts it to the C signatures.
2. Add a feature named after the C file to `dp-ffi`, also to its default
   features, and the file to `MIGRATED` in `makefile`, to `OBJ_MIGRATED` in
   `BSDmakefile`, and out of `OBJ_COMMON` in `makefile.inc`.
3. Add the C file to `oracle/build.rs`, with comparison tests that demand
   identical results, bit for bit for floating point, and benchmarks.
4. Make sure the map or the server program in `smoke` uses the code. Break the
   Rust version on purpose once, to see that the tests notice. Run `verify.py
   link demos` on the broken version too, and note in `BUILD_STATUS.md` whether
   the demos noticed.
5. `git add` new files, then run `rust/tools/verify.py --write-status`. Every
   check has to pass. Explain any benchmark that is over 10% slower, and any
   demo with frames that much slower. If `demos` finds a difference, it prints
   the first frame, field and collision trace that differ. Fix the Rust version
   rather than accepting the deviation.
6. Update the tables in `BUILD_STATUS.md` and `docs/PROGRESS.md`.
7. Commit the file on its own, push, and wait until GitHub's checks pass before
   starting the next one.

The C file stays until its replacement has been used in real games and made the
default.
