# Build status

State of the `rust-migration` branch in its two configurations:

- `DP_RUST=disabled`: the original C files. This is the default.
- `DP_RUST=enabled`: every C file that has a Rust replacement is left out, and the Rust library is linked instead. So far: `bih.c`, `cd_shared.c`, `cl_collision.c`, `cl_demo.c`, `cl_ents.c`, `cl_ents4.c`, `cl_ents5.c`, `cl_ents_nq.c`, `cl_ents_qw.c`, `collision.c`, `com_crc16.c`, `com_ents.c`, `com_ents4.c`, `com_game.c`, `com_infostring.c`, `com_msg.c`, `csprogs.c`, `curves.c`, `cvar.c`, `dpvsimpledecode.c`, `filematch.c`, `fractalnoise.c`, `hmac.c`, `image.c`, `mathlib.c`, `matrixlib.c`, `mdfour.c`, `meshqueue.c`, `model_alias.c`, `model_sprite.c`, `mod_skeletal_animatevertices_generic.c`, `mod_skeletal_animatevertices_sse.c`, `palette.c`, `phys.c`, `polygon.c`, `portals.c`, `protocol.c`, `prvm_edict.c`, `prvm_exec.c`, `r_explosion.c`, `r_lightning.c`, `r_modules.c`, `r_sky.c`, `r_sprites.c`, `r_stats.c`, `sv_demo.c`, `sv_ents.c`, `sv_ents_nq.c`, `sv_ents4.c`, `sv_ents5.c`, `sv_ents_csqc.c`, `sv_move.c`, `sv_save.c`, `svbsp.c`, `taskqueue.c`, `utf8lib.c`, `wad.c`, `world.c`, `zone.c`, and only in the client `cap_avi.c`, `cap_ogg.c`, `snd_mem.c`, `snd_mix.c`, `snd_ogg.c`, `snd_sdl.c`, `snd_wav.c`, `snd_xmp.c`, `thread_sdl.c`.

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
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshots | yes, identical |
| Windows x86-64, MSYS2 UCRT64, GCC 16 | disabled | yes | yes | reference | yes | yes, software OpenGL | yes, reference |
| | enabled | yes | yes | yes | yes, same output | yes, same output and screenshots | yes, identical |
| Windows x86-64, cross-compiled on Linux with MinGW | both | yes | yes | not run | not run | not run | not run |
| Windows, Visual Studio project | disabled | not tried | | | | | |
| | enabled | not supported | | | | | |
| macOS, WebAssembly, 32-bit, ARM | both | not tried | | | | | |
| BSD | both | no, see below | | | | | |

The first two platforms are checked on every push, always from a fresh checkout and without caches. The cross-compiled build was checked by hand on 2026-12-22.

## Last local verification

<!-- verify.py begin -->
Last full local run: 2026-12-26, x86_64 Linux, cc (Ubuntu 13.3.0-6ubuntu2~24.04.2) 13.3.0, rustc 1.100.1 (20ddd0171 2026-11-25).

| Check | Result | Detail |
|---|---|---|
| lists | passed | 68 migrated files and parts of 5 files |
| rust | passed | no warnings, 315 unit tests |
| compile | passed | 224 objects, no warnings, and the Rust library |
| link | passed | server and client, both configurations; server also with other memory systems |
| equivalence | passed | 397 differential tests |
| runtime | passed | server identical: 1795 lines, and 5 saved games, also with other memory systems and with strict and guarded memory; client identical: 2217 lines, 6 screenshots, the sound and 5 saved games, 3 demos |
| demos | passed | identical: 4 simulations and 5 playbacks; frames over 10% slower: arena/arena playback +15.5% |
| clean | passed | built from tracked files; 224 objects compared, none stale |
| bench | passed | 338 benchmarks, over 10% slower: AVI, 1000 sounds +11.6%, CL_TracePoint, 64 +13.0%, EntityFrame4_CL_ReadFrame, 200 entities C +11.8%, TraceLineTriangle +19.2%, TraceLineTriangleMesh +27.8%, CSQC_AddRenderEdict, a frame with 8 entities C +13.2%, CL_VM_Event_Sound, without the program C +12.9%, stringlist, 500 names +48.1%, R_BufferData_Store, 500 times +10.2%, Image_Resample32 sharp +60.1%, AnglesFromVectors, 256 +18.5%, Matrix4x4_ToBonePose7s, 64 +48.6%, AnimateVertices_SSE, positions +21.9%, model_alias.c, load MDL +20.4%, model_alias.c, load MD2 +26.9%, Mod_Alias_GetTagMatrix, MD3 +34.2%, model_alias.c, load PSK +14.1%, model_alias.c, move the vertices of IQM C +22.7%, model_alias.c, line through IQM +12.9%, Q1BSP PointSuperContents, 64 +18.0%, Mod_BuildTextureVectors, 20000 +23.5%, Mod_ShadowMesh, 20000 triangles +80.1%, Mod_Mesh, 500 letters +10.6%, VM_bufstr_set, 100 +23.0%, VM_bufstr_get, 100 +63.9%, VM_buf_cvarlist, 8 +64.0%, SVVM_ExecuteProgram, numbers +53.3%, SVVM_ExecuteProgram, vectors +12.1%, SVVM_ExecuteProgram, calls of the engine C +21.8%, CL_Beam_AddPolygons +15.9%, S_MixToBuffer, mono +21.2%, S_MixToBuffer, stereo +12.3%, S_MixToBuffer, mono, 8 speakers +14.3%, S_MixToBuffer, no sounds, 16 bits +43.6%, S_MixToBuffer, no sounds, 8 speakers C +51.3%, S_MixToBuffer, no sounds, effects +15.5%, getsamplesfloat, Ogg, 1000 +19.6%, getsamplesfloat, 8 bits, 1000 +11.2%, getsamplesfloat, 16 bits, 1000 +19.9%, EntityFrame_WriteFrame +42.6%, SV_WriteEntitiesToClient no entities C +14.0%, EntityFrame4_WriteFrame and ack +15.9%, EntityFrameCSQC_WriteFrame +10.3%, SV_movestep +10.5%, SVBSP 200 occluders +14.5%, SVBSP 200 queries +30.3%, u8_tolower, 31 characters +60.1%, World_EntitiesInBox, small, 64 +18.9%, Mem_Alloc and Mem_Free 8 +18.6%, Mem_Alloc and Mem_Free 64 +14.8%, Mem_FreePool 20000 blocks +11.5% |
<!-- verify.py end -->

Written by `rust/tools/verify.py --write-status`.

## Test coverage

| C file | Differential tests | Benchmarks | Reached by the runtime test |
|---|---|---|---|
| `bih.c` | 1 | 2 | All traces go through the trees it builds. The search, which only decals use, isn't reached |
| `cl_ents.c` | 4 | 1 | Not reached: only the old protocols DP1 to DP3 use it ([bug 7](KNOWN_BUGS.md#7)). Checked once by hand in a copy where the bugs 7 and 63 are fixed: with DP1, DP2 and DP3 the same output and screenshots as with C |
| `cl_ents4.c` | 1 | 1 | Not reached: nobody can join a server with protocol DP4 ([bug 8](KNOWN_BUGS.md#8)). Checked once by hand in a copy where that bug is fixed: the same output and screenshots as with C |
| `cl_ents5.c` | 1 | 1 | Everything that a player sees with protocol DP7, the default, in the runtime test and in most demos. Skeletons that the server controls aren't reached |
| `cl_ents_nq.c` | 1 | 2 | What a client sees with QUAKEDP, NEHAHRAMOVIE and NEHAHRABJP3: thirteen things that move, change in all ways or disappear. Wrong positions, or things that don't disappear, change the screenshots |
| `cl_ents_qw.c` | 3 | 2 | A client joins a small QuakeWorld server, a part of the test: three other players, and entities that come, change and go. What it prints about them and a screenshot are compared. Wrong positions, angles, or a wrong view of the own player change the output. Lost messages aren't reached |
| `collision.c` | 9 | 9 | Everything that moves or is traced, against brushes, curves, a box, a model and a turned copy of the map; the cache for traces through light that bounces, client only. Wrong distances, a box that isn't turned with the model, or wrong results from the cache change the output |
| `com_crc16.c` | 4 | 7 | Hashes from QuakeC, checked against published values |
| `com_ents.c` | 4 | 1 | Not reached: only the old protocols DP1 to DP3 use it, and a client can't join such a server in the C build either ([bug 7](KNOWN_BUGS.md#7)). Checked once by hand with DP3 in a copy where that defect is fixed: same output and screenshot. That shows little, because a wrong copy on purpose gave the same picture too: server and client then make the same mistake. The differential tests notice it |
| `com_ents4.c` | 2 | 1 | Not reached: only protocol DP4 uses it, and nobody can join such a server in the C build either ([bug 8](KNOWN_BUGS.md#8)) |
| `com_game.c` | 5 | 2 | The game is chosen by the name of the program; its name and directories are on the console. A wrong message changes the output |
| `com_infostring.c` | 3 | 2 | Used by QuakeC, for the server's settings, and when the client connects |
| `com_msg.c` | 3 | 5 | Everything that server and client send each other, with protocol DP7. Wrong strings, positions or 16 bit angles make the client's run fail; wrong 8 bit angles don't, since DP7 hardly uses them. Leaving a function with `Host_Error` was tried once by hand on Linux: the client disconnects, goes on and exits normally. The differential tests do it on both platforms |
| `curves.c` | 5 | 5 | A surface of 5x5 control points, hit by traces and rendered |
| `filematch.c` | 4 | 2 | A search for files from QuakeC, and the engine's own search for its data. Wrong patterns, order or paths change the output. On Windows, file names beyond ASCII are only covered by the differential tests |
| `fractalnoise.c` | 3 | 3 | The texture and shape of an explosion, and a surface with wavy reflections, client only: seen in the screenshot |
| `hmac.c` | 2 | 2 | Signed rcon commands, checked against a separate implementation. Encrypted connections aren't reached |
| `mathlib.c` | 10 | 10 | Angles, directions and text to vectors, from QuakeC. Errors in the other functions go unnoticed, so only the differential tests cover plane sides, boxes, normalizing, transforms, random numbers and the tables |
| `matrixlib.c` | 3 | 9 | Where entities and the view are, client only: errors in placing entities, inverting and transforming points change the screenshot. Packing the poses of bones isn't reached |
| `mdfour.c` | 4 | 3 | Hashes from QuakeC and signed rcon commands, checked against published values |
| `mod_skeletal_animatevertices_generic.c`, `mod_skeletal_animatevertices_sse.c` | 2 together | 6 | A worm with four bones and three poses: shots at it, and the screenshots, one for each file. A dedicated server only uses the first file. Wrong rotations, movements, shares of bones or normals change the output. Swapping the texture's axes doesn't, because the worm's surface is smooth. Skeletons made by QuakeC aren't reached |
| `model_alias.c` | 13 | 14 | The worm (IQM) and a board (MDL): loading, moving, shots and screenshots, client and server. The other five formats are only compared by the tests, which also did so once with all 485 models of Xonotic (IQM, DPM, MD3, ZYM and MDL): every number was the same |
| `phys.c` | 3 | 3 | A hundred boxes, put into blocks and a copy of the map as a door at random: some are free, some get out, some don't. Only on the server, and only in maps with exact traces |
| `polygon.c` | 6 | 5 | Collision brushes with up to 12 sides |
| `portals.c` | 4 | 2 | Two lights in a map of nine rooms, client only: ignoring openings, not cutting what is seen through them, or missing surfaces changes the second screenshot. Seeing too much doesn't, because it only costs time |
| `sv_ents.c` | 4 | 4 | All that a player gets, and how many entities it sees, with protocol DP7. Frames of DP1 to DP3 aren't reached, because nobody can join ([bug 7](KNOWN_BUGS.md#7)) |
| `sv_ents5.c` | 2 | 3 | Everything that a player sees with protocol DP7, the default, in the runtime test and in most demos |
| `sv_ents_csqc.c` | 2 | 2 | Fifty things that a small client program ([client.qc](rust/smoke/client.qc)) gets from the game, with protocol DP7, client only. They move, change, disappear or are withdrawn, while about a third of the messages get lost. In the end, the client has to know the right things. Not sending lost changes again changes the output. How often something is sent isn't compared, because it depends on what gets lost |
| `sv_move.c` | 3 | 3 | Twelve monsters, 60 steps each to a goal: on the floor, on top of blocks and flying. Wrong turning or a wrong step height change the output. Swimming isn't reached, because the map with water is only used for sounds |
| `svbsp.c` | 2 | 2 | Two lights with shadows, client only: node and polygon counts are compared |
| `utf8lib.c` | 6, and 1 more on Windows | 9 | Measuring, padding, cutting and changing the case of text from QuakeC, with UTF-8 on and off, and text on the screen with UTF-8 off. Wrong lengths, color codes, letters or characters on the screen change the output. Typing and drawing with UTF-8 on aren't reached |
| `world.c` | 3 | 3 | 150 objects of all sizes, some too large for the grid: searches around places, shots, moving and removing them, and the counters of `sv_areastats`. A wrong cell, or lists that aren't cleaned up, change the output or stop the engine |
| `protocol.c` | 4 | 3 | The name of the protocol on both sides, and what a client sees after joining with QUAKEDP, NEHAHRAMOVIE, NEHAHRABJP3 and an invalid name. A wrong number or name changes the output, a wrong size in the default state doesn't |
| `sv_ents_nq.c` | 2 | 2 | Twelve objects that change after the client has joined, with three of Quake's protocols: the size and flags of each update, and a screenshot. Frames and models over 255 aren't reached |
| `sv_ents4.c` | 2 | 1 | Not reached: nobody can join a server with protocol DP4 ([bug 8](KNOWN_BUGS.md#8)) |
| `palette.c` | 3 | 2 | Random palettes and brightness settings, client only: a board with all 256 colors, plain and in a player's colors, and sprites. Wrong colors change the screenshots |
| `r_explosion.c` | 4 | 3 | One shell that stays as it is, client only: correcting [bug 6](KNOWN_BUGS.md#6) on purpose changes the screenshot. Shells that grow, fade or touch walls later aren't reached |
| `r_lightning.c` | 2 | 2 | Two beams that don't move, client only. A texture with slightly different random numbers changes the screenshot. Beams that move their texture, and a texture from a file, aren't reached |
| `r_modules.c` | 3 | 2 | Start, a new map, a restart and the end, client only. Parts that don't start, aren't told about the map or stop in the wrong order make the test fail. Losing the graphics device isn't reached |
| `r_sky.c` | 3 | 3 | Two boxes with images, with two ways to name their files, client only. Sides that are turned wrongly change the screenshots if they are in view. The top and the clouds of Quake's maps aren't reached; the demos have clouds |
| `r_sprites.c` | 1 | 1 | A sprite of each kind, and a label at each edge of the screen, client only. Slightly wrong transparency or angles change the screenshots |
| `r_stats.c` | 5 | 3 | The graph, client only. Lines with swapped ends change the screenshots. The text of `r_speeds` isn't compared, because it has times |
| `dpvsimpledecode.c` | 5 | 8 | A video with sound, client only. Not noticing its end makes the test fail. Its picture isn't compared, because the engine never shows it ([bug 103](KNOWN_BUGS.md#103)) |
| `taskqueue.c` | 6 | 2 | Light that bounces off walls, client only: tasks in each frame, with four other threads in the Rust version. Ignoring the order of tasks makes the test fail |
| `sv_save.c` | 2 | 4 | The server and the client load a game, save it, load that and save it again. They also load files from Quake, with Windows line ends, of another version, cut off, and with a missing map. The saved files and messages are compared. Entities that aren't put into the world, or texts in the wrong place, make the test fail |
| `cap_avi.c` | 9 | 9 | A whole recorded video with 24 pictures of an odd size and sound, client only. Wrong colors, padding or flags in the index make the test fail. Videos with several parts, without sound, on a full disk or to a pipe aren't reached |
| `cl_collision.c` | 7 | 6 | 40 entities of the client's program and 300 traces between them. A wrong margin for missiles makes the test fail. Hits on other players and on moving parts of the map aren't reached |
| `sv_demo.c` | 2 | 2 | A demo that the server records for a player, with `sv_autodemo_perclient 2`, and that the client then plays, client only. A wrong size makes the test fail |
| `cl_demo.c` | 4 | 3 | Records a demo, plays, pauses and repeats it, and measures its speed with a fixed time for each frame, client only. A picture is compared, too. Old view angles make the test fail |
| `snd_ogg.c` | 5 | 4 | Two Ogg files, one that is repeated and one that is streamed, client only. Clearing the wrong part at the end makes the test fail. Without libvorbisfile, it only says that this is missing |
| `csprogs.c` | 7 | 4 | The client's program of the test: how it starts, what it knows about the map, and 50 things that the server shares with it. That program only draws on the screen, so programs that draw the world, as Xonotic's, aren't reached. Xonotic was played with C and with Rust instead |
| `gl_rmain.c`, memory for one frame | 4 | 2 | All memory and buffers that the renderer uses for one frame, client only. If all parts of the memory start at the same place, or buffers are used 16 bytes too late, the screenshots are blank |
| `model_brush.c`, traces | 9 | 2 | Players, objects and shots in the map of the test, on the server and the client. A box that is too small makes the test fail |
| `model_brush.c`, places | 5 | 11 | Everything the server and the client look for in the map, and light and visibility at 100 places on the server. Lost parts of the tree or a slightly wrong light make the test fail |
| `model_brush.c`, traces for Quake 1 | 8 | 12 | The map of the test is one for Quake 3, so only the traces against the boxes of players and objects. The demos use maps of Quake 1 for everything |
| `model_brush.c`, search trees | 2 | 6 | The map and models, client and server: every trace and shot uses them |
| `model_brush.c`, openings between rooms | 2 | 5 | The client finds what lights reach through them, and there is a screenshot of it |
| `model_brush.c`, Quake 3 maps | 7 | 14 | The map of the test is one, so everything there is, client and server: its nodes, brushes, surfaces, a curve and the light |
| `model_shared.c`, triangles of models | 13 | 6 | The map, a model and sprites, client and server: their directions, the order of surfaces and what is copied to the graphics card. If all vertices use the wrong part of a buffer for the texture, the screenshots differ. The mesh for the physics engine and shadow maps of single lamps are only compared by the tests |
| `model_shared.c`, materials | 6 | 4 | The materials of the test map: a curved surface with a reflection and moved normals, and a sky. The files that give a model other materials are only compared by the tests |
| `model_shared.c`, changing meshes | 5 | 2 | Everything that is drawn on the screen, beams and polygons of the client's program, client only. If triangles use the wrong corner, the screenshots differ |
| `prvm_cmds.c`, lists of texts | 8 | 1 | The server's program of the test fills a list with 150 texts, looks for some, removes, adds, joins and sorts them, writes them to a file and reads it again, and lists settings. Saved games have such lists, too. If a free place isn't used again, the test fails. `matchpattern` is the second half of this part, and only two calls test it in the engine |
| `image.c` | 17 | 17 | The sky, sprites, palettes, textures and screenshots of the test, and on the client's start also `fixtrans` with TGA files of all kinds that the engine knows, a PCX and an LMP picture. Its messages and the six files it writes are compared |
| `fs.c`, open files | 13 | 12 | Every file the engine reads or writes. The map, sounds, sprites, a model and a video of the test come from a PK3 file with compressed and stored files, the lights, pictures and another map from a PAK file. Saved games are written and read, too. If compressed files can't go back to their start, the test fails |
| `prvm_edict.c`, texts | 5 | 4 | All texts that the programs of the test use. The server's program also keeps up to 200 texts, forgets some and uses their places again. If a list loses one text when it grows, the test fails. Losing temporary texts when their buffer grows isn't noticed |
| `prvm_edict.c`, loader | 18 | 22 | All programs of the test. On the server, one is also loaded with a translation, with the lines and columns of its statements, and while a file for translators is written. It forgets a text and entities, and the messages about them are compared. Leaving out the columns, the values of settings, the translations or a reason to keep an entity makes the test fail, and so does a wrong place of a field |
| `prvm_edict.c`, entities | 6 | 48 | The entities of the map, also with angles, backslashes, comments, unknown keys and missing functions, and about 45 commands that print, read, change and watch entities and variables. An angle in the wrong direction makes the test fail |
| `zone.c` | 7 | 8 | All memory of the engine. The server also runs with the other memory system in each configuration, so C's with the Rust version and Rust's with the C version. New memory that isn't cleared makes the engine crash at the start. A copy that loses its last byte when a block changes its size isn't noticed |
| `prvm_exec.c` | 5 | 5 | All QuakeC programs of the test. One also calculates, divides by zero, changes the world, calls itself forever and never ends, on the server and the client. Its instructions, statistics, breakpoints and coverage are printed and compared |
| `cvar.c` | 5 | 7 | About 60 commands that show, make, change, save, reset and delete settings, some of them also used by the QuakeC program, on the server and the client. The messages and the saved files are compared |
| `thread_sdl.c` | 1 | 3 | Four threads that calculate light, only in the Rust version, and the locks of the engine, client only. If a lock isn't given back, the test doesn't end. Nothing in the engine uses condition variables, barriers and shared numbers |
| `snd_xmp.c` | 5 | 2 | A small module in stereo, played twice at the same time and recorded in a video, client only. Rendering it without the smooth interpolation makes the test fail. Without libxmp, it only says that this is missing |
| `cap_ogg.c` | 5 | 3 | A short video with pictures of an odd size and sound for four speakers, client only. The random numbers of its two streams and the checksums aren't compared. If the end of the pictures isn't marked, the test fails. Without libtheora and libvorbisenc, the engine writes an AVI file instead |
| `cd_shared.c` | 1 | 2 | Music from a list of two tracks, then a single one that starts in the middle, with pauses and other volumes, client only. Starting at the beginning instead makes the test fail. Maps that start music aren't reached |
| `wad.c` | 3 | 3 | The characters for text, a sprite, and a small Half-Life map with one texture of its own and two from an archive, client only. Wrong sizes, places or transparency change the screenshots |
| `model_sprite.c` | 5 | 4 | Sprites of Quake, of Half-Life in three modes, an animated one with 32 bits and one of Quake 2, seen in a screenshot. Wrong transparency or edges change it |
| `meshqueue.c` | 3 | 2 | Four transparent boards behind each other, a map with transparent surfaces, and an explosion, client only. A wrong order changes the screenshots |
| `snd_wav.c` | 3 | 4 | Twelve sounds, half of them damaged, client only: recorded in a video at a fixed frame rate, and written to a file by the audio library's thread. Wrong rates or samples change the output |
| `snd_mem.c` | 4 | 3 | The same sounds, one of them outside of the folder for sounds. Not looking there, or not in the folder, makes the test fail. |
| `snd_sdl.c` | 1 | 3 | The sounds that the audio library's thread writes to a file, and what the client wants from the library and gets, client only. Blocks of the wrong size make the test fail. The ring for playing without the thread's mixer, and a device that doesn't open, aren't reached |
| `snd_mix.c` | 2 | 8 | The same sounds, in mono and stereo, repeated, too loud, and under water. Output with 32 bits can't be reached ([bug 41](KNOWN_BUGS.md#41)) |

The runtime test (`rust/smoke`) also covers a curved surface, 1,200 traces, a bouncing entity, a client joining its own server, an explosion, and rendering one view twice. It compares two builds with each other, so it can't notice what is wrong in both.

The runtime test finds large errors, not subtle ones. Moving polygon points by 1/32 unit makes it fail, but widening one tolerance by the same amount doesn't. The differential tests are what catches those.

The demo test ([rust/difftest](rust/difftest/README.md)) replays the player's input of four demos in the server, plays five demos in the client, and compares every frame. To see what it notices, faults were put into the Rust code on purpose, so far in 57 files:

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
| `collision.c` | Surfaces off by 1/32 unit | Yes, almost all frames differ |
| `com_msg.c` | Positions rounded in another way | Yes, from the fifth message to the player on |
| `sv_move.c` | Monsters walk before they have turned far enough, or stand on lower ground | Yes, most frames differ |
| `phys.c` | Gives up too early, and searches in a smaller area | No, nothing gets stuck in the demos. The runtime test notices it |
| `sv_ents_csqc.c` | What got lost isn't sent again | No, the demos have no client program. The runtime test notices it |
| `cl_ents_nq.c` | Positions off by 1/8 unit | Yes, in the demo with Quake's protocol |
| `cl_ents_nq.c` | Things that are gone stay marked as visible | No, the client's next step corrects this. When their data stays too, the runtime test notices it |
| `sv_ents5.c` | What got lost isn't sent again | Yes, in all four simulations. The runtime test loses too little that matters for this |
| `sv_ents5.c` | Changed angles aren't sent | Yes, and the runtime test notices it, too |
| `cl_ents5.c` | Positions off by 1/8 unit | Yes, in four of five playbacks, and the runtime test notices it, too |
| `cl_ents5.c` | Things that are gone stay | Yes, in the same playbacks. The runtime test doesn't notice it |
| `com_game.c` | A wrong name for Quake in the table | No, the name is only printed. The runtime test notices it |
| `r_modules.c` | Parts of the renderer aren't told about a new map | Yes, in all five playbacks, and the runtime test notices it, too |
| `cl_ents_qw.c` | Positions off by 1/8 unit | No, no demo is from QuakeWorld. The runtime test notices it |
| `snd_mem.c` | Only looks in one place for a sound | No, the demos run without sound. The runtime test notices it |
| `model_sprite.c` | A wrong right edge | Yes, in three of the four simulations, and the runtime test notices it, too |
| `sv_ents.c` | The last entity is left out | Yes, in all four simulations, and the runtime test notices it, too |
| `r_lightning.c` | Slightly wrong random numbers in the texture | No. The runtime test notices it |
| `r_explosion.c` | Shells clipped correctly where they start | No. The runtime test notices it |
| `r_sprites.c` | Sprites with half of their opacity | No. The runtime test notices it |
| `snd_sdl.c` | Only half of each block is mixed | No, the demos run without sound. The runtime test notices it |
| `r_sky.c` | No clouds | Yes, in three of the playbacks and simulations, by the number of things drawn |
| `r_stats.c` | The statistics are never set back to 0 | Yes, in all five playbacks |
| `dpvsimpledecode.c` | The end of a video isn't noticed | No, the demos have no videos. The runtime test notices it |
| `taskqueue.c` | Tasks don't wait for those before them | No. The runtime test notices it |
| `sv_save.c` | Loaded entities aren't put into the world | No, the demos don't load games. The runtime test notices it |
| `cap_avi.c` | Chunks of an odd size aren't padded | No, the demos don't record videos. The runtime test notices it |
| `cl_collision.c` | Parts of the map are ignored | Yes, in one of five playbacks |
| `sv_demo.c` | A wrong size before each message | Yes, in all four simulations. The runtime test notices it, too |
| `cl_demo.c` | The view angles of the message before | Yes, in four of five playbacks. The runtime test notices it, too |
| `snd_ogg.c` | No Ogg files are loaded | No, the demos run without sound. The runtime test notices it |
| `cd_shared.c` | Music always starts at the beginning | No, the demos run without sound. The runtime test notices it |
| `cvar.c` | The whole number of a setting stays the same when it changes | Yes, in the playbacks: lights and particles differ and it gets much slower. So does the runtime test, where the client leaves the game |
| `thread_sdl.c` | A lock isn't given back | Yes, the client hangs. So does the runtime test |
| `snd_xmp.c` | No smooth interpolation | No, the demos run without sound. The runtime test notices it |
| `cap_ogg.c` | The end of the pictures isn't marked | No, the demos don't record videos. The runtime test notices it |
| `csprogs.c` | The view that the program chose isn't used | No, the game of the demos has no such program |
| `gl_rmain.c`, memory for one frame | All parts of the memory start at the same place | Yes, the client hangs in the first playback. The runtime test notices it, too |
| `model_alias.c` | Quake's models are half as large | Yes, in four of nine simulations and playbacks. The runtime test notices it, too, in the screenshots |
| `model_brush.c`, traces | A box that is too small | Yes, in one of the simulations. The runtime test notices it, too |
| `model_brush.c`, places | Parts of the tree are left out when a box is searched | Yes, in six of nine simulations and playbacks. The runtime test notices it, too |
| `model_brush.c`, search trees | Brushes are missing in the tree | Yes: 867 instead of 920 traces hit a brush, the first at once. In the arena, all 1,280 frames of the simulation and 857 of 1,273 of the playback differ. The maps of LibreQuake have no such brushes, so they stay identical |
| `model_brush.c`, openings between rooms | Each opening faces the wrong side in one of its two rooms | Yes, in the client: the screenshot with what lights reach through openings differs in 8,621 pixels. Leafs without contents: no |
| `model_brush.c`, Quake 3 maps | Red and green are mixed up in the samples of light | Yes, in the server, with the first place. The same mistake only in the texture made of the samples: no, no screenshot shows it |
| `model_shared.c`, triangles of models | Texture coordinates come from the start of the buffer | No, they compare no pictures. The runtime test notices it |
| `model_shared.c`, materials | Reflections use the coordinates of the texture | Not tried. The runtime test notices it in the screenshots |
| `model_shared.c`, changing meshes | Triangles use the wrong corner | No, they compare no pictures. The runtime test notices it in a screenshot |
| `prvm_cmds.c`, lists of texts | A free place in a list isn't used again | No, their games hardly use such lists. The runtime test notices it |
| `image.c` | TGA files are upside down | No, they compare no pictures. The runtime test notices it in the screenshots |
| `fs.c`, open files | Compressed files can't go back to their start | No, the archives of their game don't need it. The runtime test notices it |
| `prvm_edict.c`, texts | The last character of temporary texts is missing | No, the games of the demos hardly use them |
| `prvm_edict.c`, loader | The places of two fields are swapped | Yes, the simulations end with an error. The runtime test notices it, too |
| `prvm_edict.c`, entities | An angle is stored in the wrong direction | Yes, in three of nine simulations and playbacks. The runtime test notices it, too |
| `zone.c` | The last byte is lost when a block changes its size | No, neither by the runtime test. Only the differential tests notice it. If new memory of 4 KiB or more isn't cleared, the server crashes at the start and the clients of the demos hang |
| `world.c` | All cells of the grid shifted by one | No, the objects found are the same |
| `mathlib.c` | A wrong sign when a direction points straight up | No |
| `matrixlib.c` | Scale off by 0.01% when inverting | No |
| `fractalnoise.c`, `filematch.c`, `utf8lib.c`, `palette.c`, `meshqueue.c` | One each: a wrong average, `?` in patterns, long characters, shirt colors, the place of the sky | No |

What it doesn't notice is left to the differential tests and the runtime test.

Not covered by any automatic test: real sound cards, menus, live keyboard and mouse input, network play between two machines, real graphics drivers.

## Played by people

| Date | Game | Build | Result |
|---|---|---|---|
| 2026-12-23 | Xonotic, on Martin's PC | Most likely the Windows test build of `ab4a94dd`, which has the first seven replacements, up to `com_infostring.c` | Works, and felt smoother than the original. That is an impression, not a measurement. How long it was played, and whether sound and saving were checked, isn't known |

The replacements after the first seven haven't been played with.

## Unresolved issues

These are about the build and the replacements. Bugs of the original C code are in [KNOWN_BUGS.md](KNOWN_BUGS.md).

1. C stays the default. The first seven replacements (all up to `com_infostring.c`, at `e10d4473`) were compared with C on LibreQuake 0.09 and Nexuiz 2.5.2, on Linux with software OpenGL: all 79 maps load in the dedicated server with matching output, the frames of three demos are identical, and an 80-second match between bots logs the same events. Windows and graphics drivers weren't part of that comparison, but one person has [played Xonotic](#played-by-people) with them.
2. `BSDmakefile` can't be used: it includes `makefile.inc`, which has GNU make conditionals. This is also the case in `master`. GNU make on BSD is untested.
3. The Visual Studio project builds C only.
4. The Windows build has compiler warnings about unused variables from GCC 16, so only the Linux build treats warnings as errors.
5. macOS ships GNU make 3.81. It lacks a function that the makefile uses to notice changed compiler flags or a changed `DP_RUST`, so run `make clean` there after changing either.
6. The sound that the audio library's thread mixes differed once between the C and the Rust client on Windows, at `51bd6d17`. The run didn't say where, and 102 runs on Linux were identical, half of them on a busy machine. Most likely the thread and the client's main part got in each other's way, but that isn't proven. The runtime test now says where the sounds differ and repeats this part up to twice.
