# Build status

State of the `rust-migration` branch in its two configurations:

- `DP_RUST=disabled`: the original C files. This is the default.
- `DP_RUST=enabled`: every C file that has a Rust replacement is left out, and the Rust library is linked instead. So far: `bih.c`, `com_crc16.c`, `com_infostring.c`, `curves.c`, `hmac.c`, `mdfour.c`, `polygon.c`, `svbsp.c`.

Results for each push are on the [Actions page](https://github.com/martincorradetti/darkplaces/actions/workflows/rust-migration.yml?query=branch%3Arust-migration).

## What each level means

| Level | What a pass shows | What it doesn't show |
|---|---|---|
| Compiled | Every C file and the Rust library compile | That they fit together |
| Linked | Server and client link, without the replaced C files | That they start |
| Equivalent | Each Rust function returns the same as the C function, bit for bit for floating point, on the tested inputs | That the engine calls it correctly |
| Run | The engine loads a map and behaves the same in both configurations | That real games work: the map is generated and small |
| Demos | The same demos, on a generated map and in LibreQuake, give the same state, collisions and messages in every frame, bit for bit, without needing more memory | Anything the demos don't reach, see below |

## Platforms

| Platform | `DP_RUST` | Compiled | Linked | Equivalent | Server run | Client run | Demos |
|---|---|---|---|---|---|---|---|
| Linux x86-64, GCC 13 | disabled | yes | yes | reference | yes | yes, software OpenGL | yes, reference |
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshot | yes, identical |
| Windows x86-64, MSYS2 UCRT64, GCC 16 | disabled | yes | yes | reference | yes | yes, software OpenGL | yes, reference |
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshot | yes, identical |
| Windows x86-64, cross-compiled on Linux with MinGW | both | yes | yes | not run | not run | not run | not run |
| Windows, Visual Studio project | disabled | not tried | | | | | |
| | enabled | not supported | | | | | |
| macOS, WebAssembly, 32-bit, ARM | both | not tried | | | | | |
| BSD | both | no, see below | | | | | |

The first two platforms are checked on every push, always from a fresh checkout and without caches. The cross-compiled build was checked by hand on 2026-12-22.

## Last local verification

<!-- verify.py begin -->
Last full local run: 2026-12-23, x86_64 Linux, cc (Ubuntu 13.3.0-6ubuntu2~24.04.2) 13.3.0, rustc 1.97.0 (2d8144b78 2026-07-07).

| Check | Result | Detail |
|---|---|---|
| lists | passed | 8 migrated files |
| rust | passed | no warnings, 23 unit tests |
| compile | passed | 220 objects, no warnings, and the Rust library |
| link | passed | server and client, both configurations |
| equivalence | passed | 27 differential tests |
| runtime | passed | server identical: 457 lines; client identical: 415 lines and the screenshot |
| demos | passed | identical: 4 simulations and 5 playbacks |
| clean | passed | built from tracked files; 220 objects compared, none stale |
| bench | passed | 28 benchmarks, over 10% slower: Q3PatchTesselationOnX 9x9 +18.1%, PolygonF brush faces +12.3%, SVBSP 200 queries +26.6% |
<!-- verify.py end -->

Written by `rust/tools/verify.py --write-status`.

## Test coverage

| C file | Differential tests | Benchmarks | Reached by the runtime test |
|---|---|---|---|
| `bih.c` | 1 | 2 | All traces go through the trees it builds. The search, which only decals use, isn't reached |
| `com_crc16.c` | 4 | 7 | Hashes from QuakeC, checked against published values |
| `com_infostring.c` | 3 | 2 | Used by QuakeC, for the server's settings, and when the client connects |
| `curves.c` | 5 | 5 | A surface of 5x5 control points, hit by traces and rendered |
| `hmac.c` | 2 | 2 | Signed rcon commands, checked against a separate implementation. Encrypted connections aren't reached |
| `mdfour.c` | 4 | 3 | Hashes from QuakeC and signed rcon commands, checked against published values |
| `polygon.c` | 6 | 5 | Collision brushes with up to 12 sides |
| `svbsp.c` | 2 | 2 | Two lights with shadows, client only: node and polygon counts are compared |

The runtime test (`rust/smoke`) also covers a curved surface, 400 traces, a bouncing entity, a client joining its own server, and rendering one view. It compares two builds with each other, so it can't notice what is wrong in both.

The runtime test finds large errors, not subtle ones. Moving polygon points by 1/32 unit makes it fail, but widening one tolerance by the same amount doesn't. The differential tests are what catches those.

The demo test ([rust/difftest](rust/difftest/README.md)) replays the player's input of four demos in the server, plays five demos in the client, and compares every frame. To see what it notices, faults were put into the Rust code on purpose:

| C file | Fault | Noticed by the demos |
|---|---|---|
| `bih.c` | Boxes of the tree up to 32 units too small | Yes, traces miss walls. Not noticed with 1 unit |
| `com_crc16.c` | Wrong start value | Yes, the first message to the player differs |
| `com_infostring.c` | Values cut off after 8 characters, or a key found by its first letters | No |
| `curves.c` | Coarser curves | Yes, traces give other answers |
| `hmac.c` | Wrong padding constant | No, the demos send no signed commands |
| `mdfour.c` | Wrong constant | No, the demos don't use MD4 |
| `polygon.c` | Another order of rounding in one formula | Yes, the distance of a plane deviates by 4.5e-13 |
| `svbsp.c` | Wrong tolerance | No, it only changes how lights are precomputed |

What it doesn't notice is left to the differential tests and the runtime test.

Not covered by any test: sound, menus, live keyboard and mouse input, saved games, network play between two machines, real graphics drivers.

## Unresolved issues

1. C stays the default. The first seven replacements (all up to `com_infostring.c`, at `e10d4473`) were compared with C on LibreQuake 0.09 and Nexuiz 2.5.2, on Linux with software OpenGL: all 79 maps load in the dedicated server with matching output, the frames of three demos are identical, and an 80-second match between bots logs the same events. Nobody has played a game with them yet, and Windows and graphics drivers weren't part of it.
2. `BSDmakefile` can't be used: it includes `makefile.inc`, which has GNU make conditionals. This is also the case in `master`. GNU make on BSD is untested.
3. The Visual Studio project builds C only.
4. The Windows build has compiler warnings about unused variables from GCC 16, so only the Linux build treats warnings as errors.
5. macOS ships GNU make 3.81. It lacks a function that the makefile uses to notice changed compiler flags or a changed `DP_RUST`, so run `make clean` there after changing either.
