# Progress

Last updated: 2026-12-23

| Stage | State |
|---|---|
| 1. Self-contained code | All 10 files migrated, C is still the default |
| 2. Engine services | All 9 files migrated, C is still the default |
| 3. Collision and world | 2 of 3 parts migrated: `collision.c` and `world.c`. Missing are the traces in `model_brush.c` |
| 4. Files and formats | 3 files migrated: `wad.c`, `palette.c`, `snd_wav.c` |
| 5. Network | 7 files migrated: `cl_ents5.c`, `cl_ents_nq.c`, `protocol.c`, `sv_ents_nq.c`, `sv_ents4.c`, `sv_ents5.c`, `sv_ents_csqc.c` |
| 6. QuakeC | Not started |
| 7. Server, client, sound | 3 files migrated: `snd_mix.c`, `sv_move.c`, `phys.c` |
| 8. Renderer | 1 file migrated: `meshqueue.c` |

35 of 118 C files have a Rust replacement: about 14,200 of 138,471 code lines. Of `world.c`, only the 200 lines that aren't about the physics engine ODE are counted. About 2,100 of those are the table of upper and lower case letters in `utf8lib.c`. All are off by default. The first seven gave the same results as C with the maps and three demos of two real games, see [BUILD_STATUS.md](../../BUILD_STATUS.md). On 2026-12-23 Martin played Xonotic on a real PC, most likely with a build that has these seven, and it worked. The others haven't been played with.

The eight files from `protocol.c` to `snd_mix.c` in the table below were written in parallel and then compared with the C code by an independent reviewer, who found one difference (corrected). The files before them were checked by the tests, but not by a second reader. `sv_move.c`, `phys.c`, `sv_ents_csqc.c`, `cl_ents_nq.c`, `sv_ents5.c` and `cl_ents5.c` were reviewed later in the same way: no difference that the engine can reach. New files without such a review are listed here, so that they can be looked at later: none.

## Migrated files

| File | Comparison with the C file | Speed against C | Default |
|---|---|---|---|
| `bih.c` | Bit-identical trees for 5,000 random sets of up to 2,000 leafs, and the same results in the same order for 175,000 searches | Building 2% faster, searches 2 to 9% slower | C |
| `collision.c` | Bit-identical brushes for 20,000 random sets of planes and bit-identical results for over 1,000,000 random traces against brushes, triangles and models, with different settings; the same traces found in the cache over 3,000 frames | Boxes against brushes 12 to 16% faster, points 35 to 43%, lines equal, meshes about 20% faster, what a trace costs besides that about 40% faster; boxes against triangles about 7% slower | C |
| `com_crc16.c` | Equal for all two-byte inputs, lengths to 1 MiB, 170,000 packet sequence numbers | 22% faster from 1 KiB; 3% slower for case-insensitive 16-byte names | C |
| `com_ents.c` | Same bytes in the whole history and in every fetched frame for 12,000 lookups in 3,000 random histories, including full ones and ones that wrap around | Fetching a frame equal | C |
| `com_ents4.c` | Same states, results, messages and number of memory blocks over 2,000 random sequences of 60 commits, acknowledgements, lookups and resets | Committing and acknowledging 200 entities 4% faster | C |
| `filematch.c` | Same results for all 1,400,000 pairs of a text and a pattern with up to 5 characters and 300,000 longer ones, each with four sets of options; same lists for 2,000 random cases and for real directories | Patterns 28% faster, lists 9% faster | C |
| `fractalnoise.c` | Same images and random numbers for 10 sizes and 11 grids with up to 50 seeds each; bit-identical smooth noise at 2,000,000 points | Images equal; smooth noise 29% faster | C |
| `hmac.c` | Same signatures for keys of 0 to 149 bytes and messages to 1,400 bytes, with MD4 and three other digest and block sizes | 3% faster at 1,400 bytes, about 15% faster at 40 bytes | C |
| `mathlib.c` | Bit-identical for 300,000 random inputs per function, 1,000,000 random numbers and all tables | Random numbers 67%, boxes around points 42% and directions 51% faster; angles equal with Rust 1.97 and 21% slower with 1.100; `BoxOnPlaneSide` about 12% slower | C |
| `matrixlib.c` | Bit-identical for 200,000 random inputs per function, including matrices without an inverse and the uses where input and output are the same | Combining matrices and transforming points over 60% faster, inverses 16 to 20%; packing bone poses 49% slower | C |
| `mdfour.c` | Equal for lengths 0 to 1000, about 1 MiB and about 512 MiB; RFC 1320 vectors | 1 to 4% faster from 1 KiB; 25% faster at 16 bytes | C |
| `mod_skeletal_animatevertices_generic.c` | Bit-identical vertices, normals and texture axes for 2,000 random models with up to 40 bones, in poses mixed from up to 8 frames or made by a game, each with all 16 choices of what to calculate | 44 to 56% faster | C |
| `mod_skeletal_animatevertices_sse.c` | The same tests | 2 to 11% slower with normals, 17 to 29% slower for positions alone | C |
| `polygon.c` | Bit-identical on 200,000 random cases per function and precision | Brush faces within 5% either way; single triangles about 40% faster | C |
| `portals.c` | Same leafs, surfaces, triangles and boxes in the same order for 64,000 searches in 6,400 random maps, some with rooms that lead back to themselves or too many openings for the buffer | 9 to 10% faster | C |
| `com_infostring.c` | Same results, buffers and console messages for 700,000 random strings, including damaged ones | Lookups about 45% slower; changes 53% faster | C |
| `com_msg.c` | Same bytes, results and errors for 1,200,000 random writes and as many reads, over all protocols, with full and damaged messages | Writing over 40% faster with DP7, up to 30% slower with Quake's protocol; reading about 45%, strings 75% faster | C |
| `curves.c` | Bit-identical on 5,000 random surfaces, 50,000 tessellation factors and 50,000 pairs of neighbours | Points 14 to 38% faster, triangle lists 17% faster; choosing the tessellation 16% slower | C |
| `svbsp.c` | Bit-identical trees, results, fragments and counters on 20,000 random scenes, a fifth of them with too few nodes | Adding occluders within 10% either way; queries about 36% slower | C |
| `utf8lib.c` | Same results for 120,000 random texts, valid and damaged, at every position, and for all texts of up to 4 bytes from 19 that matter; every character written to every size of buffer; every letter's case | Reading characters about 65% faster, padding over 50%; visible length equal; lower case 80% slower | C |
| `world.c` | Same results, lists and counters in 60 random worlds with 200 objects and 1,500 steps each | Placing objects about 44% faster; searches of small boxes 5 to 25% slower, large ones up to 16% faster | C |
| `protocol.c` | All tables and names equal; same statistics, marks, messages and errors for 2,000 clients with up to 30 updates each, all protocols, with messages that get full | Finding a protocol by name 68%, statistics 14 to 21% faster | C |
| `sv_ents_nq.c` | Same bytes, results and errors for 30,000 random frames in all of Quake's protocols, with too little space in some | 27 to 30% faster | C |
| `sv_ents4.c` | Same bytes and history for 1,500 random games of up to 90 frames, with players that answer or don't | Equal | C |
| `palette.c` | All 20 tables equal for 5,000 random sets of files and arguments, with damaged files; brightness tables bit-identical for 60,000 random settings | Brightness tables 25% faster, loading equal | C |
| `wad.c` | Same images, sizes, messages and open files for 5,000 random `gfx.wad` files, 3,000 rounds with other archives and 20,000 textures, damaged ones included; 20,000 archives that would make C access memory out of bounds stay inside of the file | Finding a picture 77%, making an image 68% faster; opening an archive equal | C |
| `meshqueue.c` | Same calls in the same order for up to 12,000 random scenes with up to 5,000 surfaces, with settings out of range and errors while drawing | 20 surfaces 43% faster, 2,000 equal | C |
| `snd_wav.c` | Same sounds, samples and messages for 300,000 files, most of them damaged, and 100,000 of noise | Loading 5% faster, fetching samples 15 to 18% slower | C |
| `snd_mix.c` | Bit-identical output, positions and video sound over 16,000 blocks with 12 channels, for 1 to 8 speakers and 8, 16 and 32 bits | Sounds between 12% faster and 15% slower, converting to 16 bits 40 to 48% slower | C |
| `sv_move.c` | Same calls of the engine with the same numbers in the same order, same results and entities, for 60,000 random monsters in made-up landscapes with three actions each, also when the game changes something or stops meanwhile | Checking the ground 6% faster, looking for a way 3% slower, a single step 23% slower | C |
| `phys.c` | Same traces with the same numbers in the same order, same results and places for 150,000 random boxes in made-up landscapes, on server and client, with exact traces and with a few sizes of boxes | 3 to 15% slower, not counting the traces | C |
| `sv_ents_csqc.c` | Same bytes, same calls of the game and same memory of what was sent, for 400 random connections with up to 600 messages each, with lost messages, updates that are refused or too large, and changes by the game meanwhile | A message 10 to 14% slower, dealing with a lost one 22% faster | C |
| `cl_ents_nq.c` | Same entities, bit for bit, same errors and same space for 6,000 random clients that read two messages each, with all protocols, damaged messages and any combination of changes | 15 to 26% faster | C |
| `sv_ents5.c` | Same bytes, same messages on the console and same memory of what was sent, for 1,200 random games of up to 90 frames, with messages that arrive, get lost or are too small, attached objects, animations and skeletons | 17 to 32% faster | C |
| `cl_ents5.c` | Same entities, same poses of bones, same errors and same messages on the console for 2,500 random clients that read up to 6 frames each, a fifth of them damaged | 32% faster | C |

Times are the fastest of 200 samples on a shared 4-core x86-64 machine, GCC 13 at the engine's release flags against rustc 1.97 or 1.100. Differences under 5% are noise. Repeat with `cargo bench` in `rust/oracle`.

## Engine checks

Build, platform and test status is in [BUILD_STATUS.md](../../BUILD_STATUS.md). In short, the server and the client build, run and behave the same with and without the replacements, on Linux and Windows, on a generated map.

## Intended differences from C

Bugs of the C code are listed in [KNOWN_BUGS.md](../../KNOWN_BUGS.md). They are kept wherever that is safe.

- WAD files: only what is in the file is read, see [bug 28](../../KNOWN_BUGS.md#28). Names with 16 characters are never found; valid ones have at most 15. In C they are found if the byte behind the name happens to be 0, for textures if the place of the next entry is a multiple of 256. Lists and `gfx.wad` are in Rust's memory, so `memlist` doesn't show them.
- Dedicated servers can load WAD files ([bug 29](../../KNOWN_BUGS.md#29)).
- `-texgamma`, `-texcontrast` and `-texbrightness` without a value are ignored ([bug 30](../../KNOWN_BUGS.md#30)). Brightness that doesn't fit in an `int` counts as 0, as in C on x86.
- WAV files that make C crash or read other memory are refused with a message ([bug 34](../../KNOWN_BUGS.md#34)).
- Sounds with a negative speed are silent, and extremely fast ones don't hang the client ([bug 39](../../KNOWN_BUGS.md#39)). Samples that don't fit in an `int` become the loudest there are, and something that isn't a number becomes silence. In C both depend on the processor.
- Errors about an entity or a field that a QuakeC program doesn't have name a line in `program.rs`, not the line of the caller.
- `cl_ents_nq.c`: transparencies of the Nehahra movie that don't fit in an `int` count as the smallest one, as in C on x86.
- `phys.c`: a client without a server of its own no longer reads the server's map, which isn't there ([bug 43](../../KNOWN_BUGS.md#43)).
- `EntityFrame5_WriteFrame` doesn't read bones that the game has freed ([bugs 50](../../KNOWN_BUGS.md#50) and [53](../../KNOWN_BUGS.md#53)), nor states behind the last one ([bug 51](../../KNOWN_BUGS.md#51)). `EntityState5_WriteUpdate` doesn't exist in the Rust build. Nothing else calls it.
- `cl_ents5.c`: bones that the server sends always have enough space ([bug 56](../../KNOWN_BUGS.md#56)). The names SHADOW, LIGHT and NOSELFSHADOW aren't printed for `developer_networkentities 2`, because these flags can't be sent.
- Moving the vertices of a model: a skeleton that was made for a model with fewer bones leaves the others where they are ([bug 57](../../KNOWN_BUGS.md#57)).
- Monsters: flags and directions that don't fit in an `int` become the smallest one, as in C on x86. If a trace hits something without saying what, the ground is the world. The counters `c_yes` and `c_no` don't exist in the Rust build. Nothing uses them.
- `EntityFrame4_WriteFrame` doesn't read behind the list of objects ([bug 8](../../KNOWN_BUGS.md#8)).
- `EntityFrameQuake_WriteFrame` sends positions and angles that don't fit in an `int` as 0. C leaves that undefined.
- The queue of transparent surfaces is in Rust's memory. If all of them are exactly at the viewer, they count as nearest, as in C on x86.
- `protocolversioninfo`, `host_quakepal` and the 8 variables `mqt_*` and `trans_*` don't exist in the Rust build. Nothing else uses them. `defaultstate` is read-only, so writing to it crashes. No C code does.
- `DP_SMALLMEMORY`, which no makefile sets, isn't supported by `snd_mix.c`'s replacement either.
- 5 functions of `collision.c` don't exist in the Rust build: `Collision_BoundingBoxOfBrushTraceSegment`, `Collision_Cache_Init`, `Collision_CalcPlanesForTriangleBrushFloat`, `Collision_ClipTrace_Line_Sphere` and `Collision_PointInsideBrushFloat`. Nothing else calls them. Neither does the memory pool `collision_mempool`: the cache for traces uses Rust's memory, so `memlist` doesn't show it.
- `Collision_NewBrushFromPlanes` without corners gives a box around the origin. In C it can read whatever is behind the brush.
- The number of traces that `r_speeds 1` shows is only counted on 64-bit machines.
- `World_EntitiesInBox` and `World_LinkEdict` also work for boxes that reach more than 2^31 cells far. In C, the result depends on the compiler ([bug 21](../../KNOWN_BUGS.md#21)).
- With the physics engine ODE (`DP_LINK_ODE`, off by default), `world.c` stays in C, also with `DP_RUST=enabled`. Builds with `DP_SMALLMEMORY`, which no makefile sets, don't work with the Rust version, because their QuakeC programs are laid out differently.
- `World_ClearLink`, `World_InsertLinkBefore` and `World_RemoveLink` don't exist in the Rust build. Nothing else calls them.
- `mdfour_begin`, `mdfour_update` and `mdfour_result` don't exist in the Rust build. Nothing calls them.
- Negative lengths count as zero. In C they read or write out of bounds.
- `CRC_Block_CaseInsensitive` only lowers ASCII letters. The C file follows the process locale, which the engine never sets.

- `EntityFrame_FetchFrame` and `EntityFrame_AckFrame` treat a damaged history as if it had at most 64 frames, and frames as at most 65,536 entities. In C they access memory out of bounds. The engine never makes such a history.
- `EntityFrame4_GetReferenceEntity` treats negative numbers as zero. In C it reads out of bounds. No caller passes one.
- `stringlistsort` keeps the order of strings that only differ in case, or keeps the first of them. In C it depends on the C library which one comes first.
- `listdirectory` has no limit for the length of paths. In C, longer ones are cut off. Android's replacement for listing directories isn't supported.
- On Windows, `listdirectory` only lists directories. In C, a path without `/` at the end lists everything that begins with its last part. No caller passes one.
- `matchpattern` takes time in proportion to the lengths of text and pattern. In C, a pattern with many `*` can take practically forever.
- Curved surfaces with an even number of columns or rows are ignored. The map loader rejects them first; in C the functions would read past the end of the grid.
- `BIH_GetTriangleListForBox` stops at a child that doesn't come after its parent. That only happens in a tree that ran out of nodes, where C never returns.
- `BIH_Build` without leafs makes an empty root node. In C it reads out of bounds. The engine never does this.
- 13 functions of `mathlib.c` don't exist in the Rust build: the four `BoxPlaneCorner` ones, `Math_RandomSeed_Reset`, `Math_rand64`, both `Math_randomrange` ones, `R_ConcatRotations`, both `RadiusFromBounds` ones, `RotatePointAroundVector` and `VectorVectorsDouble`. Nothing calls them.
- 10 functions of `matrixlib.c` don't exist in the Rust build: `Matrix4x4_Blend`, `Matrix4x4_CopyRotateOnly`, `Matrix4x4_CopyTranslateOnly`, `Matrix4x4_FromArrayDoubleGL`, `Matrix4x4_SimpleUntransform`, three of the `Matrix4x4_ToArray` ones, `Matrix4x4_ToOrigin3Quat4Float` and `Matrix4x4_Transpose`. Nothing else calls them.
- The setting `MATRIX4x4_OPENGLORIENTATION` in `matrixlib.h`, which no build uses, isn't supported.
- `identitymatrix`, `vec3_origin`, `ixtable` and `m_bytenormals` are read-only, so writing to them crashes. No C code does. `ixtable` is filled at build time, not by `Mathlib_Init`.
- `Mathlib_Init` no longer tests the random number generator at each start. The differential tests cover it.
- `LoopingFrameNumberFromDouble` with a result that doesn't fit in an `int` gives the nearest one that does. C leaves this undefined.
- `noise4f` with coordinates beyond 2^31 gives some value. C leaves this undefined.
- Info strings with an empty last key or value: the C functions can step past the end of the string and go on in whatever follows it. The Rust ones stop.
- `InfoString_SetValue` no longer cuts off text after the changed key beyond 16 KiB. No caller has a buffer that large.
- `MSG_ReadString` and `MSG_ReadString_len` keep to the size of the buffer. In C a string that is too long puts a zero behind it, and is stored with one character more.
- Positions and angles that are too large for an `int` are sent as 0 in 8 or 16 bits, as C does on x86. C leaves this undefined.
- On Windows, `fromwtf8` also ends the text if it returns an error. In C the buffer then has no end, and most callers don't check for the error.
- `u8_mbstowcs`, `u8_wcstombs`, `utf8_lengths` and `utf8_range` don't exist in the Rust build. Nothing else uses them.
- `u8_quake2utf8map` is read-only, so writing to it crashes. No C code does.
- `Mod_Skeletal_AnimateVertices_Generic` and `Mod_Skeletal_AnimateVertices_SSE` run the same code. It treats bones and frames that don't exist as having no influence, or as the pose without any movement. In C it reads whatever is there. A model with bones whose vertices don't follow any leaves the vertices as they were; C crashes. Negative values of `r_skeletal_debugbonecomponent` count from the end; C writes out of bounds.
- `Portal_CheckPolygon` and `Portal_CheckBox` don't exist in the Rust build. Nothing calls them.
- `Portal_Visibility` ignores the corners of an opening beyond 256, and planes beyond 1,024. In C they are written out of bounds. If the model is damaged, the engine stops with a message instead of accessing memory out of bounds.
- `SVBSP_AddPolygon`: a fragment callback must not access the tree. No caller passes one.
- `SVBSP_Init` with space for fewer than three nodes reports that it ran out, and polygons are ignored. In C it writes out of bounds.

## Benchmarks over 10% slower

- `InfoString_GetValue`: about 0.05 microseconds more for the last key of a player's string. It runs when a player joins or changes a setting, and for each server in the server list.
- `Q3PatchTesselationOnX`: 0.03 microseconds more for a surface of 9x9 control points. It runs twice for each curved surface when a map loads, so a map with 10,000 of them loads less than 1 millisecond slower.
- `MSG_Write` with Quake's protocol: about 0.2 microseconds more for 32 entities, partly to check for numbers that don't fit. The C code takes between 0.65 and 0.9 microseconds, depending on where the linker puts it; the Rust code always takes 0.87. DP7, the default, is faster than C.
- `Matrix4x4_ToBonePose7s`: about 6 nanoseconds more per bone, partly to check for numbers that don't fit, which C leaves undefined. It runs when a model is loaded, and when a server sends a skeleton that QuakeC controls.
- `Mod_Skeletal_AnimateVertices_SSE`, positions alone: about 1.3 to 3 microseconds more for a model with 60 bones and 4,000 vertices. It runs for shots at such models, for example; drawing them happens in a shader, unless `r_glsl_skeletal` is off.
- `AnglesFromVectors`: about 17 nanoseconds more per call with Rust 1.100. With 1.97 it was as fast as C. The reason isn't known yet.
- `BoxOnPlaneSide`: about 0.3 nanoseconds more per call. It runs many times per frame, for what is in view, so 100,000 calls cost 0.03 milliseconds more. An earlier version of this page said 3 to 8% slower; repeated runs of the same code show 10 to 14% on a quiet machine.
- `SVBSP_AddPolygon`, queries: about 0.07 microseconds more per triangle. Clearing the space for cut polygons, which C doesn't do, is part of it; the rest isn't explained. It runs when a light with shadows is loaded, not every frame, unless `r_shadow_realtime_dlight_svbspculling` is on (off by default).
- `u8_tolower` and `u8_toupper`: about 2 nanoseconds more per letter beyond ASCII. The C version is a list of all 2,084 letters, the Rust one looks for the range that a letter is in. Only QuakeC uses them, to convert text.
- `World_EntitiesInBox`, small boxes: 2 to 5 nanoseconds more per search, partly to check for numbers that don't fit, which C leaves undefined. Traces and movement search a few times per object and frame.
- `S_MixToBuffer`: a block of 1,024 frames, which is 21 milliseconds of sound at 48 kHz, takes up to 7 microseconds more with 32 sounds in mono or stereo. Converting to 16 bits is 0.6 microseconds of that, or 2 with 8 speakers, because numbers that don't fit are checked, which C leaves undefined.
- Fetching samples of WAV files: about 18 nanoseconds more per 1,000 samples.
- `SV_movestep`: about 23 nanoseconds more per step of a monster, not counting the traces, which take most of the time in a game. Each field of the entity is looked up again, because code of the game can change it.
- `PHYS_NudgeOutOfSolid`: 2 to 15% slower in different runs, at most 16 nanoseconds per call, not counting the traces.
- `EntityFrameCSQC_WriteFrame`: 0.3 microseconds more for a message about 60 entities, not counting the game's own code.
- `u8_strlen`: single runs are up to 22% slower, but repeated ones give between 1% faster and 18% slower for the same code. The machine is shared, so this counts as equal.

## Next

The steps for each file are in the [Rust README](../README.md#replacing-a-c-file). Stages 1 and 2 are complete. In stage 3, the traces in `model_brush.c` are missing. They need a part of that file to move to a file of its own first, so whole files with few dependencies come before them, see the [roadmap](ROADMAP.md#stages).

## Reproducing the analysis

Needs `gcc`, `make`, `ctags`, `binutils`, `libsdl2-dev`, `libjpeg-dev` and Python 3. `SRC` is a clone at commit `6d754e43`; build in a separate copy, `BUILD`.

```sh
sed -i 's/^cvar_t r_vis_bouncevis;/extern &/' "$BUILD/render.h"
make -C "$BUILD" sdl-debug && make -C "$BUILD" sv-debug
OBJ="$BUILD/build-obj/debug"
python3 rust/tools/analyze.py "$SRC" "$OBJ/darkplaces-sdl" "$OBJ/darkplaces-dedicated" rust/docs/analysis/data
python3 rust/tools/migration_order.py rust/docs/analysis/data
python3 rust/tools/check_dispatch.py "$SRC"
python3 rust/tools/runtime_diff.py rust/docs/analysis/data CONSOLE_LOG...
```

A console log for the last script is the engine's output, colour codes removed, after `cvarlist` and `cmdlist`.
