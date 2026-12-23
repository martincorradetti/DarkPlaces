# Build status

State of the `rust-migration` branch in its two configurations:

- `DP_RUST=disabled`: the original C files. This is the default.
- `DP_RUST=enabled`: every C file that has a Rust replacement is left out, and the Rust library is linked instead. So far: `bih.c`, `com_crc16.c`, `com_ents.c`, `com_ents4.c`, `com_infostring.c`, `com_msg.c`, `curves.c`, `filematch.c`, `fractalnoise.c`, `hmac.c`, `mathlib.c`, `matrixlib.c`, `mdfour.c`, `mod_skeletal_animatevertices_generic.c`, `mod_skeletal_animatevertices_sse.c`, `polygon.c`, `portals.c`, `svbsp.c`, `utf8lib.c`.

Results for each push are on the [Actions page](https://github.com/martincorradetti/darkplaces/actions/workflows/rust-migration.yml?query=branch%3Arust-migration).

## What each level means

| Level | What a pass shows | What it doesn't show |
|---|---|---|
| Compiled | Every C file and the Rust library compile | That they fit together |
| Linked | Server and client link, without the replaced C files | That they start |
| Equivalent | Each Rust function returns the same as the C function, bit for bit for floating point, on the tested inputs | That the engine calls it correctly |
| Run | The engine loads a map and behaves the same in both configurations | That real games work: the map is generated and small |

## Platforms

| Platform | `DP_RUST` | Compiled | Linked | Equivalent | Server run | Client run |
|---|---|---|---|---|---|---|
| Linux x86-64, GCC 13 | disabled | yes | yes | reference | yes | yes, software OpenGL |
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshots |
| Windows x86-64, MSYS2 UCRT64, GCC 16 | disabled | yes | yes | reference | yes | yes, software OpenGL |
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshots |
| Windows x86-64, cross-compiled on Linux with MinGW | both | yes | yes | not run | not run | not run |
| Windows, Visual Studio project | disabled | not tried | | | | |
| | enabled | not supported | | | | |
| macOS, WebAssembly, 32-bit, ARM | both | not tried | | | | |
| BSD | both | no, see below | | | | |

The first two platforms are checked on every push, always from a fresh checkout and without caches. The cross-compiled build was checked by hand on 2026-12-22.

## Last local verification

<!-- verify.py begin -->
Last full local run: 2026-12-23, x86_64 Linux, cc (Ubuntu 13.3.0-6ubuntu2~24.04.2) 13.3.0, rustc 1.97.0 (2d8144b78 2026-07-07).

| Check | Result | Detail |
|---|---|---|
| lists | passed | 19 migrated files |
| rust | passed | no warnings, 51 unit tests |
| compile | passed | 218 objects, no warnings, and the Rust library |
| link | passed | server and client, both configurations |
| equivalence | passed | 69 differential tests |
| runtime | passed | server identical: 560 lines; client identical: 546 lines and 2 screenshots |
| clean | passed | built from tracked files; 218 objects compared, none stale |
| bench | passed | 76 benchmarks, over 10% slower: InfoString_GetValue last key +15.2%, MSG_Write, 32 entities, Quake +15.8%, Q3PatchTesselationOnX 9x9 +13.6%, Matrix4x4_ToBonePose7s, 64 +48.3%, AnimateVertices_SSE, positions +17.5%, SVBSP 200 queries +27.4%, u8_strlen, mixed +16.2%, u8_tolower, 31 characters +76.2% |
<!-- verify.py end -->

Written by `rust/tools/verify.py --write-status`.

## Test coverage

| C file | Differential tests | Benchmarks | Reached by the runtime test |
|---|---|---|---|
| `bih.c` | 1 | 2 | All traces go through the trees it builds. The search, which only decals use, isn't reached |
| `com_crc16.c` | 4 | 7 | Hashes from QuakeC, checked against published values |
| `com_ents.c` | 4 | 1 | Not reached: only the old protocols DP1 to DP3 use it, and a client can't join such a server in the C build either ([defect 7](rust/docs/analysis/codebase-analysis.md#defects-found-upstream)). Checked once by hand with DP3 in a copy where that defect is fixed: same output and screenshot. That shows little, because a wrong copy on purpose gave the same picture too: server and client then make the same mistake. The differential tests notice it |
| `com_ents4.c` | 2 | 1 | Not reached: only protocol DP4 uses it, and there the server crashes in the C build too when a client joins ([defect 8](rust/docs/analysis/codebase-analysis.md#defects-found-upstream)) |
| `com_infostring.c` | 3 | 2 | Used by QuakeC, for the server's settings, and when the client connects |
| `com_msg.c` | 4 | 5 | Everything that server and client send each other, with protocol DP7. Wrong strings, positions or 16 bit angles make the client's run fail; wrong 8 bit angles don't, since DP7 hardly uses them. Leaving a function with `Host_Error` was tried once by hand on Linux: the client disconnects, goes on and exits normally. The differential tests do it on both platforms |
| `curves.c` | 5 | 5 | A surface of 5x5 control points, hit by traces and rendered |
| `filematch.c` | 4 | 2 | A search for files from QuakeC, and the engine's own search for its data. Wrong patterns, order or paths change the output. On Windows, file names beyond ASCII are only covered by the differential tests |
| `fractalnoise.c` | 3 | 3 | The texture and shape of an explosion, and a surface with wavy reflections, client only: seen in the screenshot |
| `hmac.c` | 2 | 2 | Signed rcon commands, checked against a separate implementation. Encrypted connections aren't reached |
| `mathlib.c` | 10 | 10 | Angles, directions and text to vectors, from QuakeC. Errors in the other functions go unnoticed, so only the differential tests cover plane sides, boxes, normalizing, transforms, random numbers and the tables |
| `matrixlib.c` | 3 | 9 | Where entities and the view are, client only: errors in placing entities, inverting and transforming points change the screenshot. Packing the poses of bones isn't reached |
| `mdfour.c` | 4 | 3 | Hashes from QuakeC and signed rcon commands, checked against published values |
| `mod_skeletal_animatevertices_generic.c`, `mod_skeletal_animatevertices_sse.c` | 2 together | 6 | A worm with four bones and three poses: shots at it, and the screenshots, one for each file. A dedicated server only uses the first file. Wrong rotations, movements, shares of bones or normals change the output. Swapping the texture's axes doesn't, because the worm's surface is smooth. Skeletons made by QuakeC aren't reached |
| `polygon.c` | 6 | 5 | Collision brushes with up to 12 sides |
| `portals.c` | 4 | 2 | Two lights in a map of nine rooms, client only: ignoring openings, not cutting what is seen through them, or missing surfaces changes the second screenshot. Seeing too much doesn't, because it only costs time |
| `svbsp.c` | 2 | 2 | Two lights with shadows, client only: node and polygon counts are compared |
| `utf8lib.c` | 6, and 1 more on Windows | 9 | Measuring, padding, cutting and changing the case of text from QuakeC, with UTF-8 on and off, and text on the screen with UTF-8 off. Wrong lengths, color codes, letters or characters on the screen change the output. Typing and drawing with UTF-8 on aren't reached |

The runtime test (`rust/smoke`) also covers a curved surface, 400 traces, a bouncing entity, a client joining its own server, an explosion, and rendering one view twice. It compares two builds with each other, so it can't notice what is wrong in both.

It finds large errors, not subtle ones. Moving polygon points by 1/32 unit makes it fail, but widening one tolerance by the same amount doesn't. The differential tests are what catches those.

Not covered by any automatic test: sound, input, menus, demos, saved games, network play between two machines, real graphics drivers.

## Played by people

| Date | Game | Build | Result |
|---|---|---|---|
| 2026-12-23 | Xonotic, on Martin's PC | Most likely the Windows test build of `ab4a94dd`, which has the first seven replacements, up to `com_infostring.c` | Works, and felt smoother than the original. That is an impression, not a measurement. How long it was played, and whether sound and saving were checked, isn't known |

The replacements after the first seven haven't been played with.

## Unresolved issues

1. C stays the default. The first seven replacements (all up to `com_infostring.c`, at `e10d4473`) were compared with C on LibreQuake 0.09 and Nexuiz 2.5.2, on Linux with software OpenGL: all 79 maps load in the dedicated server with matching output, the frames of three demos are identical, and an 80-second match between bots logs the same events. Windows and graphics drivers weren't part of that comparison, but one person has [played Xonotic](#played-by-people) with them.
2. `BSDmakefile` can't be used: it includes `makefile.inc`, which has GNU make conditionals. This is also the case in `master`. GNU make on BSD is untested.
3. The Visual Studio project builds C only.
4. The Windows build has compiler warnings about unused variables from GCC 16, so only the Linux build treats warnings as errors.
5. macOS ships GNU make 3.81. It lacks a function that the makefile uses to notice changed compiler flags or a changed `DP_RUST`, so run `make clean` there after changing either.
