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
| `com_infostring` | Edits caller buffers in place | Migrated |
| `com_ents` | One block of 36 MB per client, from a memory pool. Callers reach into it and fetch frames into the same block | Migrated. Only for protocols DP1 to DP3 |
| `com_ents4` | Growing arrays in the memory pool of the caller, who may free the whole pool instead of calling it | Migrated. Only for protocol DP4 |
| `com_msg` | Callers own the messages. Making room can leave the frame with `longjmp` | Migrated. Used by 43 files; reading single bytes is a macro in `common.h`, which stays in C |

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

These matter because "compatible" has to be decided case by case. All but the sixth and the ninth were checked against the built binary or the build itself; those two were found by reading the code.

1. **HEAD does not link with current GCC.** `render.h:526` defines `r_vis_bouncevis` instead of declaring it `extern`, giving 92 duplicate-symbol errors. One added word fixes it. Your fork is at the same commit and has the same problem. The analysis builds used that one-word fix in a scratch copy.
2. **Twelve QuakeC opcodes use the wrong dispatch slot** in GCC and Clang builds. The jump table in `prvm_execprogram.h` lost the empty slot for opcode 204, so every later entry is one place early.
   - Five are harmless, because neighbouring opcodes share a handler.
   - `GLOAD_FNC`, `LE_U`, `LT_U` and `DIV_U` run the wrong instruction.
   - `BOUNDCHECK` and `GLOAD_V` jump to a null address.
   - `RSHIFT_U` reads past the end of the table.
   - Unknown opcodes are rewritten to `BOUNDCHECK` at load, so they hit the null address as well.
   - Mods that use only the original Quake opcodes are unaffected.
3. **The dedicated server crashes when started without its start map.** `SV_Frame` reads a QuakeC global before checking that a program is loaded (`sv_main.c:2549`). The same happens when a running server is told to change to a map that doesn't exist.
4. **`-sessionid` is cut to 7 characters including the dot.** `host.c:325` uses the size of a pointer as the buffer size. `-sessionid abcdefghijkl` produces `.abcdef`.
5. **Large lights lose shadow culling.** When the shadow tree runs out of nodes, `R_Q1BSP_CallRecursiveGetLightInfo` in `gl_rsurf.c` starts again with twice as many. It doesn't clear the list of surfaces already handled, so the second tree has no occluders. The light then looks right but processes surfaces that it can't reach.
6. **Explosion shells aren't clipped where they start.** `R_NewExplosion` in `r_explosion.c` traces from the centre to each corner of the shell, but stores the result under the number of the explosion instead of the corner. Shells are off by default (`cl_particles_explosions_shell`).
7. **Servers with protocol DP3 can't be joined** (`sv_protocolname DP3`; the default is DP7). The client stops with "Bad server message". There are two causes. With both corrected in a scratch copy, a client joined and played the test map without errors.
   - `EntityState_WriteFields` in `sv_ents.c` writes angles with 16 bits unless the entity is marked as low precision. The client reads 8 bits. By reading, DP1, DP2 and DP4 are affected too.
   - `EntityFrame_AddFrame_Server` in `sv_ents.c` gets a list of pointers to entities, but copies the pointers themselves into the history, and then whatever is behind them. With only the first cause corrected, the client joins but is told to remove entities that don't exist.
8. **A server with protocol DP4 crashes when a client joins.** `EntityFrame4_WriteFrame` in `sv_ents4.c` reads the entry after the last one in the list of entities. With that corrected as well as the angles, the server doesn't crash, but it drops the client with "Unknown message sent to the server". That cause wasn't looked for.
9. **Long strings from the network write one byte too far.** `MSG_ReadString` and `MSG_ReadString_len` in `com_msg.c` store the terminator behind the buffer if a string has at least as many characters as the buffer has bytes. Most callers use buffers of 16 KiB, but messages can have 64 KiB, so a server or client could do this to the other side. The byte is always 0 in the end. The Rust version doesn't do it.
10. **Dedicated servers get the shape of models with bones wrong.** The settings `r_skeletal_debugtranslatex`, `y` and `z` in `model_alias.c`, factors for the position of each bone, are marked as only for clients. A dedicated server doesn't register them, so they stay 0 instead of 1, and all bones end up at the model's origin. Shots at the model itself (`MOVE_HITMODEL`) then miss or hit in the wrong place. In the runtime test, 13 of 300 shots hit the test model on a dedicated server, and 41 of the same 300 when a client hosts the game. Only frames other than the first are affected. The Rust version uses the same settings and does the same.

The first is fixed on this branch. The others are still there: they are C bugs independent of the migration.

The progs loader also carries upstream TODO notes about unchecked header fields and offsets. A Rust loader has to validate all of them, since servers can send client progs to players.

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
