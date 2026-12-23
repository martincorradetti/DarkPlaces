# Known bugs in the original C code

Bugs found in the C code of DarkPlaces during the migration to Rust. They are recorded here and **not fixed**, neither in C nor in the Rust replacements.

- **What Rust does:** a replacement keeps the behaviour that players, mods and servers can observe, also when it is wrong. It does not reproduce undefined behaviour or accesses outside of memory; there it does something harmless, as described in each entry.
- **What was checked:** each entry says whether the bug was seen happening ("reproduced") or only found by reading the code. Proposed solutions haven't been applied, except where an entry says that one was tried in a scratch copy.
- **Line numbers** are those of this branch. Entries keep their number, new ones go to the end.

| # | Bug | Where | Effect | Checked | In Rust so far |
|---|---|---|---|---|---|
| [1](#1) | Setting defined in a header | `render.h` | Doesn't link with current GCC | Reproduced | Already changed, to be able to build |
| [2](#2) | Twelve QuakeC instructions in the wrong place | `prvm_execprogram.h` | Wrong results or a crash in some mods | Reproduced | Not migrated |
| [3](#3) | Dedicated server without a map | `sv_main.c` | Crash | Reproduced | Not migrated |
| [4](#4) | `-sessionid` cut off | `host.c` | Sessions can share a lock by mistake | Reproduced | Not migrated |
| [5](#5) | Large lights lose shadow culling | `gl_rsurf.c` | Slower | Reproduced | Not migrated |
| [6](#6) | Explosion shells not clipped | `r_explosion.c` | Shell starts inside walls | By reading | Not migrated |
| [7](#7) | Protocol DP3 | `sv_ents.c` | Nobody can join | Reproduced | Not migrated |
| [8](#8) | Protocol DP4 | `sv_ents4.c` | Server crashes when a client joins | Reproduced | Not migrated |
| [9](#9) | Long strings from the network | `com_msg.c` | One byte written too far | Reproduced in tests | Avoided |
| [10](#10) | Bones on dedicated servers | `model_alias.c` | Shots at models hit the wrong place | Reproduced | Same as C |
| [11](#11) | Per-player demos without the player's input | `sv_user.c` | Incomplete recordings | Found by the demo tests | Not migrated |
| [12](#12) | Edge directions of brushes overwritten | `collision.c` | Collisions with turned doors are slightly wrong | Reproduced | Same as C |
| [13](#13) | Box around a moving brush | `collision.c` | None, nothing calls it | Reproduced | Left out |
| [14](#14) | Triangle without a texture | `collision.c` | Possible crash | By reading | Avoided |
| [15](#15) | Planes that should be left out of a brush | `collision.c` | Extra work in each trace | Reproduced | Same as C |
| [16](#16) | Accesses outside of memory and endless loops in migrated files | several | Only with damaged or unusual data | Mostly by reading | Avoided |
| [17](#17) | Edges are moved, not only turned | `collision.c` | Collisions with turned doors are slightly wrong | Reproduced | Same as C |
| [18](#18) | `allsolid` is the wrong way round | `collision.c` | Mods can take a stuck object for a free one | Reproduced | Same as C |
| [19](#19) | `collision_debug_tracelineasbox` | `collision.c` | Lines miss objects | Reproduced | Same as C |
| [20](#20) | Cache for traces after it grows | `collision.c` | Some traces are done twice | Reproduced | Same as C |
| [21](#21) | Extremely large boxes | `world.c` | Mods don't find objects | Reproduced | Searches same as C, objects aren't lost |
| [22](#22) | `sv_areastats` and `cl_areastats` | `world.c` | Always show 0 nodes | Reproduced | Same as C |

## 1

**A header defines a setting instead of declaring it**

- **Location:** `render.h:526`, `cvar_t r_vis_bouncevis;`
- **Reproduce:** build the upstream version with GCC 10 or newer. The linker reports 92 duplicate symbols.
- **Solution:** `extern cvar_t r_vis_bouncevis;`
- **State:** the only entry that is already changed in C on this branch, because nothing could be built without it. The change came before the rule to leave the C code alone. So did two others that newer compilers and the strict build ask for: `fs.c` checks the result of `getcwd`, and `gl_rsurf.c` has a cast and moved declarations.

## 2

**Twelve QuakeC instructions use the wrong place in the jump table**

- **Location:** `prvm_execprogram.h:41`, the table `dispatchtable`. The empty place for instruction 204 is missing, so each later one is one place early. Only builds with GCC or Clang use the table.
- **Reproduce:** `python3 rust/tools/check_dispatch.py .` lists all twelve. Or run a mod that uses one of them.
  - `GLOAD_FNC`, `LE_U`, `LT_U` and `DIV_U` run a different instruction.
  - `BOUNDCHECK` and `GLOAD_V` jump to address zero. So do unknown instructions, because the loader turns them into `BOUNDCHECK`.
  - `RSHIFT_U` reads behind the table.
  - The other five are harmless, because their neighbours do the same.
- **Solution:** put a `NULL` back in place 204, and let the build check that the table has as many places as there are instructions.
- **State:** mods that only use the original instructions of Quake aren't affected.

## 3

**A dedicated server crashes without a map**

- **Location:** `sv_main.c:2549`, `SV_Frame`. It reads the QuakeC variable `intermission_running` without checking that a server program is loaded.
- **Reproduce:** start a dedicated server whose start map is missing, or enter `map doesnotexist` on a running one.
- **Solution:** check `sv.active` (or `prog->loaded`) before reading the variable.

## 4

**`-sessionid` is cut to seven characters**

- **Location:** `host.c:325`. `sizeof(buf)` is the size of a pointer, not of the memory behind it.
- **Reproduce:** start with `-sessionid abcdefghijkl` and enter `sessionid`. It is `.abcdef`.
- **Solution:** pass the size that was allocated, `strlen(sys.argv[i+1]) + 2`.

## 5

**Large lights lose shadow culling**

- **Location:** `gl_rsurf.c:1450-1469`, `R_Q1BSP_CallRecursiveGetLightInfo`. If the shadow tree runs out of nodes, the loop starts again with twice as many, but the surfaces already handled stay marked. The second tree then has nothing in it that casts shadows.
- **Reproduce:** a light with real-time shadows that reaches enough surfaces to need more than 4,096 nodes. Compare the surfaces counted for it with those when the tree starts with more nodes.
- **Solution:** clear `outnumleafs`, `outnumsurfaces` and the four `out...pvs` arrays before each new try, as is done after the loop.
- **State:** the picture is right, it only takes longer.

## 6

**Explosion shells aren't clipped where they start**

- **Location:** `r_explosion.c:193`, `R_NewExplosion`. The result for corner `j` is stored in `e->vert[i]`, where `i` is the number of the explosion.
- **Reproduce:** set `cl_particles_explosions_shell 1` and fire a rocket at a wall. Parts of the shell should start behind the wall. Not tried.
- **Solution:** `VectorCopy(trace.endpos, e->vert[j]);`

## 7

**Nobody can join a server with protocol DP3**

- **Location:** two places in `sv_ents.c`.
  - Lines 132-138, `EntityState_WriteFields`: angles are written with 16 bits, but the client reads 8 bits. By reading, DP1, DP2 and DP4 are affected too.
  - From line 216, `EntityFrame_AddFrame_Server`: it gets a list of pointers to entities, but copies the pointers and what follows them instead of the entities.
- **Reproduce:** `sv_protocolname DP3`, start a map and join. The client stops with "Bad server message".
- **Solution:** write 8 bits for those protocols, and copy the entities one by one through their pointers. With both changed in a scratch copy, a client joined and played the test map.

## 8

**A server with protocol DP4 crashes when a client joins**

- **Location:** `sv_ents4.c:64-67`, `EntityFrame4_WriteFrame`. After the search, `states[i]` is read even if `i` is already `numstates`.
- **Reproduce:** `sv_protocolname DP4`, start a map and join.
- **Solution:** check `i < numstates` first. That isn't enough: with it and the angles of [bug 7](#7) changed in a scratch copy, the server didn't crash but dropped the client with "Unknown message sent to the server". The cause of that is unknown.

## 9

**Long strings from the network write one byte too far**

- **Location:** `com_msg.c:347` and `358`, `MSG_ReadString` and `MSG_ReadString_len`. The check `l < maxstring` leaves no space for the zero at the end.
- **Reproduce:** send a string with at least as many characters as the receiving buffer has bytes. Most buffers have 16 KiB and messages can have 64 KiB, so either side of a connection can do this to the other. The differential test `com_msg` shows it with small buffers.
- **Solution:** `if (l + 1 < maxstring)`
- **In Rust:** the text ends one character earlier and stays inside the buffer.

## 10

**Dedicated servers place bones wrong**

- **Location:** `model_alias.c:36-38`. The settings `r_skeletal_debugtranslatex`, `y` and `z` are factors for the position of each bone, normally 1. They are marked `CF_CLIENT`, so a dedicated server doesn't register them (`cvar.c:605`), and they stay 0. All bones then sit at the model's origin.
- **Reproduce:** run the runtime test, `rust/smoke/smoke.py`. Of the same 300 shots with `MOVE_HITMODEL`, 13 hit the animated model on a dedicated server, and 41 when a client hosts the game.
- **Solution:** mark the three settings `CF_CLIENT | CF_SERVER`.
- **State:** frames other than the first are affected.
- **In Rust:** the same, since it reads the same settings.

## 11

**Per-player demos miss the player's input**

- **Location:** `sv_user.c:993`, `SV_ReadClientMessage`. With `sv_autodemo_perclient 2` the demo should also contain what the client sent, but `host_client->netconnection->message` is what the server is about to send.
- **Reproduce:** start a map with `+sv_autodemo_perclient 2`, play for some seconds and quit. Count the messages in the demo whose length has the bit `0x80000000` (`DEMOMSG_CLIENT_TO_SERVER`). In a game of 20 seconds, 1 of 1,284 messages had it, with 13 bytes. With the right buffer it was 1,277 of 2,560.
- **Effect:** if the server has something to send at that moment, it is stored as if the client had sent it.
- **Solution:** `SV_WriteDemoMessage(host_client, &sv_message, true);`

## 12

**The edge directions of brushes are overwritten**

- **Location:** `collision.c:383-384`, `Collision_NewBrushFromPlanes`. `edgedirs` and `elements` point at the same memory. The triangles are written last, so the edge directions become numbers close to zero.
- **Reproduce:** make a brush from the six planes of a box and one diagonal plane, then print `edgedirs`. They are values such as `1.4e-45` instead of directions with length 1. Reproduced with a small program around `collision.c`.
- **Effect:** tests of an edge against an edge don't work for such brushes. They only matter for objects of the map that are turned, such as doors, because everything else uses other planes. In the runtime test, a build with the solution gives different results for boxes that are traced against a turned copy of the map.
- **Solution:** `brush->elements = (int *)(brush->edgedirs + brush->numedgedirs);` This changes how players and objects collide with maps, so it needs a comparison with recorded demos, and maybe a setting.

## 13

**The box around a moving brush is too small**

- **Location:** `collision.c:1367`, `Collision_BoundingBoxOfBrushTraceSegment`. The upper corner is calculated with `min` instead of `max`.
- **Reproduce:** call it for a box from -16 to 16. It gives -17 to -15. Reproduced with a small program.
- **Solution:** use `max` for `maxs`, or remove the function: nothing calls it.
- **In Rust:** the function doesn't exist.

## 14

**A triangle without a texture can crash a trace**

- **Location:** `collision.c:1350`, `Collision_TraceLineTriangleFloat`. It reads `texture->currentmaterialflags`, while all other traces allow a missing texture.
- **Reproduce:** call it with `texture` set to `NULL`. Whether a loaded map can lead to that isn't known.
- **Solution:** `(texture ? texture->currentmaterialflags : 0)`, as in the others.
- **In Rust:** no texture counts as one without any special material.

## 15

**Planes without a face stay in a brush**

- **Location:** `collision.c`, `Collision_NewBrushFromPlanes`. A comment says that planes whose face was clipped away are left out, but they are kept.
- **Reproduce:** make a brush from the six planes of a box and a seventh one far outside. `numplanes` is 7. Reproduced with a small program.
- **Solution:** only add a plane once its face has at least three corners. Results of traces could change slightly, so compare them first.

## 16

**Undefined behaviour in files that are already migrated**

The C code accesses memory that isn't its own, never ends or crashes in these cases. The Rust versions don't. Unless noted, they were found by reading, and the engine isn't known to get there with undamaged files.

| Where | Reproduce | C | Rust | Solution for C |
|---|---|---|---|---|
| `com_infostring.c`, `InfoString_GetValue`, `InfoString_SetValue` | An info string that ends with an empty key or value | Can step past the end of the text | Stops at the end | Check for the end before each step |
| `filematch.c`, `matchpattern` | A pattern with many `*` and a long text that doesn't match | Can take practically forever | Time grows with the lengths of both | Go back only to the last `*` |
| `bih.c`, `BIH_GetTriangleListForBox` | A tree that ran out of nodes while it was built | Never returns | Stops at such a node | Children must come after their parent |
| `bih.c`, `BIH_Build` | No leafs | Reads outside of the list | Makes an empty root | Return early |
| `portals.c`, `Portal_Visibility` | An opening with over 256 corners, or over 1,024 planes | Writes outside of its buffers | Ignores the rest | Check the limits before writing |
| `svbsp.c`, `SVBSP_Init` | Space for fewer than three nodes | Writes outside of the list | Reports that space ran out | Check `maxnodes` |
| `curves.c` | A curved surface with an even number of rows or columns; the map loader rejects these | Reads past the end | Ignores the surface | Check the size in the functions too |
| `com_ents.c`, `EntityFrame_FetchFrame`, `EntityFrame_AckFrame` | A damaged history | Reads and writes outside of it | Limits the number of frames and entities | Check the numbers |
| `com_ents4.c`, `EntityFrame4_GetReferenceEntity` | A negative number | Reads before the list | Uses 0 | Check the number |
| `utf8lib.c`, `fromwtf8` (Windows) | A file name that isn't valid | Returns an error and leaves the text without an end; most callers don't check | Always ends the text | Write the zero before returning |
| `mod_skeletal_animatevertices_*.c` | A model that names bones or frames it doesn't have | Reads whatever is there | They have no influence, or no movement | Check them when the model is loaded |
| The same | A model with bones, but no vertex that follows one | Crash | Leaves the model unmoved | Check for missing weights |
| The same | `r_skeletal_debugbonecomponent -1` with `r_skeletal_debugbone` set to a bone | Writes before the matrix | Counts from the end | Limit the setting to 0 to 11 |
| `collision.c`, `Collision_NewBrushFromPlanes` | Planes that don't enclose anything and don't start with those of a box | Reads the box around the brush from whatever is behind it | The box is around the origin | Return early if there are no corners |
| The same | A face with more than 64 corners | Reads a few numbers beyond its buffer before giving up | Gives up | Check the number first |
| `world.c`, `World_UnlinkAll`, `World_LinkEdict` | A world without a map yet | Follows a null pointer | Nothing to remove; starts a new list | Check for null |
| `mathlib.c`, `LoopingFrameNumberFromDouble`, `noise4f`; `com_msg.c`, positions and angles | Numbers that don't fit in an `int` | Undefined | The nearest number that fits, some value, and what C does on x86 | Limit the number before converting |

What the Rust versions do differently is also listed in [PROGRESS.md](rust/docs/PROGRESS.md#intended-differences-from-c), together with differences that don't come from bugs.

## 17

**The edges of a turned box are moved as well**

- **Location:** `collision.c:1425`, `Collision_TransformBrush`. Directions of edges are transformed with `Matrix4x4_Transform`, which adds the position. They should only be turned.
- **Reproduce:** transform the brush of a box with a matrix that only moves it by 500 units. The first two edges become (501, 0, 0) and (500, 1, 0) instead of (1, 0, 0) and (0, 1, 0). Reproduced with a small program.
- **Effect:** the same as [bug 12](#12): it matters when boxes collide with turned objects of the map. The further such an object is from the origin, the more wrong the edges are. In the runtime test, a build that leaves the edges as they were gives different results.
- **Solution:** `Matrix4x4_Transform3x3`. Fix it together with bug 12 and compare how things move.

## 18

**`allsolid` is set when something gets out, instead of when it stays in**

- **Location:** `collision.c:746` and `897`, `if (leavefrac < 1) trace->allsolid = true;` in `Collision_TraceBrushBrushFloat` and `Collision_TraceLineBrushFloat`. `leavefrac` is less than 1 if the movement leaves the brush.
- **Reproduce:** start a box inside of a larger one. If it moves 5 units and stays inside, `allsolid` is 0. If it moves 100 units and leaves, `allsolid` is 1. Reproduced with a small program.
- **Effect:** `trace_allsolid` in QuakeC, and the engine's own checks for stuck objects, on maps and models that consist of brushes. Maps in the format of Quake 1 use other code for the world.
- **Solution:** `if (leavefrac >= 1)`. Games may rely on what they get now, so this needs tests with real games.

## 19

**With `collision_debug_tracelineasbox 1`, lines miss objects**

- **Location:** `collision.c:779`, `Collision_TraceLineBrushFloat`, together with `Collision_ClipTrace_Box` in `model_brush.c:1053`. The setting uses the code for boxes, which needs the corners of the brush. `Collision_ClipTrace_Box` passes a brush without corners.
- **Reproduce:** trace a line through the box of an object. It hits with the setting at 0 and passes through with 1. Reproduced with a small program.
- **Solution:** use the planes' own distances if a brush has no corners, or remove the setting, which is only for tests.

## 20

**A trace is done twice after its cache has grown**

- **Location:** `collision.c:1676-1682`, `Collision_Cache_Lookup`. The place in the table is calculated for its old size. If the table then grows, the new entry goes to a place where later searches don't look.
- **Reproduce:** look up 128 different traces in one frame, then the last one again. The 128th makes the table grow from 128 to 256 places. Out of 1,000 attempts with different coordinates, the second search missed it 477 times. It misses if the place differs between the two sizes, which is about half of the time. Reproduced with a small program.
- **Effect:** only a little time.
- **Solution:** calculate `hashindex` again after `Collision_Cache_Reset(false)`.

## 21

**Searching an extremely large box doesn't find anything in the grid**

- **Location:** `world.c:213-219`, `World_EntitiesInBox`, and `world.c:292-296`, `World_LinkEdict_AreaGrid`. The number of a grid cell is converted to `int` before it is limited to the grid. A number beyond 2^31 becomes the lowest one on x86. In C this is undefined.
- **Reproduce:** three objects in a small map, one of them 10^12 units long. A search of 10^9 units around them finds all three. A search of 10^12 units finds two: only those that are too large for the grid. Reproduced with a small program. With the default setting, the limit is about 2.7 * 10^11 units.
- **Effect:** a mod that calls `findradius` with such a number, to get everything, gets almost nothing. The other way round, an object that begins inside of the grid and ends that far away can be left out of all lists, so nothing finds or hits it. That depends on the compiler: in the same test, GCC 13 on Linux kept an object that GCC 16 on Windows lost.
- **Solution:** limit the numbers to the range from -1 to `AREA_GRID` before converting them.
- **In Rust:** searches give the same as C on x86. Objects are never lost, but go to the list of those that are too large for the grid.

## 22

**`sv_areastats` and `cl_areastats` always show 0 nodes**

- **Location:** `world.c:104`, `World_PrintAreaStats`. It prints `areagrid_stats_nodechecks`, but nothing counts there.
- **Reproduce:** `sv_areastats` on a running server: `1670 calls 0 nodes (0.000000 per call)`. If there were no calls yet, it divides by zero and prints `-nan`.
- **Solution:** add the number of cells in `World_EntitiesInBox`, or remove it from the message.

## Not a bug in the engine

`BSDmakefile` can't be used at the moment, because `makefile.inc` contains conditions that only GNU make understands.
