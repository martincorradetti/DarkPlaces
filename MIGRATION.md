# Migration from C to Rust

What is done, what is left and in which order, and why it is built this way. Other pages have the details:

| Page | Has |
|---|---|
| [rust/docs/PROGRESS.md](rust/docs/PROGRESS.md) | Each migrated file: how it was compared with C, how fast it is, intended differences |
| [rust/docs/ROADMAP.md](rust/docs/ROADMAP.md) | Stages, when a replacement counts as validated, the order since 2026-12-26 |
| [rust/docs/analysis/codebase-analysis.md](rust/docs/analysis/codebase-analysis.md) | The C code: subsystems, who uses what, who owns which memory. Tables in `rust/docs/analysis/data` |
| [rust/docs/MEMORY.md](rust/docs/MEMORY.md) | The memory system |
| [BUILD_STATUS.md](BUILD_STATUS.md) | Platforms, the last full check, and what each test reaches |
| [HANDOFF.md](HANDOFF.md) | The state of today, and whether migration may continue |

State of this page: 2026-12-26, code of `d98a49eb`.

## How far it is

| | Done | All | |
|---|---|---|---|
| C files, whole | 68 | 118 | 58% |
| C files, a part | 5 | | 12 parts |
| Code lines of C, of `world.c` only the 200 without ODE | about 43,000 | 138,471 | 31% |
| Functions | about 1,090 | 3,592 | 30% |
| Processor time in Xonotic, without the graphics driver | 66% Rust | 22% C, 11% libraries | [BENCHMARKS.md](BENCHMARKS.md) |

Rust has 60,943 code lines without tests. 38,205 of them are in `dp-ffi`, the layer to C, of which 17,717 are in `unsafe` blocks. 2,113 are in `dp-memory`, 646 of them in `unsafe` blocks. All other crates have none. Much of the `unsafe` code only exists because C and Rust share structures, and can go when the C files around it are replaced.

118 is the number of C files that are in the client or the server on Linux. Files only for other platforms, such as `thread_win.c` and `sys_wasm.c`, aren't counted.

All replacements are off by default. `DP_RUST=enabled` switches them on.

## Done

Whole files, by subsystem:

- **Mathematics and geometry:** `mathlib`, `matrixlib`, `polygon`, `curves`, `svbsp`, `bih`, `fractalnoise`, `portals`
- **Base:** `com_crc16`, `mdfour`, `hmac`, `com_infostring`, `com_msg`, `com_game`, `utf8lib`, `filematch`, `cvar`, `zone` (memory system), `taskqueue`, `thread_sdl`
- **Collision and movement:** `collision`, `world` (without the physics engine ODE), `cl_collision`, `phys`, `sv_move`
- **QuakeC:** `prvm_exec` (interpreter), `prvm_edict` (loader, entities, texts), `csprogs`
- **Models and images:** `model_alias`, `model_sprite`, `mod_skeletal_animatevertices_generic` and `_sse`, `image`, `palette`, `wad`
- **Network and entities:** `protocol`, `com_ents`, `com_ents4`, `sv_ents`, `sv_ents_nq`, `sv_ents4`, `sv_ents5`, `sv_ents_csqc`, `cl_ents`, `cl_ents_nq`, `cl_ents_qw`, `cl_ents4`, `cl_ents5`
- **Server and client:** `sv_save`, `sv_demo`, `cl_demo`
- **Sound:** `snd_mem`, `snd_mix`, `snd_sdl`, `snd_wav`, `snd_ogg`, `snd_xmp`, `cd_shared`
- **Renderer and video:** `meshqueue`, `r_explosion`, `r_lightning`, `r_modules`, `r_sky`, `r_sprites`, `r_stats`, `cap_avi`, `cap_ogg`, `dpvsimpledecode`

Parts of files, with the names that `DP_RUST` uses:

| File | Parts |
|---|---|
| `model_brush.c` | `model_brush_trace` (traces through trees), `_bsp` (places in a map), `_tree` (search trees), `_portals` (openings between rooms), `_quake3` (loader of Quake 3 maps), `_hulls` (traces for Quake 1) |
| `model_shared.c` | `model_shared_geometry` (triangles), `_materials`, `_mesh` (meshes that change in each frame) |
| `prvm_cmds.c` | `prvm_cmds_buffers` (lists of texts) |
| `fs.c` | `fs_files` (open files) |
| `gl_rmain.c` | `gl_rmain_framedata` (memory for one frame) |

The makefile has the lists that count: `MIGRATED`, `MIGRATED_CLIENT` and `MIGRATED_PARTS`.

## Next

The owner ordered this on 2026-12-25, and it was worked out on 2026-12-26: first the files that use memory the most, by blocks and bytes allocated, highest use, ownership, dependencies and how much `unsafe` interface can go. **It is paused, see [HANDOFF.md](HANDOFF.md).**

| Order | What | Why here | Before it |
|---|---|---|---|
| 1 | `model_brush.c`: loaders for Quake 1 with Half-Life, then Quake 2, then Source | Largest memory that stays and that C still makes. Most of what they need is Rust already. Then the whole file can become one module | A private checkpoint has an unfinished start for Quake 1 |
| 2 | `gl_textures.c` | Few but large arrays | `image` is done |
| 3 | `cl_main.c` | Entities of the client. Owner of `cl` and `cls`, which 56 files use | A decision who owns these structures |
| 4 | `lhnet.c` | Self-contained, 148 short blocks per second | |
| 5 | `r_shadow.c`, `gl_rmain.c` | Together 14,000 lines and most of the processor time that C still has | `gl_textures`, and an owner for `r_refdef` |
| 6 | The rest of `fs.c` | Used by 46 files, so many calls to C disappear | |

Also open from the order by processor time (2026-12-24): `sv_send.c` (`SV_PrepareEntityForSending`, 2.4% of the time in the C build) and `R_View_WorldVisibility` in `gl_rsurf.c` (1.7%). After each large part, the profile of Xonotic and the memory of the same session are measured again.

This order is open to discussion. An independent analysis may come to another one: write down the reasons, and let the owner decide.

## Left

"Needs" counts the functions and variables of the engine that the file needs, apart from logging, memory, texts and settings, in the C code before the migration. A small number means that it can be replaced by itself. "Used by" counts files. Both are from [migration_order.csv](rust/docs/analysis/data/migration_order.csv), which also names the files.

| Subsystem | File | Code lines | Needs | Used by | Remarks |
|---|---|---|---|---|---|
| render | `ft2.c` | 1,602 | 13 | 2 |  |
| render | `gl_textures.c` | 2,060 | 39 | 15 |  |
| render | `gl_draw.c` | 1,203 | 51 | 11 |  |
| render | `gl_rsurf.c` | 1,565 | 86 | 7 |  |
| render | `gl_backend.c` | 1,972 | 86 | 19 |  |
| render | `r_shadow.c` | 5,320 | 143 | 8 |  |
| render | `gl_rmain.c` | 8,680 | 287 | 33 | Memory for one frame done (200) |
| client | `cl_cmd.c` | 582 | 29 | 10 |  |
| client | `view.c` | 944 | 39 | 11 |  |
| client | `sbar.c` | 1,765 | 41 | 6 |  |
| client | `keys.c` | 1,676 | 41 | 14 |  |
| client | `cl_particles.c` | 2,692 | 57 | 5 |  |
| client | `cl_input.c` | 1,760 | 60 | 10 |  |
| client | `cl_screen.c` | 1,829 | 144 | 33 |  |
| client | `cl_main.c` | 2,430 | 165 | 56 |  |
| client | `cl_parse.c` | 3,433 | 172 | 24 |  |
| client | `menu.c` | 4,641 | 192 | 8 |  |
| script-vm | `prvm_cmds.c` | 4,462 | 133 | 11 | Lists of texts done (680) |
| script-vm | `svvm_cmds.c` | 3,114 | 244 | 7 |  |
| script-vm | `mvm_cmds.c` | 1,435 | 245 | 2 |  |
| script-vm | `clvm_cmds.c` | 4,542 | 336 | 3 |  |
| model | `model_shared.c` | 4,077 | 87 | 15 | Triangles, materials, changing meshes done (2,063) |
| model | `model_brush.c` | 7,481 | 101 | 14 | Traces, places, search trees, openings, Quake 3 loader done (3,898) |
| network | `lhnet.c` | 1,245 | 3 | 9 |  |
| network | `crypto.c` | 2,252 | 38 | 6 |  |
| network | `libcurl.c` | 1,359 | 40 | 8 |  |
| network | `netconn.c` | 3,446 | 98 | 26 |  |
| server | `sv_ccmds.c` | 1,249 | 59 | 8 |  |
| server | `sv_user.c` | 811 | 71 | 4 |  |
| server | `sv_send.c` | 1,235 | 102 | 11 |  |
| server | `sv_main.c` | 2,148 | 127 | 39 |  |
| base | `common.c` | 961 | 8 | 70 |  |
| base | `cmd.c` | 1,513 | 44 | 43 |  |
| base | `host.c` | 391 | 93 | 60 |  |
| base | `console.c` | 2,405 | 103 | 87 |  |
| platform | `vid_null.c` | 38 | 0 | 7 |  |
| platform | `thread_null.c` | 99 | 0 | 10 |  |
| platform | `sys_null.c` | 28 | 1 | 3 |  |
| platform | `sys_sdl.c` | 52 | 3 | 3 |  |
| platform | `vid_shared.c` | 1,472 | 27 | 26 |  |
| platform | `sys_shared.c` | 960 | 28 | 47 |  |
| platform | `vid_sdl.c` | 1,508 | 80 | 9 |  |
| filesystem | `fs.c` | 2,943 | 43 | 46 | Open files done (640 lines) |
| collision-physics | `sv_phys.c` | 2,150 | 73 | 11 |  |
| audio | `snd_null.c` | 100 | 0 | 12 |  |
| audio | `snd_main.c` | 1,672 | 40 | 20 |  |
| image | `image_png.c` | 382 | 7 | 5 | libpng leaves with `longjmp`: needs a design first |
| image | `jpeg.c` | 793 | 13 | 7 | libjpeg leaves with `longjmp`: needs a design first |
| video-capture | `cl_video_libavw.c` | 286 | 17 | 1 |  |
| video-capture | `cl_video.c` | 567 | 34 | 7 |  |
`vid_null.c`, `thread_null.c`, `snd_null.c` and `sys_null.c` are the empty versions for dedicated servers and other targets.

## Dependencies that decide the order

- **Shared structures.** `cl`, `cls`, `sv`, `svs`, `host` and `r_refdef` are large, and most of the remaining files read and write them directly. Rust gets single values from them through `rust/bridge.c`, `bridge_common.c` and `bridge_sdl.c`. Files that mostly work with such a structure are expensive to replace before Rust owns it.
- **The three lists of functions for QuakeC** (`svvm_cmds.c`, `clvm_cmds.c`, `mvm_cmds.c`) need more than 240 names each. They come late, when what they call is Rust.
- **`console.c`, `common.c`, `cmd.c`, `host.c` and `sys_shared.c`** are used by 43 to 87 files each. Their interface to C has to stay until the end.
- **`Host_Error`** ([AGENTS.md](AGENTS.md#constraints-of-the-architecture)) stays a `longjmp` as long as C functions are between it and the frame.
- **Rust calls Rust directly** in a few places, so `DP_RUST` has to select both files. The makefile adds what is missing: `collision` for `model_alias` and parts of `model_brush`, and others. Look for it there before you add such a call.

## Decisions

Each one with its reason, so that it can be questioned.

| Decision | Reason | Price |
|---|---|---|
| Replace file by file inside the engine, instead of a new engine | The owner's order. Every step can be played and compared | The interface to C needs `unsafe` code until late |
| Logic in crates without `unsafe`, C signatures only in `dp-ffi` | The logic can be tested and read by itself, and stays when C goes | Data is sometimes converted at the border |
| One static library, one cargo feature for each file | A fault can be narrowed down by switching files off, and every file can go back to C | Many combinations. Only all, none and the memory systems are tested regularly |
| Compare with the original C functions, compiled into the tests under other names | Finds differences that playing never shows, bit for bit | Each file needs a made-up engine around it, in `rust/oracle/src/engine.c` |
| Demos are compared frame by frame in both builds | Finds wrong calls, which tests of single functions can't | Only reaches what the demos do |
| Bugs of C stay | Mods and servers depend on behaviour, and a comparison only means something if both do the same | The list of known bugs grows |
| The memory system asks the system's allocator for each block and keeps C's pools | No change for C code, tools such as AddressSanitizer work, small risk | No gain in speed: 3 to 4 nanoseconds more for a block, because more is counted |
| Diagnosis of memory is a build option (`DP_ALLOC_DIAG=1`) | Release builds pay only for counters | Two builds for one commit |
| One lock for the pools, none without threads | C did the same. Works with more threads later | The lock is held for each block |
| Large files in parts, with `#ifndef DP_RUST_...` in the C file | `model_brush.c` and `gl_rmain.c` are too large for one step | Lines in C files that go away when the file is complete |
| Rust's oldest version should be 1.85 | The first one with edition 2024, and Linux distributions have it | Newer functions of the library can't be used. One line does it anyway, see [HANDOFF.md](HANDOFF.md#outstanding) |
| C stays the default | Real graphics drivers, long games and other platforms aren't tested enough. [ROADMAP.md](rust/docs/ROADMAP.md) says when that changes | People have to ask for Rust |
| `BSDmakefile` keeps a list of its own | It exists upstream. It didn't work before the migration either | One more list to keep in step; `verify.py lists` checks it |

## Questions without an answer yet

1. **Who owns the shared structures?** Rust types with the layout of C, or access through functions, one structure at a time. This is needed before `cl_main.c`, and is the owner's decision.
2. **When does Rust become the default,** for each file or for all together, and when are C files removed?
3. **libpng and libjpeg** leave their functions with `longjmp`. Keep a small C layer, use other libraries, or write decoders in Rust? A new dependency is the owner's decision.
4. **Files that need the physics engine ODE** (`world.c`, off by default) stay in C. Is ODE still needed?
5. **Is the order by memory still right?** The most time in C now goes to the renderer and to sending entities, see [BENCHMARKS.md](BENCHMARKS.md).
