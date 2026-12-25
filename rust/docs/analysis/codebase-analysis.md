# DarkPlaces codebase analysis

Reference: `DarkPlacesEngine/darkplaces`, commit `6d754e4372fea51fd97689231ecd2ebcbb4c9ad7` (2026-11-05).
File and line references below are to that commit, which `rust-migration` branched from.

## What this analysis covers

- **Every C source and header file** (243) was measured, assigned to a subsystem and scanned by script for functions, cvars, commands, builtins and opcodes.
- **Every compiled object** in the Linux client (114) and dedicated server (104) went into a dependency graph built from real linker symbols, not from `#include` lines.
- **Read by hand, in part:** host startup and frame loop, server frame and physics loop, filesystem search and pack loading, progs loading and the interpreter, brush collision, the packet layer, message encoding, protocol tables, the model loader table and the render frame order.
- **Not read line by line:** most of the renderer (`gl_rmain.c`, `r_shadow.c`), BSP loader bodies, client parsing, particles, menu, crypto handshake and builtin bodies. Each needs a close read before it is migrated.

The cvar and command tables were checked against the running engine. Every cvar and command it listed is in the tables. No game data is available here, so the only map the engine has run is the generated one in `rust/smoke`.

## Size

| Subsystem | Files | Lines | Code lines | Functions |
|---|---:|---:|---:|---:|
| render | 31 | 35,314 | 29,583 | 537 |
| client (incl. menu, HUD, particles) | 27 | 32,085 | 25,020 | 587 |
| script-vm (QuakeC) | 18 | 29,173 | 22,222 | 688 |
| model (incl. BSP loaders) | 26 | 22,818 | 18,550 | 261 |
| base (console, cvars, commands, memory, strings) | 30 | 16,600 | 12,042 | 351 |
| network | 13 | 13,153 | 10,429 | 217 |
| server | 13 | 10,640 | 7,932 | 149 |
| collision-physics | 11 | 10,297 | 7,208 | 127 |
| platform | 20 | 7,854 | 6,292 | 248 |
| audio | 13 | 5,663 | 3,831 | 119 |
| math | 15 | 5,605 | 4,327 | 140 |
| filesystem | 5 | 5,028 | 3,374 | 97 |
| video-capture (and playback) | 13 | 4,554 | 3,599 | 108 |
| image | 8 | 4,334 | 3,411 | 74 |
| **Total** | **243** | **203,118** | **157,820** | **3,703** |

"Code lines" excludes comments and blanks. The subsystem split is mine; upstream is one flat directory. Per-file figures are in `data/files.csv`.

## The main structural finding

**The engine is effectively one module.** In the client, 108 of 114 object files sit in a single dependency cycle. Only `bih`, `com_crc16`, `curves`, `mdfour`, `polygon` and `svbsp` stand outside it. In the dedicated server the cycle holds 95 of 104. At subsystem level, 122 of 182 possible directed links exist.

The object files can still be replaced one at a time, because a Rust library can call back into C and C into it. What the cycle decides is the order, and where Rust code needs C state handed to it. Cargo doesn't allow cycles between crates, so each link below has to be cut on the Rust side when both ends have moved. The cycles have a few recurring causes:

| Cause | Example | Way out in Rust |
|---|---|---|
| Global state read from low layers | `fs.c` reads `cls` and `sv`; `collision-physics` reads `cl` and `r_refdef` | Pass the value in, or return a result the caller acts on |
| Low layer calling up | `fs.c` calls `CL_Disconnect` and `S_UnloadAllSounds_f` when the game directory changes | Return an event that the host handles |
| Logging and allocation everywhere | `math` needs `Con_Printf` and the memory pools from `base`, and nothing else | A logging facade; ordinary Rust ownership |
| Models carrying their own renderer | `model_t` holds function pointers for draw, trace and visibility | Parsed data in one crate; tracing and drawing in others |
| A dedicated server that contains the client | The server binary links the renderer, particles and HUD | Separate server and client crates |

The complete symbol lists behind each link are in `data/subsystem_deps.csv` and `data/object_deps_*.csv`.

## Migration order

`data/migration_order.csv` ranks all 118 C files in either binary by how many engine symbols each one needs, leaving out logging, allocation, string and cvar plumbing, which Rust can get through one small interface. `rust/tools/migration_order.py` generates it.

| Engine symbols needed | Files | Code lines | Share of code |
|---|---:|---:|---:|
| None | 14 | 2,890 | 2% |
| At most 5 | 30 | 13,024 | 9% |
| At most 20 | 67 | 29,321 | 21% |
| Any number | 118 | 138,471 | 100% |

So the self-contained start is real but small. Most of the code is in files that need more than 20 engine symbols, and the most widely needed ones include the shared `cls`, `cl`, `host`, `sv` and `r_refdef` structures. Those files can only move after the structures they share have a defined owner.

What the first candidates own and touch:

| File | Memory and state | Watch for |
|---|---|---|
| `com_crc16`, `mdfour`, `polygon` | None; callers own every buffer | Migrated |
| `curves` | None; callers own the buffers | Migrated |
| `bih` | Caller allocates; nodes and leafs are shared with C code that walks them | Migrated |
| `svbsp` | Caller allocates the node array | Migrated. Has its own polygon splitter, which rounds differently from the one in `polygon` |
| `mathlib` | Constant tables; callers own the random seed | Migrated. Used by 30 files; many functions are inline macros in `mathlib.h`, which stay in C |
| `matrixlib` | None; callers own the matrices, and sometimes pass the same one as input and output | Migrated. Used by 29 files. More than half of the C file is a variant for another memory layout that no build uses |
| `filematch` | Lists of strings from the zone memory pool, which C code reads directly | Migrated. Its own listing of directories for Windows and Unix, now from Rust's standard library |
| `portals` | Reads the loaded map; callers own the lists and bit sets for the results | Migrated. Only used if `mod_bsp_portalize` is on (off by default). The first file that needs the layout of `model_t`, which is in `dp-ffi/src/model.rs` and compared with the C headers by the oracle |
| `mod_skeletal_animatevertices_generic`, `mod_skeletal_animatevertices_sse` | One buffer for all models, which belongs to `model_alias.c` | Migrated. Calculates the poses of bones itself instead of calling `model_alias.c`. Both files share one Rust version, since they gave the same results already |
| `utf8lib` | None; callers own the text. The setting `utf8_enable` belongs to this file, and C code reads and changes it | Migrated. Reading characters without UTF-8 is a macro in `utf8lib.h`, which stays in C |
| `hmac` | A temporary buffer, no longer from `tempmempool` | Migrated |
| `fractalnoise` | A table of random values, made on first use | Migrated. Draws from the C library's `rand`, whose sequence the whole engine shares |
| `collision` | Brushes from the zone memory, which C code reads directly; a cache of traces; nine settings | Migrated. Calls the trace functions of `model_t`. Some callers pass brushes that are only partly filled in |
| `world` | The lists of the grid go through memory of C code: `world_t`, and the engine's part of each QuakeC entity | Migrated, without the physics engine ODE. The first file that needs the layout of `prvm_prog_t`, which is in `dp-ffi/src/program.rs` |
| `com_infostring` | Edits caller buffers in place | Migrated |
| `com_ents` | One block of 36 MB per client, from a memory pool. Callers reach into it and fetch frames into the same block | Migrated. Only for protocols DP1 to DP3 |
| `com_ents4` | Growing arrays in the memory pool of the caller, who may free the whole pool instead of calling it | Migrated. Only for protocol DP4 |
| `com_msg` | Callers own the messages. Making room can leave the frame with `longjmp` | Migrated. Used by 43 files; reading single bytes is a macro in `common.h`, which stays in C |
| `protocol` | `defaultstate`, which other C files copy | Migrated. The first file that needs parts of `server_t`, `client_t` and `netconn_t`, which are in `dp-ffi/src/server.rs` |
| `sv_ents_nq` | None; reads the server's program and what each client was told about an object at first | Migrated. Making room can leave the frame with `longjmp` |
| `sv_ents` | Lists in `sv` of what the current client sees; the history of frames belongs to `client_t` | Migrated. `sv_send.c`, still in C, decides what is seen. Code of the game runs in between. `rust/bridge_common.c` tells it where the lists are |
| `sv_ents4` | One block per client, which belongs to `com_ents4` | Migrated. Only for protocol DP4, which nobody can join |
| `palette` | 20 tables that other C files read | Migrated. Registers a function that runs again when the renderer restarts |
| `model_sprite` | Models in the memory pool of each one, which `gl_rmain.c` and `r_sprites.c` read | Migrated. Reads files that players download |
| `wad` | `gfx.wad` and a list of open archives | Migrated. Reads files that players download. Textures are returned in memory that the caller frees |
| `meshqueue` | A queue for each frame, now in Rust's memory | Migrated. Calls the functions that draw, which may leave with `longjmp` |
| `snd_wav` | One block for each sound, which `snd_main.c` frees through a function pointer | Migrated. The first file that only the client has. Reads files that players download |
| `snd_mem` | Buffers for mixed sound in the pool of the sounds | Migrated. `rust/bridge.c` loads music modules, if the engine is built with support for them |
| `snd_mix` | Buffers and the state of two filters. Runs in the audio library's thread, or in the main one for videos | Migrated. `rust/bridge.c` tells it what it needs from `cl` and `cls` |
| `snd_sdl` | The ring, which `snd_main.c` and `snd_mix.c` use, too | Migrated. The audio library's thread asks for sound while it holds the library's lock. `rust/bridge_sdl.c` opens the device |
| `sv_move` | None; changes the entities of the server's program | Migrated. Telling the others that a monster moved can run code of the game, which changes anything or leaves with `longjmp` |
| `phys` | None; changes the places of entities of the server's and the client's program | Migrated. `rust/bridge_common.c` tells it what it needs from `sv` and `cl` |
| `sv_ents_csqc` | What each client was told, a part of `client_t` | Migrated. The game writes the updates itself, so its code runs in between. `rust/bridge_common.c` tells it the client and the number of players |
| `cl_ents_nq` | None; changes the entities in `cl`, which move in memory when there are more | Migrated. `rust/bridge_common.c` tells it where they are |
| `sv_ents5` | One block per client and one for its entities, which grows, from the memory pool of the server. `sv_main.c` and `sv_ents.c` read the number of the last frame | Migrated. The bones of skeletons belong to the game, which can free them |
| `cl_ents` | One block with the history, in the memory pool of the level; `cl` has the pointer. Changes the entities in `cl` | Migrated. Shares `History` with `com_ents`. |
| `cl_ents4` | One block with the history, in the memory pool of the level; `cl` has the pointer. Changes the entities in `cl` | Migrated. Shares `Database` with `com_ents4`. |
| `cl_ents5` | Skeletons for the level, in its memory pool; `cl` has the pointer. Changes the entities in `cl` | Migrated. `rust/bridge_common.c` tells it where everything is |
| `cl_ents_qw` | 64 snapshots, in the memory pool of the level; `cl` has the pointer. Changes the entities and the view of the player in `cl` | Migrated. `rust/bridge_common.c` tells it where everything is |
| `com_game` | A table and ten variables, which other files read directly. `fs.c` writes to `com_modname` | Migrated. `rust/bridge_common.c` tells it if the engine was built for one game |
| `r_modules` | A list of the parts of the renderer, now in Rust's memory | Migrated. Calls functions of these parts, which may use the list or leave with `longjmp` |
| `r_lightning` | One texture. Registers a part of the renderer | Migrated. Adds its triangles to a mesh of the scene, which `rust/bridge_common.c` tells it |
| `r_explosion` | 64 shells and one texture, now in Rust's memory. Registers a part of the renderer | Migrated. The queue of transparent surfaces calls it back. `rust/bridge_common.c` tells it the time of the client |
| `r_sprites` | Nothing of its own | Migrated. The queue of transparent surfaces calls it back. `rust/bridge_common.c` tells it the view and what it needs from the entity |
| `r_sky` | Six textures and the name of the sky, now in Rust's memory. `gl_rmain.c` reads and writes two of its variables. Registers a part of the renderer | Migrated. `rust/bridge_common.c` tells it the view and the textures of the map |
| `r_stats` | The settings and the text. The statistics stay in `r_refdef`, where all of the renderer writes to them, and the data of the graph in `cls` | Migrated. `rust/bridge_common.c` tells it where they are |
| `dpvsimpledecode` | One block for each video, which `cl_video.c` holds and frees through function pointers | Migrated. Plays the sound of the video through `snd_main.c` |
| `taskqueue` | The queue and the threads. The tasks belong to those who add them, such as `r_shadow.c` | Migrated. Rust only has pointers to the tasks, because other threads change them |
| `thread_sdl` | Nothing of its own | Migrated. The engine only has pointers to SDL's threads and mutexes. `rust/bridge_sdl.c` starts the threads |
| `cvar` | The list of settings, their texts, and the places of their values in the QuakeC programs | Migrated. Each setting stays a C structure, because every file of the engine has some |
| `prvm_exec` | The state of a running program: its statements, variables, stack and statistics, which `prvm_edict` allocates | Migrated. C code still has the functions of the engine for programs |
| `csprogs` | How the entities of the client's program are drawn (`entity_render_t`), and the program from a demo, which C code allocates | Migrated. `rust/bridge_common.c` tells it where the client has everything. The functions that the program can call (`clvm_cmds.c`) are still in C |
| `model_brush`, traces | Trees, brushes and triangles of a model, which the rest of the file and `model_shared.c` build, and a cache for movements against curves | Migrated as a part of the file. The loaders and the traces of Quake 1 maps are still in C |
| `model_brush`, places | The tree, leafs, visibility data and light grid of a map, which the loaders build | Migrated as a part of the file. `Bridge_MemorySize` tells how large a buffer from C is |
| `prvm_edict`, texts | The lists of texts and the buffer for temporary ones in `prvm_prog_t`. The search for unused texts, in the same file, uses them, too | Migrated. The tests of all other files use the Rust version |
| `prvm_edict`, loader | The three programs, `prvm_prog_list`, and the settings of the virtual machine. Everything that belongs to a program is in its memory pool | Migrated. C code calls it from `sv_main.c`, `csprogs.c` and `menu.c`. `rust/bridge_common.c` tells it the time and the settings |
| `prvm_edict`, entities | The entities of a program and its variables, which many C files read directly | Migrated. `rust/bridge_common.c` tells it the words of a command, and the time |
| `zone` | All pools and blocks of the engine's memory, the lock for them, and their settings | Migrated, `DP_ALLOC` chooses it separately. How blocks look in memory stays the same, because a pool of C code is freed by Rust. The memory comes from C's `malloc` |
| `sv_save` | Nothing of its own. Reads and changes the whole state of the game | Migrated. Reading words and lists of texts are still in C. Errors leave with `longjmp`. `rust/bridge_common.c` tells it what is saved |
| `cap_avi` | The state of a recorded video is in `cls.capturevideo`, with memory for the index | Migrated. `cl_screen.c` calls it through function pointers. `rust/bridge.c` tells it where the state is |
| `cap_ogg` | The functions of four libraries, and 10 settings. The state of a recorded video is in `cls.capturevideo` | Migrated. Shares `Bridge_Recording` with `cap_avi`, and the structures of libvorbis with `snd_ogg` |
| `snd_xmp` | The functions of libxmp, and what the engine mixes | Migrated. The sounds belong to `snd_main.c` |
| `cl_collision` | Nothing but settings. Reads the entities, players and models in `cl`, and the world of the client's program | Migrated. The traces of models are still in C, and may leave with `longjmp`. Lights trace in other threads, too. `rust/bridge_common.c` tells it where everything is |
| `sv_demo` | Nothing of its own. The file and its state belong to each player on the server | Migrated |
| `cl_demo` | The results of `timedemo`. Everything else is in `cls` and `cl` | Migrated. `rust/bridge_common.c` tells it where the state is |
| `snd_ogg` | The library's functions, and the state of each sound and channel that uses it | Migrated. The library calls back to read the file in memory |
| `cd_shared` | Which track or list is played, other names for tracks, and 42 settings | Migrated. The sounds belong to `snd_main.c`, which it only knows by the number of their channel |

## How a frame runs

`Host_Frame` (`host.c:619`) runs, in order: background tasks, sockets, log flush, downloads, input events, console command buffer, **server frame, client frame**.

The server frame (`sv_main.c:2527`) reads packets, then runs `SV_Physics` in steps of `sys_ticrate`, then sends to clients. Time is capped at 100 ms per frame.

`SV_Physics` (`sv_phys.c:3013`) runs QuakeC `StartFrame`, then client entities in slot order, then all other entities **in ascending entity number**, then `EndFrame`, and only then advances time. Think functions can run several times per frame, up to 128. Mods depend on this order, so entity updates cannot be run in parallel or grouped by type.

Threads are used for an optional server thread (guarded by one mutex) and a task queue whose only user is the bounce-grid lighting.

## Compatibility surface

| Item | Count | Table |
|---|---:|---|
| Console variables | 1,461 names in source; the test builds registered 310 (server) and 1,377 (client), including aliases | `data/cvars.csv` |
| Console commands | 317 | `data/commands.csv` |
| QuakeC builtins | 260 server, 315 client, 243 menu; 468 distinct functions | `data/builtins.csv` |
| QuakeC opcodes | 155, numbered 0–228 with gaps | `data/opcodes.csv` |
| Advertised extensions | 222 | `data/extensions.csv` |
| Network protocols | 15 | `protocol.c` |
| Game modes | 38, chosen by executable name or command line | `com_game.c` |

Cvar **defaults** are part of the interface. For example, the `sv_gameplayfix_*` family decides whether original Quake quirks are kept.

### File formats

- **Archives:** PAK (56-byte names, 64-byte entries), PK3/DPK/OBB (ZIP, stored or deflate), and `.pk3dir`/`.dpkdir` folders treated as archives.
- **Maps:** Quake (29), Half-Life (30), BSP2, 2PSB, Quake 2 (38), Quake 3 (46), Quake Live (47) and version 48. The loader table also lists Valve VBSP, which stops with "not yet fully implemented" unless a test cvar is set, and `.map`, which always stops with "not yet implemented". Neither is a compatibility requirement.
- **Models:** MDL, MD2, MD3, SPR, SP2, ZYM, DPM, PSK, IQM, OBJ.
- **Images:** TGA, PNG, JPEG, PCX, WAL, LMP, plus DDS for textures. Search order differs by use and by game mode.
- **Sound:** WAV, Ogg Vorbis, tracker modules through libxmp.
- **Saves:** text, version 5, Quake-compatible, with DarkPlaces additions inside a trailing comment block.
- **Progs:** version 6, and partial support for the FTEQW 16-bit and 32-bit variants of version 7.

### Rules that are easy to break

1. **File search order.** Within a directory, packs are sorted without regard to case. All PAKs are added first, then PK3-type packs, then loose files. Later additions win, so loose files beat PK3 and PK3 beats PAK. The user directory is added after the base directory.
2. **Path safety.** `FS_CheckNastyPath` rejects backslashes, colons, `//`, `..`, leading `/`, `./` and `/.`. QuakeC can reach this code, so it is a security boundary.
3. **Float precision.** Vectors are 32-bit floats, but trace fractions, trace end positions and square roots use 64-bit. The makefile disables AVX because it "causes subtle bugs in Xonotic QC physics". Rust code must use the same widths at the same points, and must not let fused multiply-add in.
4. **QuakeC values are untyped 32-bit words.** `if` tests the raw bits with the sign bit masked, so negative zero is false. Any other non-zero bit pattern is true. Dividing by zero warns and gives infinity or NaN unless `prvm_gameplayfix_div0is0` is set.
5. **QuakeC limits.** 1,024 call levels, 16,384 local slots, and 10,000,000 jumps before the runaway check.
6. **Coordinates on the wire depend on protocol.** Quake, QuakeWorld and Nehahra variants use 13.3 fixed point; DP2–DP4 use 16-bit integers; DP1 and DP5 onwards use floats. Angles are 8-bit up to DP4 and 16-bit from DP5. The default hosting protocol is DP7.
7. **Mixed byte order.** Classic Quake packet headers are big-endian and QuakeWorld headers little-endian. Message contents are little-endian.
8. **Four server entity encoders** exist (Quake, DP1–DP3, DP4, DP5 onwards), with a fifth decoder on the client for QuakeWorld. Each needs its own byte-level tests.
9. **Collision constants.** Impact nudge 1/32, move extension 16, edge cross-product minimum 1/4194304. Small changes alter where players get stuck.

## Data layout opportunities

Sizes measured in the 64-bit client build:

| Structure | Bytes | Observation |
|---|---:|---|
| `client_t` | 775,024 | Large message buffers inline with per-frame fields |
| `server_t` | 9,723,432 | Precache name tables inline with simulation state |
| `world_t` | 393,536 | 128×128 grid of linked-list heads |
| `texture_t` | 1,096 | Material state and per-frame state mixed; collision reads it for flags |
| `entity_render_t` | 808 | Culling needs only a small part |
| `bih_node_t` | 60 | Just under a cache line; upstream notes it could shrink |
| `msurface_t` | 96 | Drawing, lighting and decal fields mixed |

QuakeC entity fields are already one contiguous array indexed by entity and field. That is visible to mods through field offsets and should be kept, with engine-only state in separate arrays.

These are leads, not proven gains. Each needs a benchmark before and after.

## Defects found upstream

These matter because "compatible" has to be decided case by case. They are listed in [KNOWN_BUGS.md](../../../KNOWN_BUGS.md), with location, steps to reproduce and a proposed solution. They aren't fixed on this branch, except the first one, without which nothing links.

## Licensing

- `COPYING` is GPL version 2, and file headers that name a licence say "version 2 of the License, or (at your option) any later version".
- 112 files have no licence notice of their own. They are treated as GPL under the repository's `COPYING`.
- Exceptions to carry forward: `convex` (MIT-style, notice must be kept), the Unicode tables in `utf8lib.c` (Unicode licence, notice must be kept; it is in `dp-text/src/case.rs` too), and `bih`, `curves`, `lhnet`, `polygon`, `svbsp` (public domain).
- A port that follows this source closely is a derived work, so **the Rust code has to be GPL-2.0-or-later**, with the id Software and DarkPlaces copyright lines kept in ported files.
- Each Rust dependency needs a GPL-compatible licence. Apache-2.0-only crates are compatible with GPL version 3 but not version 2, so they would restrict the "or later" choice.

This is a reading of the files, not legal advice.

## External libraries

On Linux, SDL2, libjpeg and zlib are linked. These are loaded at run time if present: libpng, libcurl, FreeType, Vorbis/Theora/Ogg, libxmp, libavcodec, `d0_blind_id` and `d0_rijndael` (encrypted connections and player identity). The ODE physics library is a build option that was off in the builds analysed here.

`d0_blind_id` is the one to plan for: joining authenticated Xonotic servers needs the same protocol, and it lives in a separate library.

## Risks

| Risk | Why | Plan |
|---|---|---|
| Physics drift | Tiny float differences change gameplay | Bit-for-bit comparison of each function, and traces compared in the running engine |
| Shared global structures | Rust can't hold references to state that C may change at any time | Pass values in; move a structure's owner before the code that depends on it |
| C errors that skip Rust | `Host_Error` uses `longjmp`, which must not jump over Rust frames that own something | Migrated code returns errors, and its C caller reports them |
| Slower than C without notice | GCC and LLVM optimize differently: the first Rust MD4 was 30% slower than the C | Benchmark every migration against the original |
| No game data or GPU here | Only generated content and the dedicated server run in this environment | Real games and the client need checking on a real machine before a C file is removed |
