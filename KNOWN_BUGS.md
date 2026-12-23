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
| [8](#8) | Protocol DP4 | `sv_ents4.c` | Server crashes when a client joins | Reproduced | Avoided |
| [9](#9) | Long strings from the network | `com_msg.c` | One byte written too far | Reproduced | Avoided |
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
| [21](#21) | Extremely large boxes | `world.c` | Mods don't find objects | Reproduced | Avoided |
| [22](#22) | `sv_areastats` and `cl_areastats` | `world.c` | Always show 0 nodes | Reproduced | Same as C |
| [23](#23) | Point traces in Quake 1 maps | `model_brush.c` | Mods and the engine aren't told that a point is in a wall | By reading | Not migrated |
| [24](#24) | Protocol changes at a level change | `sv_main.c` | Server crashes | Reproduced | Not migrated |
| [25](#25) | Messages from before a protocol change | `sv_user.c` | Players are dropped | Reproduced | Not migrated |
| [26](#26) | Frames and models over 255 that become small | `sv_ents_nq.c` | Wrong animation or model with old protocols | Partly reproduced | Same as C |
| [27](#27) | More objects than fit in a message | `sv_ents_nq.c` | Some are never visible with old protocols | By reading | Same as C |
| [28](#28) | Damaged WAD files | `wad.c` | **Writes and reads outside of memory; a downloaded file decides what is written** | Reproduced | Avoided |
| [29](#29) | WAD files on dedicated servers | `wad.c` | Server stops when it loads some Half-Life maps | Reproduced | Avoided |
| [30](#30) | `-texgamma` and two others as the last argument | `palette.c` | Crash at the start | Reproduced | Avoided |
| [31](#31) | Images that aren't freed | several | A little memory is lost | Partly reproduced | Mostly the same as C |
| [32](#32) | WAD files are opened again for each map | `wad.c` | More open files and memory over time | By reading | Same as C |
| [33](#33) | Undefined calculations | `meshqueue.c`, `wad.c` | None on common machines | By reading | Avoided |
| [34](#34) | Damaged WAV files | `snd_wav.c` | **Crash, or reads outside of memory, by a downloaded file** | Reproduced | Avoided |
| [35](#35) | WAV files with 24 or 32 bits | `snd_wav.c` | Noise | Reproduced | Same as C |
| [36](#36) | Two threads read WAV files | `snd_wav.c` | Possibly broken sounds | By reading | Avoided |
| [37](#37) | Delayed sounds | `snd_mix.c` | Start up to 2,048 samples too early | Reproduced | Same as C |
| [38](#38) | Fast sounds | `snd_mix.c` | Some never end, or aren't repeated | Reproduced | Same as C |
| [39](#39) | Extremely fast sounds | `snd_mix.c` | Client hangs, by a downloaded file | By reading | Avoided |
| [40](#40) | One speaker | `snd_mix.c` | Half as loud, and one side of videos is silent | By reading | Same as C |
| [41](#41) | Sound with 32 bits | `snd_main.c` | Never used, although it is the default | Reproduced | Not migrated |
| [42](#42) | Diagonal of 215 instead of 225 degrees | `sv_move.c` | Monsters walk 10 degrees off | Reproduced | Same as C |
| [43](#43) | `nudgeoutofsolid` in client programs | `phys.c` | Wrong obstacles, possible crash | By reading | Same as C, crash avoided |
| [44](#44) | Lost messages about shared entities | `sv_ents_csqc.c` | Some are sent again without need | By reading | Same as C |
| [45](#45) | Shared entity that is too large for a message | `sv_ents_csqc.c` | The rest of the message is lost | By reading | Same as C |
| [46](#46) | Lost message about a shared entity that the game withdraws | `sv_ents_csqc.c` | The client keeps it | Reproduced | Same as C |
| [47](#47) | Lost messages about shared entities after a new level | `sv_main.c` | Changes can be missing for a while | Partly reproduced in tests | Not migrated |
| [48](#48) | More is sent again than needed after packet loss | `sv_ents5.c` | More data | By reading | Same as C |
| [49](#49) | Skeletons with more than about 8 bones | `sv_ents5.c` | The server shuts down | Reproduced | Same as C |
| [50](#50) | New poses of a skeleton | `sv_ents5.c` | They aren't sent | By reading | Same as C |
| [51](#51) | Attached to entity 512, or a similar number | `sv_ents5.c` | Reads out of bounds | By reading | Not in Rust |
| [52](#52) | A check for space looks at the wrong buffer | `sv_ents5.c` | None | By reading | Left out |
| [53](#53) | Bones that the game has just freed | `sv_ents5.c` | Reads freed memory | By reading | Not in Rust |
| [54](#54) | A new level with another protocol | `sv_main.c` | Uses and frees freed memory | By reading | Not migrated |
| [55](#55) | A list for lost messages can be too short | `sv_ents5.c` | Reads out of bounds | By reading | Not in Rust |
| [56](#56) | More bones than before, without a model | `cl_ents5.c` | A server can overwrite the client's memory | By reading | Not in Rust |
| [57](#57) | A skeleton for another model | `cl_main.c`, `model_alias.c` | Reads out of bounds, possible crash | By reading | Partly avoided |
| [58](#58) | A skeleton that the server doesn't use any more | `cl_ents5.c` | The last pose stays | Reproduced | Same as C |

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
- **In Rust:** the server doesn't read behind the list and goes on, but the protocol still doesn't work: the client stops with "Bad server message".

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

**Extremely large or far boxes get wrong cells of the grid**

- **Location:** `world.c:213-219`, `World_EntitiesInBox`, and `world.c:292-296`, `World_LinkEdict_AreaGrid`. The number of a grid cell is converted to `int` before it is limited to the grid. For a number beyond 2^31, C leaves the result undefined. With the default setting, the limit is about 2.7 * 10^11 units.
- **Reproduce:** three objects in a small map, one of them 10^12 units long. Built with GCC 13 on Linux, a search of 10^9 units around them finds all three, but a search of 10^12 units only finds the two that are too large for the grid. Reproduced with a small program. With GCC 16 on Windows, an object at -7.65 * 10^12 wasn't in any list, while GCC 13 kept it in the one for objects outside of the grid. The comparison of `world.c` on GitHub showed that.
- **Effect:** a mod that calls `findradius` with such a number, to get everything, gets almost nothing. An object that is that far away can be left out of all lists, so nothing finds or hits it.
- **Solution:** limit the numbers to the range from -1 to `AREA_GRID` before converting them.
- **In Rust:** the nearest number that fits. Such a search finds everything, and such objects are always in a list.

## 22

**`sv_areastats` and `cl_areastats` always show 0 nodes**

- **Location:** `world.c:104`, `World_PrintAreaStats`. It prints `areagrid_stats_nodechecks`, but nothing counts there.
- **Reproduce:** `sv_areastats` on a running server: `1670 calls 0 nodes (0.000000 per call)`. If there were no calls yet, it divides by zero and prints `-nan`.
- **Solution:** add the number of cells in `World_EntitiesInBox`, or remove it from the message.

## 23

**Point traces in Quake 1 maps never start in something solid**

- **Location:** `model_brush.c:877`, `Mod_Q1BSP_TracePoint`. It clears the result, which also holds what the trace is looking for, and doesn't store that again. `Mod_Q1BSP_TraceLine` does.
- **Reproduce:** trace from a point in a wall of a Quake 1 map to the same point. By reading, `startsolid` stays 0.
- **Effect:** `traceline` with the same start and end in QuakeC, and the engine's own checks of a point.
- **Solution:** store `hitsupercontentsmask`, `skipsupercontentsmask` and `skipmaterialflagsmask` after the `memset`. Mods may rely on what they get now.

## 24

**The server uses freed memory when the protocol changes at a level change**

- **Location:** `sv_main.c:771-789`, `SV_SendServerinfo`. It frees the three histories of a client, but keeps the pointers. The new protocol replaces at most one of them.
- **Reproduce:** join a server with DP7, then enter `sv_protocolname QUAKE; changelevel <map>`. Because of [bug 25](#25) the player is dropped, and `SV_DropClient` frees a history for the second time. Reproduced with the C build: it crashes.
- **Solution:** set the three pointers to `NULL` after freeing.

## 25

**A new protocol drops all players at the next level**

- **Location:** `sv_user.c`, `SV_ReadClientMessage`. Messages that a player sent before knowing about the new protocol are read as if they used it.
- **Reproduce:** as for [bug 24](#24). The server prints `SV_ReadClientMessage: unknown command char 0` and drops the player.
- **Effect:** only with `changelevel`. `map` disconnects everybody first.
- **Solution:** ignore such messages until the player has the new server information, or keep the protocol until the server restarts.

## 26

**The upper byte of a frame or model isn't sent when it becomes 0**

- **Location:** `sv_ents_nq.c:59-76`, `EntityFrameQuake_WriteFrame`. If an object started with frame 256 or higher and now has a lower one, the server sends only the lower byte. The client (`cl_ents_nq.c:58-62`) then keeps the old upper byte.
- **Reproduce:** compare what the function writes for such an object. That was done; the client's part is by reading.
- **Effect:** a wrong animation, and with the protocol QUAKEDP also a wrong model.
- **Solution:** set `U_FRAME2` and `U_MODEL2` if the upper byte differs from the one at the start.

## 27

**With Quake's protocols, objects at the end of the list are never sent if there are too many**

- **Location:** `sv_ents_nq.c:159-164`. The comment says that the next message goes on where this one stopped, but nothing remembers the place.
- **Reproduce:** by reading. Many objects in view, over a network, where a message has at most 1,400 bytes.
- **Effect:** objects with high numbers are invisible. The original Quake has the same limit.
- **Solution:** correct the comment, or send the nearest objects first.

## 28

**Damaged WAD files make the engine access memory out of bounds**

WAD files are part of maps that players download, so this is the most serious entry of this list, together with [bug 34](#34).

- **Location:** in `wad.c`:
  - Lines 303-306, `W_GetTextureBGRA`: it allocates `disksize` bytes and reads `size` bytes into them. The file decides how much is written behind the buffer, and what. That might let a map run its own code.
  - Lines 136-143, `W_GetLumpName`: the number of entries and their place aren't checked. `W_SwapLumps` then also writes there.
  - Lines 150-154: the place and size of an entry aren't checked, so callers read elsewhere.
  - Lines 150 and 298: names of 16 characters have no end, so `strcmp` reads on.
- **Reproduce:** with files that have such numbers, and AddressSanitizer. Reproduced for all of them but line 298, which is by reading.
- **Solution:** check all numbers against the size of the file, refuse entries whose `size` and `disksize` differ, and compare at most 16 characters.
- **In Rust:** only what is in the file is read. An entry with a wrong place isn't found, a size that is too large is cut.

## 29

**A dedicated server stops when a Half-Life map names a WAD file that exists**

- **Location:** `wad.c:189-199`, `W_LoadTextureWadFile`. It uses the memory pool `cls.permanentmempool`, which only clients have.
- **Reproduce:** remove the line in `rust/smoke/smoke.py` that deletes `smoke.wad`. The server built from C ends with `Mem_Alloc: pool == NULL`.
- **Solution:** use another memory pool, or don't load such files on dedicated servers.
- **In Rust:** the server goes on.

## 30

**`-texgamma`, `-texcontrast` or `-texbrightness` as the last argument crashes the client**

- **Location:** `palette.c:283-294`, `Palette_Load`. It reads the next argument without checking that there is one.
- **Reproduce:** start the client with `-texgamma` at the end. Reproduced with that one.
- **Solution:** check `i + 1 < sys.argc`.
- **In Rust:** the argument is ignored.

## 31

**Some images are never freed**

- **Location:**
  - `palette.c:197-217`, `Palette_LoadQ2Colormap`: `pics/colormap.pcx`, if it is shorter than 768 bytes.
  - `wad.c:307`, `W_GetTextureBGRA`: a texture that is cut off.
  - `model_brush.c:1902-1915`: each texture that is in a Half-Life map itself.
- **Reproduce:** the first one was seen in the tests, the others are by reading.
- **Solution:** free them on each way out of the function. In `model_brush.c`, free `pixels` in both cases.
- **In Rust:** the first is the same, because it is harmless and `memstats` shows it. The second is freed. The third isn't migrated.

## 32

**WAD files are opened again for each map**

- **Location:** `wad.c`, `W_LoadTextureWadFile`. It doesn't notice that a file is open already, and nothing closes them before the game directory changes.
- **Reproduce:** by reading. Load a Half-Life map several times.
- **Effect:** one more open file and list each time.
- **Solution:** compare the name with those that are open.

## 33

**Two calculations with an undefined result**

- **Location:**
  - `meshqueue.c:99-111`, `R_MeshQueue_RenderTransparent`: if everything transparent is exactly at the viewer, or with `r_transparent_sortmaxdist 0`, something that isn't a number is converted to `int`.
  - `wad.c:241`, `W_ConvertWAD3TextureBGRA`: the place of the palette is calculated before the width and height are checked, so it can overflow.
- **Reproduce:** by reading.
- **Solution:** use a factor of 0 if the largest distance is 0, and check the sizes first.

## 34

**Damaged WAV files crash the client or make it read other memory**

Servers can offer sounds for download, so anyone can send such a file.

- **Location:** in `snd_wav.c`:
  - Line 208: divides by the bytes per sample and the number of channels, which can both be 0.
  - Lines 192-205 and 310-337: with a mark for repeating but without samples, it copies from beyond the file.
  - Lines 175 and 310: a negative size asks for an impossible amount of memory, which stops the engine.
  - Lines 148, 164-191 and 287: reads up to about 36 bytes behind a file that is too short.
- **Reproduce:** a WAV file with 0 channels. Reproduced in the differential test. The others are by reading.
- **Solution:** refuse files with less than 8 bits, without channels, without samples or with sizes that go beyond the file.
- **In Rust:** such files are refused with the message "... is damaged".

## 35

**WAV files with 24 or 32 bits play as noise**

- **Location:** `snd_wav.c:235-246`. They are accepted, but everything except 16 bits is played as 8 bits.
- **Reproduce:** play a WAV file with 24 bits. The runtime test has one.
- **Solution:** convert them to 16 bits, or refuse them.

## 36

**Two threads can read WAV files at the same time**

- **Location:** `snd_wav.c:41-45`. The places in the file are in static variables, but both the main thread and the one that mixes sounds can load a sound.
- **Reproduce:** by reading.
- **Solution:** keep them in a local structure.

## 37

**Delayed sounds start too early**

- **Location:** `snd_mix.c:475-482`, `S_MixToBuffer`. The delay moves the position in the sound but not the place in the output, so the sound starts at the beginning of the block.
- **Reproduce:** play a sound with a delay that ends within a block. Reproduced in the differential test.
- **Effect:** up to 2,048 samples too early, 43 milliseconds at 48 kHz.
- **Solution:** `paint += count` before `continue`.

## 38

**Sounds at more than twice their speed can miss their end**

- **Location:** `snd_mix.c:515` for repeated sounds and `snd_mix.c:625` for others. The end is only noticed if the position is exactly there, but it can jump over it.
- **Reproduce:** it happened 15,608 times in the differential test.
- **Effect:** the sound occupies its channel until something else stops it. A repeated one stays silent.
- **Solution:** `istartframe >= totallength`, and start again from the right place.

## 39

**The client hangs with extremely fast sounds**

- **Location:** `snd_mix.c:494`. `count -= count >> 2` doesn't change 2 or 3, so for more than about 2,047 samples per output sample the loop never ends. A negative speed (lines 489-501) writes out of bounds, and lines 221-294 and 488-489 convert numbers that don't fit into an `int`.
- **Reproduce:** by reading. A WAV file with a damaged rate is enough.
- **Solution:** subtract at least 1, and limit the speed.
- **In Rust:** the loop ends, and sounds with a negative speed are silent. Samples that are too large become the loudest there are.

## 40

**With one speaker, sounds are half as loud**

- **Location:** `snd_mix.c:239` and `294`. With 8 or 16 bits, the output is the average of two channels, but the second is always silent. With 32 bits (line 184) it is the first. In videos, the right side is silent.
- **Reproduce:** by reading.
- **Solution:** use only the first channel, and copy it for videos.

## 41

**32 bit sound is never used**

- **Location:** `snd_main.c:593`. `SND_MAX_WIDTH` is 2, so the default of 4 bytes is reduced to 2.
- **Reproduce:** start a client with sound. The console says 16 bits.
- **Solution:** set `SND_MAX_WIDTH` to 4, if the output with 32 bits works. It hasn't been tested, because it can't be reached.

## 42

**Monsters take a wrong diagonal**

- **Location:** `sv_move.c`, `SV_NewChaseDir`: `tdir = d[2] == 90 ? 135 : 215;`. The direction between 180 and 270 degrees is 225. It has been wrong since Quake.
- **Reproduce:** a monster whose goal is in the direction of negative x and y looks for a new way. `rust/smoke` prints such a monster with the direction 215.
- **Solution:** 225. This changes how monsters walk in all games, so it may be better to keep it.
- **In Rust:** the same as in C.

## 43

**Client programs that get things out of walls use the server's data**

- **Location:** `phys.c`, `PHYS_TestEntityPosition` and `PHYS_NudgeOutOfSolid`. For entities of the client's program (CSQC) they call `SV_GenericHitSuperContentsMask`, which looks for the fields at the places of the server's program, instead of `CL_GenericHitSuperContentsMask`. `PHYS_TestEntityPosition` also reads `sv.worldmodel` and calls `SV_PointSuperContents`. When playing on another machine's server, `sv.worldmodel` is null, which is a crash.
- **Reproduce:** by reading. The crash needs a Quake map, a server on another machine and a client program that calls `nudgeoutofsolid`.
- **Solution:** choose the function by program, as for the traces, and use `cl.worldmodel`.
- **In Rust:** the same as in C, but without a server map the additional test of corners is left out instead of crashing.

## 44

**After packet loss, some shared entities are sent again without need**

- **Location:** `sv_ents_csqc.c:122`, `EntityFrameCSQC_LostFrame`. When a message got lost, this looks at the later ones, because what they repeated needn't be sent again. At the first removal in a later message, it leaves the loop with `break`, so it doesn't look at the rest of that message. `continue` was probably meant.
- **Reproduce:** by reading. The differential test has such cases, and both versions agree.
- **Solution:** `continue`.
- **In Rust:** the same as in C, because it changes what is sent.

## 45

**A shared entity that is too large for a message removes the rest of it**

- **Location:** `sv_ents_csqc.c:363-395`, together with `SZ_GetSpace` in `common.c:49`. If the game's `SendEntity` writes more than the message can hold, `SZ_GetSpace` prints "SZ_GetSpace: overflow", empties the message and goes on. `EntityFrameCSQC_WriteFrame` then only looks at the size, which is small now, and takes the update for successful. What was in the message before is gone, and the client reads the rest as something else.
- **Reproduce:** by reading. The differential test has updates that are larger than the message, and both versions agree.
- **Solution:** check `msg->overflowed` after the call and give up the entire message, or stop with an error that names the entity.
- **In Rust:** the same as in C.

## 46

**The client can keep a shared entity that the game has withdrawn**

- **Location:** `sv_ents_csqc.c:374`. When `SendEntity` returns 0 for an entity that the client has, the client is told to remove it, and the changes to send are set to 0. If this message gets lost, `EntityFrameCSQC_LostFrame` marks the entity as existing again, but without any changes it isn't looked at. So the client keeps it until something else about it changes. Entities that are deleted or out of sight aren't affected.
- **Reproduce:** in `rust/smoke/smoke.qc`, withdraw the thing 6 after the setting for packet loss. In 2 of 8 runs of the C build, the client still had it at the end.
- **Solution:** set the changes to `0xFFFFFF`, as for other removals (line 246).
- **In Rust:** the same as in C.

## 47

**After a new level, lost messages about shared entities can be ignored**

- **Location:** `sv_main.c:793-805`, `SV_SendServerinfo`. For a new level, this clears what each client was told about shared entities, but not `csqcentityframe_lastreset`, the number of the message in which everything was sent. The numbers of messages start at 1 again. If the old one was high, `EntityFrameCSQC_LostFrame` (`sv_ents_csqc.c:41`) takes all losses for older ones that don't matter, until the new numbers have caught up. The old number is only high if a client lost a message that was too old to look up in the level before.
- **Reproduce:** in a test, `EntityFrameCSQC_LostFrame` ignores the loss of message 1 if the number is 5000. That the number survives the change of the level was found by reading.
- **Solution:** set it to -1 there.
- **In Rust:** `sv_main.c` isn't migrated, and `EntityFrameCSQC_LostFrame` does the same as in C.

## 48

**After packet loss, more is sent again than needed**

- **Location:** `sv_ents5.c:634`, `EntityFrame5_LostFrame`. The list of sent messages should be sorted by number, so that what a later message repeated isn't sent again. But `qsort` gets the size and the count in the wrong order, and `packetlog5cmp` treats its arguments, which point to pointers, as pointers to messages. So it compares parts of addresses, and the messages stay in the order of their places in memory, which are used again in any order.
- **Reproduce:** by reading. The differential test has lost messages in all orders, and both versions agree.
- **Solution:** `qsort(packetlogs, ENTITYFRAME5_MAXPACKETLOGS, sizeof(*packetlogs), packetlog5cmp)`, and one more `*` in the comparison.
- **In Rust:** the order of the places, as C has it in practice, because it changes what is sent.

## 49

**An entity whose skeleton has more than about 8 bones ends the game**

- **Location:** `sv_ents5.c:416` and `:331-352`. An update is first written into a buffer of 128 bytes. The pose of each bone takes 14. When the buffer is full, `SZ_GetSpace` calls `Host_Error` ("SZ_GetSpace: overflow without allowoverflow set"), which shuts the server down.
- **Reproduce:** set `sendcomplexanimation` and a `skeletonindex` made with `skel_create` for an entity of the server whose model has 9 bones or more. In the differential test, both versions stop with this error with 11 bones.
- **Solution:** a buffer with space for 255 bones, the most that the message can tell.
- **In Rust:** the same error. No memory is damaged in either version.

## 50

**New poses of a skeleton aren't sent**

- **Location:** `sv_ents5.c:161`, `EntityState5_DeltaBits`. The state of an entity only has a pointer to its bones, and `VM_UpdateEdictSkeleton` (`prvm_cmds.c:250`) writes new poses to the same place. So this compares the memory with itself, and clients only get a pose when something else makes it necessary, such as a loss. If the bones were moved to another place, the old place was freed and is read anyway.
- **Reproduce:** by reading.
- **Solution:** keep a copy of the poses, or a number that changes with them, in the client's database.
- **In Rust:** the same place counts as no change, as in C. Another place, or another model, counts as a change, without reading the old one.

## 51

**A state behind the last one is read when an entity is attached to a certain number**

- **Location:** `sv_ents5.c:100`, `EntityState5_Priority`. If an entity is attached to one with a number that is too high for the database, the database grows. The check is `d->maxedicts < stateindex`, so if the number is exactly the size, usually 512, it doesn't grow, and the next step reads behind its end. If that happens to look attached to something, this goes on there.
- **Reproduce:** attach something visible to entity 512 in a game that has had fewer entities, and use AddressSanitizer. Found by reading.
- **Solution:** `<=`.
- **In Rust:** the database grows.

## 52

**A check for enough space is never true**

- **Location:** `sv_ents5.c:493`, `EntityFrame5_WriteFrame`. "If there isn't at least enough room for an empty svc_entities, don't bother" looks at the temporary buffer, which is always empty here, instead of the message. The caller makes sure that there are 25 bytes, but other updates can have used them.
- **Reproduce:** by reading. The updates in front leave enough space, so nothing happens.
- **Solution:** `msg->cursize + 11 > maxsize`.
- **In Rust:** left out.

## 53

**Bones that the game has just freed are read**

- **Location:** `sv_ents5.c:333-343`, `EntityState5_WriteUpdate`, and `sv_send.c:593`. The states of all entities are made once for each frame, with a pointer to the bones. Afterwards, code of the game runs for each client (`customizeentityforclient` and `SendEntity`). If it removes an entity, or traces a line against one whose skeleton has changed, its bones are freed, and then sent.
- **Reproduce:** give an entity a skeleton, `remove` it in the `SendEntity` of another one in the frame in which it comes into sight, and use AddressSanitizer. Found by reading.
- **Solution:** look at the skeleton of the entity itself when its update is written.
- **In Rust:** done like that. If the skeleton isn't the one of the state any more, the animation is sent as if there were none. A test has this case.

## 54

**Freed memory is used after a change of the protocol**

- **Location:** `sv_main.c:772-790`, `SV_SendServerinfo`. This frees what the server knows about a client, but leaves the three pointers as they are, and then only sets the one that the current protocol needs. If the protocol was changed since the last level, `SV_WriteEntitiesToClient` still finds the old `entitydatabase5` and writes to it. The next level frees it again, which ends the program ("not allocated or double freed").
- **Reproduce:** connect to a server with protocol DP7, set `sv_protocolname DP4` and use `changelevel`. Found by reading.
- **Solution:** set each pointer to `NULL` after freeing.
- **In Rust:** `sv_main.c` isn't migrated, so both builds have this.

## 55

**A list for lost messages can be too short**

- **Location:** `sv_ents5.c:629` and `:664`, `EntityFrame5_LostFrame`. The list has a place for each of the 32768 possible entities, but this reads as many as the database has, which can be up to 65536 after an entity was attached to a number above 32767.
- **Reproduce:** by reading. It needs a wrong number in `tag_entity` of the player or of something held by the player, because others are left out earlier.
- **Solution:** refuse such numbers.
- **In Rust:** the list is as long as the database.

## 56

**A server can overwrite memory of the client**

- **Location:** `cl_ents5.c:188-214`, `EntityState5_ReadUpdate`. For an entity whose bones the server controls, the message has the number of a model and a number of bones. The client only makes new space if the model is another one than before. If the client has no model with this number, the number of bones isn't checked, and the next message can have more of them, with the same missing model. They are written behind the end of the space: up to 254 matrices of 64 bytes, with contents that the server chooses. The same happens if a model is loaded again and has more bones then. If the message ends before the number of bones, that is -1, and the size of the new space overflows (`zone.c:400`), so memory is damaged, too.
- **Reproduce:** a demo or a server that sends an update with animation type 4 for a model number without a model, first with 1 bone and then with 255. The test `bones_without_a_model_have_space` in `rust/oracle/tests/cl_ents5.rs` has such messages for the Rust version. Not tried with C.
- **Solution:** remember how many bones there is space for, and refuse a negative number.
- **In Rust:** the number of bones is remembered, and there is always enough space. A missing number counts as 0.

## 57

**A skeleton is used with a model that it wasn't made for**

- **Location:** `cl_main.c:1252`. The model of the skeleton comes with the bones, separately from the entity's own model. If the entity's model has more bones, `Mod_Skeletal_BuildTransforms` (`model_alias.c:79`), both versions of `Mod_Skeletal_AnimateVertices` and `Mod_Alias_GetTagMatrix` (`model_alias.c:477`) read behind the end of the skeleton. A server can do this on purpose. Together with [bug 58](#58) it can also happen in an honest game, when an entity gets another model.
- **Reproduce:** by reading. Send animation type 4 with a model with few bones, for an entity that has a model with many, and use AddressSanitizer.
- **Solution:** in `cl_main.c`, only use the skeleton if its model is the one that is drawn.
- **In Rust:** `Mod_Skeletal_AnimateVertices` treats the missing bones as if they hadn't moved. `cl_main.c` and `model_alias.c` aren't migrated, so models that are moved by a shader, and tags, still have this.

## 58

**The last pose of a skeleton stays**

- **Location:** `cl_ents5.c:131-186`, `EntityState5_ReadUpdate`. When the server goes back from a skeleton to normal animations, the client reads them, but keeps the skeleton, and `cl_main.c:1252` prefers it. The entity stays in its last pose until it goes out of sight and comes back.
- **Reproduce:** set `skeletonindex` of an entity to 0 while `sendcomplexanimation` stays 1. In a test, both versions still have the skeleton after such a message.
- **Solution:** clear `s->skeletonobject` for types 0 to 3.
- **In Rust:** the same as in C.

## Not a bug in the engine

`BSDmakefile` can't be used at the moment, because `makefile.inc` contains conditions that only GNU make understands.
