# Rust in DarkPlaces

Parts of the engine are being moved from C to Rust one file at a time. The C
build is the default and needs no Rust toolchain.

    make sv-release                         # everything from C
    make sv-release DP_RUST=enabled         # every available Rust replacement
    make sv-release DP_RUST="com_crc16"     # only the ones listed

The memory system (`zone.c`) can also be chosen by itself, to compare or to go back:

    make sv-release DP_RUST=enabled DP_ALLOC=c     # all of Rust, but C's memory system
    make sv-release DP_ALLOC=rust                  # everything from C, but Rust's memory system
    make sv-release DP_RUST=enabled DP_ALLOC_DIAG=1    # knows more about each block, for finding mistakes
    make sv-release DP_RUST=enabled DP_ALLOC_DIAG=1 DP_SANITIZE=address    # also with AddressSanitizer

[docs/MEMORY.md](docs/MEMORY.md) says what Rust's memory system can show.

`DP_RUST` works with every target of the GNU makefile. Switching it relinks the
engine and needs no `make clean`. For Windows, add `DP_MAKE_TARGET=mingw`. When
cross-compiling for anything else, set `RUST_TARGET` to the Rust target name.
[BUILD_STATUS.md](../BUILD_STATUS.md) lists the platforms that have been tested.

Whoever continues the work starts with [AGENTS.md](../AGENTS.md) and [HANDOFF.md](../HANDOFF.md).

The plan is in [docs/ROADMAP.md](docs/ROADMAP.md) and the current state in
[docs/PROGRESS.md](docs/PROGRESS.md).

## Layout

| Path | Contents |
| --- | --- |
| `crates/dp-audio` | Finding and reading sound files, mixing sounds, and what the audio device plays. No `unsafe`, no dependencies. |
| `crates/dp-file` | Files as the engine sees them: with a buffer, as parts of an archive, compressed, or already in memory. No `unsafe`, no dependencies. |
| `crates/dp-hash` | CRC-16, MD4 and HMAC. No `unsafe`, no dependencies. |
| `crates/dp-collision` | Collision: brushes from planes, movements against brushes and triangles, finding those in the tree of a model, the rooms of a map and what is near a place, a cache for traces, the grid for finding objects, which of them get in the way. No `unsafe`, needs `dp-geometry` and `dp-math`. |
| `crates/dp-geometry` | Convex polygon splitting, curved surfaces, shadow volumes, the collision tree, what can be seen through openings. No `unsafe`, no dependencies. |
| `crates/dp-script` | The files of QuakeC programs, the lines of their statements, and translations. No `unsafe`, no dependencies. |
| `crates/dp-text` | UTF-8 text, color codes, upper and lower case, info strings of players and servers, file name patterns, the characters of Windows, the games that the engine knows by name, and how saved games are written. No `unsafe`, no dependencies. |
| `crates/dp-net` | Entity states, the history of frames for old protocols, and how messages store numbers, the protocols' names, the statistics of players, the updates of Quake's and DarkPlaces' protocols, the entities that games send to client programs, the messages in demos, and how fast demos are played. No `unsafe`. Needs `dp-math`, for bones. |
| `crates/dp-image` | Palettes and the tables made from them, brightness tables, archives of images (WAD), sprites, videos, and AVI files that the engine records. No `unsafe`, no dependencies. |
| `crates/dp-math` | Angles and directions, matrices, planes, boxes, transforms, random numbers, fractal and smooth noise. No `unsafe`, no dependencies. |
| `crates/dp-memory` | The pools and blocks of the engine's memory. Has `unsafe` in one module, which knows how blocks look in memory. No dependencies. |
| `crates/dp-model` | Models: reading their files, vertices that follow bones, normals and other calculations with triangles, and materials. No `unsafe`, needs only `dp-math`. |
| `crates/dp-physics` | How monsters walk, swim and fly, and how things get out of walls. No `unsafe`, needs only `dp-math`. |
| `crates/dp-render` | The order in which transparent surfaces are drawn, the list of the renderer's parts that start and stop with it, beams of lightning, the shells of explosions, the sky, how sprites are turned, the light at a place of a map, and the statistics with their graph. No `unsafe`, needs only `dp-math`. |
| `crates/dp-tasks` | The queues that tasks wait in until a thread works on them, and how many threads there should be. No `unsafe`, no dependencies. |
| `crates/dp-ffi` | The C entry points. The only engine code with `unsafe` besides `dp-memory`. Built as the static library the engine links, with one cargo feature per replaced C file or part of one. |
| `bridge.c`, `bridge_common.c`, `bridge_sdl.c` | Functions for Rust code that needs something from large C structures: the client's, the worlds of client and server, and SDL's. |
| `oracle` | Compiles the original C files under other names and compares them with the replacements: tests and benchmarks. A separate workspace, so its third-party dependencies (`cc`, `libz-sys`) are never needed to build the engine. |
| `smoke` | Runs a generated map with small programs for the server (`smoke.qc`) and the client (`client.qc`) in the dedicated server and the client, which also joins a small QuakeWorld server written in Python. Both load and save games, and the client records and plays demos. |
| `difftest` | Plays the same demos in both builds and compares every frame, see [its README](difftest/README.md). |
| `docs`, `tools` | Roadmap, progress, the analysis of the C code, measurements with their scripts, and the scripts that generate its tables. |

## Checks

    rust/tools/verify.py

runs everything on Linux in about 20 to 30 minutes:
consistent file lists, Rust lints and unit tests, compiling and linking both
configurations, comparison with the original C functions, running both, playing the same
demos in both, a clean build, and benchmarks. The first time it downloads a free game of
115 MB. Name checks to run only those, for example `verify.py compile link`. It needs
`libsdl2-dev`, `libjpeg-dev`, `fteqcc`, `xvfb` and Mesa's software OpenGL.

GitHub runs the same checks on Linux and Windows for every push to
`rust-migration`, see `.github/workflows/rust-migration.yml`.

## Replacing a C file

Start only if the last push to `rust-migration` passed on GitHub. If it didn't,
fix that first.

1. Write the logic in a safe crate, with an interface that suits Rust callers.
   `dp-ffi` adapts it to the C signatures.
   The engine reports serious errors with `Host_Error`, which leaves the current
   frame with `longjmp`, over all functions in between. Rust only allows that for
   functions with nothing left to drop. So a function that calls C code which may
   do this must not hold a `Vec`, a guard or anything else with a destructor at
   that point.
2. Add a feature named after the C file to `dp-ffi`, also to its default
   features, and the file to `MIGRATED` in `makefile`, to `OBJ_MIGRATED` in
   `BSDmakefile`, and out of `OBJ_COMMON` in `makefile.inc`. A file that only the
   client has goes to `MIGRATED_CLIENT` and `OBJ_MIGRATED_CLIENT` instead.
3. Add the C file to `oracle/build.rs`, with comparison tests that demand
   identical results, bit for bit for floating point, and benchmarks.
   Random input can miss the interesting code and still match, so break that
   code on purpose and see the comparison fail.
   Then run the new tests once with undefined behaviour as an error, because
   GitHub's compiler for Windows may do something else there. Test input that
   stops the program has to go:
   `CFLAGS="-fsanitize=signed-integer-overflow,float-cast-overflow -fsanitize-trap=all" CARGO_TARGET_DIR=/tmp/ub cargo test --release --test X`
   (`model_alias`, `model_brush_hulls`, `model_brush_quake3`, `model_shared_geometry`,
   `model_shared_mesh` and `r_lightning` only pass without
   `float-cast-overflow`, because C converts numbers that don't fit)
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
7. Don't fix bugs of the C code, neither there nor in Rust. Add each one to
   `KNOWN_BUGS.md` with its location, steps to reproduce and a proposed solution.
   Report anything that concerns security privately instead: keep it out of this
   repository, its comments, tests and commit messages.
   Keep all defined behaviour that can be observed.
8. Commit the file on its own, push, and wait until GitHub's checks pass before
   starting the next one.

### Replacing a part of a file

Some files are too large to replace at once. Name the part, for example `trace` in
`model_brush.c`, and add it to `MIGRATED_PARTS` in `makefile` as `model_brush/trace`. The
module, the feature and `DP_RUST` call it `model_brush_trace`. In the C file, put
`#ifndef DP_RUST_MODEL_BRUSH_TRACE` and `#endif // DP_RUST_MODEL_BRUSH_TRACE` around each
group of functions that is replaced. The makefile defines this name when it compiles
`model_brush.c` for a build that has the Rust version, and compiles the file again when the
selection changes. If the rest of the file uses a `static` function that Rust replaces, declare
it after `#else // DP_RUST_MODEL_BRUSH_TRACE` without `static`, and export it under its name.

`oracle/build.rs` lists the exported functions in `MIGRATED_PARTS` and only compiles what is
between these lines. What this needs from the rest of the file is in a header with the name of
the module in `oracle/src`. The tests of other files have their own versions of the exported
functions. `BSDmakefile` and `makefile.inc` don't change. Everything else is the same as for a
whole file.

When all parts of a file are replaced, make them modules of one, such as `prvm_edict`, move the
name to `MIGRATED`, and remove the lines from the C file again.

If the Rust version of one file calls that of another directly, `DP_RUST` has to select both. For
`model_alias`, `model_brush_hulls`, `model_brush_trace` and `model_brush_tree` the makefile adds
`collision`, for `model_brush_hulls` also `model_brush_bsp`, and for
`model_brush_quake3` all other parts of `model_brush.c` that it uses.

GitHub's Linux machines come with the newest Rust, and its linter knows new rules.
If only the "Equivalence / Linux" check fails there, compare `rustc --version`
first and update with `rustup update`.

The C file stays until its replacement has been used in real games and made the
default.
