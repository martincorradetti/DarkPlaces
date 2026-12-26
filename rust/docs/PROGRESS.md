# Progress

Last updated: 2026-12-26

| Stage | State |
|---|---|
| 1. Self-contained code | All 10 files migrated, C is still the default |
| 2. Engine services | All 10 files migrated, and the memory system, `zone.c`, C is still the default |
| 3. Collision and world | All 4 parts migrated: `collision.c`, `world.c`, `cl_collision.c` and all traces of `model_brush.c` |
| 4. Files and formats | 8 files migrated: `wad.c`, `palette.c`, `snd_wav.c`, `com_game.c`, `model_sprite.c`, `model_alias.c`, `dpvsimpledecode.c`, `snd_ogg.c` |
| 5. Network | 11 files migrated: `cl_ents.c`, `cl_ents4.c`, `cl_ents5.c`, `cl_ents_nq.c`, `cl_ents_qw.c`, `protocol.c`, `sv_ents.c`, `sv_ents_nq.c`, `sv_ents4.c`, `sv_ents5.c`, `sv_ents_csqc.c` |
| 6. QuakeC | `prvm_exec.c`, which runs the programs, `csprogs.c`, the client's program, and `prvm_edict.c`, which loads them and has their entities and texts, are migrated |
| 7. Server, client, sound | 13 files migrated: `snd_mem.c`, `snd_mix.c`, `snd_sdl.c`, `sv_move.c`, `phys.c`, `taskqueue.c`, `sv_save.c`, `cap_avi.c`, `sv_demo.c`, `cl_demo.c`, `cd_shared.c`, `cap_ogg.c`, `snd_xmp.c` |
| 8. Renderer | 7 files migrated: `meshqueue.c`, `r_explosion.c`, `r_lightning.c`, `r_modules.c`, `r_sky.c`, `r_sprites.c`, `r_stats.c` |

68 of 118 C files have a Rust replacement, and parts of `model_brush.c`, `model_shared.c`, `gl_rmain.c`, `prvm_cmds.c` and `fs.c`: about 43,000 of 138,471 code lines. Of `world.c`, only the 200 lines that aren't about the physics engine ODE are counted. About 2,100 of those are the table of upper and lower case letters in `utf8lib.c`. All are off by default. The first seven gave the same results as C with the maps and three demos of two real games, see [BUILD_STATUS.md](../../BUILD_STATUS.md). On 2026-12-23 Martin played Xonotic on a real PC, most likely with a build that has these seven, and it worked. The others haven't been played with.

The eight files from `protocol.c` to `snd_mix.c` in the table below were written in parallel and then compared with the C code by an independent reviewer, who found one difference (corrected). The files before them were checked by the tests, but not by a second reader. `sv_move.c`, `phys.c`, `sv_ents_csqc.c`, `cl_ents_nq.c`, `sv_ents5.c`, `cl_ents5.c`, `cl_ents.c`, `cl_ents4.c`, `com_game.c`, `r_modules.c`, `cl_ents_qw.c`, `snd_mem.c`, `model_sprite.c`, `sv_ents.c`, `r_lightning.c`, `r_explosion.c`, `r_sprites.c`, `snd_sdl.c`, `r_sky.c`, `r_stats.c`, `dpvsimpledecode.c`, `taskqueue.c`, `sv_save.c`, `cap_avi.c`, `cl_collision.c`, `sv_demo.c`, `cl_demo.c`, `snd_ogg.c`, `cd_shared.c`, `cap_ogg.c`, `snd_xmp.c`, `thread_sdl.c`, `cvar.c`, `prvm_exec.c` (with `prvm_execprogram.h`), `csprogs.c`, the traces and places of `model_brush.c` and the texts of `prvm_edict.c` were reviewed later in the same way: no difference that the engine can reach, except for the bitrate of key frames in `cap_ogg.c` with extreme settings (corrected) and which statement `prvm_exec.c` names while debugging (corrected). The reviewer of `prvm_edict.c` found no difference for programs that aren't damaged, added five tests and tried 20 deliberate mistakes; the four of those that no test noticed are partly covered now. The reviewer of `zone.c` found the same behaviour; slow long lists were corrected.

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
| `wad.c` | Same images, sizes, messages and open files for 5,000 random `gfx.wad` files, 3,000 rounds with other archives and 20,000 textures, damaged ones included | Finding a picture 77%, making an image 68% faster; opening an archive equal | C |
| `meshqueue.c` | Same calls in the same order for up to 12,000 random scenes with up to 5,000 surfaces, with settings out of range and errors while drawing | 20 surfaces 43% faster, 2,000 equal | C |
| `snd_wav.c` | Same sounds, samples and messages for 300,000 files, most of them damaged, and 100,000 of noise | Loading 5% faster, fetching samples 15 to 18% slower | C |
| `snd_mix.c` | Bit-identical output, positions and video sound over 16,000 blocks with 12 channels, for 1 to 8 speakers and 8, 16 and 32 bits | Sounds between 12% faster and 15% slower, converting to 16 bits 40 to 48% slower | C |
| `sv_move.c` | Same calls of the engine with the same numbers in the same order, same results and entities, for 60,000 random monsters in made-up landscapes with three actions each, also when the game changes something or stops meanwhile | Checking the ground 6% faster, looking for a way 3% slower, a single step 23% slower | C |
| `phys.c` | Same traces with the same numbers in the same order, same results and places for 150,000 random boxes in made-up landscapes, on server and client, with exact traces and with a few sizes of boxes | 3 to 15% slower, not counting the traces | C |
| `sv_ents_csqc.c` | Same bytes, same calls of the game and same memory of what was sent, for 400 random connections with up to 600 messages each, with lost messages, updates that are refused or too large, and changes by the game meanwhile | A message 10 to 14% slower, dealing with a lost one 22% faster | C |
| `cl_ents_nq.c` | Same entities, bit for bit, same errors and same space for 6,000 random clients that read two messages each, with all protocols, damaged messages and any combination of changes | 15 to 26% faster | C |
| `sv_ents5.c` | Same bytes, same messages on the console and same memory of what was sent, for 1,200 random games of up to 90 frames, with messages that arrive, get lost or are too small, attached objects, animations and skeletons | 17 to 32% faster | C |
| `cl_ents5.c` | Same entities, same poses of bones, same errors and same messages on the console for 2,500 random clients that read up to 6 frames each, a fifth of them damaged | 32% faster | C |
| `cl_ents.c` | Same entities, same history and same messages on the console for 600 random clients that read up to 80 frames each, a fifth of them damaged, for 40,000 single updates, and for 360 frames with up to 65,536 entities | 4% slower | C |
| `cl_ents4.c` | Same entities, same history and same messages on the console for 500 random clients that read up to 80 frames each, a sixth of them damaged and a sixth with frames that get lost | 4% slower | C |
| `cl_ents_qw.c` | Same players and entities, same snapshots, view, errors and messages on the console for 3,000 random clients of QuakeWorld servers that read up to 20 messages each, a quarter of them with damaged ones | Entities 5% slower, a player 12% slower | C |
| `sv_ents.c` | Same updates, frames, choice of entities and messages on the console for 200,000 random updates, 520 histories of up to 140 frames and 3,000 clients with all protocols, while the game changes something or stops. For DP1 to DP3 compared with a C version that copies the entities ([bug 7](../../KNOWN_BUGS.md#7)) | A message 29% faster, frames of DP1 to DP3 31% slower | C |
| `snd_mem.c` | Same files tried in the same order, same results and messages for 200,000 random names and files, with and without support for music modules; same buffers for 20,000 formats | Sounds that are loaded already 27%, a missing one 9%, a buffer 6% faster | C |
| `com_game.c` | Same variables, calls and messages for all 38 games with each directory of the table, for 200,000 random programs with up to three changes of directories, and for 30,000 that were built for one game | Changing directories 41% faster, starting 16% slower | C |
| `model_sprite.c` | Same models, images, messages and errors for 60,000 random sprites of Quake and Half-Life and 40,000 of Quake 2, on client and server | Equal, with 32 bits 4% slower | C |
| `r_modules.c` | Same calls and messages in the same order for 100,000 random sequences of up to 60 steps, in which the parts of the renderer also use the list themselves or stop the frame | Starting and stopping equal, a lost device 13% slower | C |
| `r_lightning.c` | Same corners, triangles, textures and messages, bit for bit, for 40,000 random sequences of beams, settings, maps and restarts | Equal | C |
| `r_explosion.c` | Same traces, shells, textures and calls for drawing, bit for bit, for 2,500 random sequences with over 25,000 shells drawn, also when a frame is abandoned | With collisions 22% faster, without 7% slower | C |
| `r_sprites.c` | Same pictures, places, lights and messages, bit for bit, for 60,000 random scenes of up to 4 sprites of all kinds, with mixed pictures and different views | 11 to 20% faster | C |
| `snd_sdl.c` | Same sound, calls and messages for 20,000 random sequences with a made-up device, which differs from what is wanted and sometimes doesn't work | Equal | C |
| `r_sky.c` | Same files, textures, messages, variables and models, bit for bit, for 20,000 random sequences of skies, commands, frames, settings, new maps and restarts | Drawing equal, changing the sky 11% faster | C |
| `r_stats.c` | Same texts, lines, settings and data, bit for bit, for 4,000 random sequences of frames, reports, settings and screens | Hidden 23% faster, text 2% slower, graph 11% faster | C |
| `dpvsimpledecode.c` | Same pictures, texts, sounds and errors for 6,000 random videos with blocks of all kinds and sizes, 20,000 files that are incomplete or changed, and 50,000 formats of pixels | 38 to 62% faster | C |
| `taskqueue.c` | Same tasks in the same order, and the same threads and memory, for 6,000 random sequences, in which threads work when the test says so. Real threads are only tested in Rust | Without threads 36% faster. With four threads and four processors on Windows, the runtime test takes as long as with C (14.9 and 14.6 seconds) | C |
| `sv_save.c` | Same files, byte by byte, for 3,000 random games, and the same state, messages and errors after loading 4,000 files, many of them damaged | Equal | C |
| `cap_avi.c` | Same bytes, written to the same places in the same order, for 6,000 random videos of all sizes and speeds, also on full disks and to pipes. Long videos with up to 603 GiB are simulated | Pictures equal, start and end 41% faster, sound 17% slower | C |
| `cl_collision.c` | Same results, bit for bit, for 360,000 random traces and 240,000 selections in 18,000 scenes, and the same places in the world | Short traces 8 to 14% slower, long ones 18% faster to 9% slower, linking 22% faster | C |
| `sv_demo.c` | Same files, byte by byte, and same messages, for 14,000 random games, in which three players record demos at the same time | Messages 42% faster, a whole demo with a name 16% faster | C |
| `cl_demo.c` | Same files, messages, commands and state for 30,000 random clients, which record and play demos, and same results for 300 measurements with up to 11 runs | Recording a message 35% faster, playing a whole demo 3% slower, `timedemo` equal | C |
| `snd_ogg.c` | Same samples, messages and calls to the library for 12,000 random files of a made-up library and 600 files with the real libvorbis 1.3.7, and the same steps when it is missing | Loading and streaming equal, samples that are decompressed already 19 to 22% slower | C |
| `cd_shared.c` | Same files looked for, sounds, settings and messages for 40,000 random games with commands, lists of tracks, volumes and frames | Equal | C |
| `cap_ogg.c` | Same calls of the libraries with the same contents, and same bytes in the file, for 5,000 random videos and settings with made-up libraries, and 141 complete files with the real libogg 1.3.5, libtheora 1.1.1 and libvorbis 1.3.7. Libraries that are missing | Without the time that the libraries take: pictures 21% and sound 15% faster | C |
| `snd_xmp.c` | Same samples, messages and calls to the library for 12,000 random files of a made-up library, and 200 modules with the real libxmp 4.6.0. Libraries that are missing or too old | Equal | C |
| `thread_sdl.c` | Same calls to SDL and same results for 20,000 random sequences with a made-up SDL, and the same counts when real threads meet at a barrier and take turns | See the benchmarks. SDL does most of the work | C |
| `cvar.c` | Same settings, messages, saved files and values in QuakeC programs for 4,000 random sequences of calls, 20,000 vectors, long texts and large numbers | See the benchmarks | C |
| `prvm_exec.c` | Same variables, fields, statistics and messages for each instruction with 600 random cases, 30,000 random programs with calls, jumps and errors, and 4,000 calls of the functions that print something | Calling functions of the program is about 22% faster and using fields of entities 8% faster. Loops that only calculate with numbers are about 25% slower, see below | C |
| `csprogs.c` | Same calls of the program with the same variables, and the same entities, view, messages and demos, bit for bit, for 12,000 random sequences of what the engine asks for, 1,500 starts with programs from files, downloads and demos, 600 changes of the number of entities, and 4,000 parts of downloads. The program is made up by the test and changes what a real one can change. Xonotic does the same with C and Rust | Preparing a frame about 40% faster, reading entities 5% faster, adding an entity to the scene 12% slower (5 nanoseconds) | C |
| `gl_rmain.c`, memory and buffers for one frame (9 functions, 200 code lines) | Same allocations, buffers, copies, settings, messages and statistics for 120 random sequences of 300 to 400 steps and data as large as a buffer, and nothing overwrites anything else | Memory 5% faster, buffers 6 nanoseconds slower for each copy | C |
| `model_brush.c`, traces through trees (9 functions, 570 code lines) | Same results, bit for bit, for 1 million traces of points, lines, boxes and brushes through 2,000 random models, some with trees over 900 nodes deep, and models without a tree | Points 15%, lines 34 to 44% and boxes 31 to 48% faster | C |
| `model_brush.c`, places in a map (11 functions, 590 code lines) | Same results, bit for bit, for 234,000 places in 3,000 random maps, trees that are up to 1,400 nodes deep, and 120,000 calculations of what is visible | Finding places and testing boxes about 50% faster, what is visible around a place 26%, light 21%, lines of sight 2% slower | C |
| `model_brush.c`, traces for Quake 1 (17 functions, 755 code lines) | Same results, bit for bit, for 320,000 traces each of points, lines, lines to surfaces and boxes through 4,000 random maps with trees for all sizes, some of them of Half-Life, for the light at as many points, for trees 2,000 nodes deep, the edges of lighted pictures, very short ways, and for 400,000 traces against a box | Lines 11 to 15%, boxes 11 to 13% and light 18% faster, lines to surfaces from 30% faster to 2% slower. What is at a point 21% slower, 9 nanoseconds | C |
| `model_brush.c`, search trees of models (1 function, 114 code lines) | Same trees, bit for bit, in as many bytes for 3,000 random models with brushes, curves and other triangles, some of them parts of a map | 14 to 22% faster. The memory of the model doesn't get larger while a tree is built anymore | C |
| `model_brush.c`, openings between rooms (7 functions, 349 code lines) | Same openings, boxes, parents, contents and warnings, bit for bit, for 1,500 random trees with 170,000 openings, where all solid space is one leaf and parts have their own nodes | In the next row | C |
| `model_brush.c`, loader of Quake 3 maps (22 functions, 1,520 code lines) | Same models, lists, trees, textures, messages and number of bytes for 1,500 random maps of all three versions, with curves, own and other lightmaps, directions, grids of light and all settings, for three as large as real ones, and for the Xonotic maps `afterslime`, `leave_em_behind`, `runningmanctf` and `stormkeep`. Same error for 25 kinds of mistakes | A map with 35,000 vertices loads 8% faster, with and without openings | C |
| `model_shared.c`, triangles of models (14 functions, 500 code lines) | Same directions, bit for bit, for 3,000 random meshes, same triangles without those that have no area, places in memory, shadow and collision meshes, order of surfaces, buffers and messages for 500 to 3,000 random cases each, some with more vertices than 16 bits can count | Normals, shadow meshes, removing triangles and copying to the graphics card 17 to 24% faster; directions of textures 24% slower, 3 nanoseconds for each triangle while loading | C |
| `model_shared.c`, materials (12 functions, 1,273 code lines) | Same materials, layers, textures, messages and blocks of memory for 3,000 random sets of material files, and for 2,000 of files that give a model other materials | Reading 2,000 materials 8% faster, using them 10% faster | C |
| `model_shared.c`, meshes that change in each frame (7 functions, 290 code lines) | Same numbers of vertices, materials, surfaces, order, sizes, buffers and messages for 150 random series of up to 6 frames, and one with 2,500 materials and 77,500 vertices | Letters on the screen 8% slower, about 1 nanosecond for each vertex; preparing a mesh 23% faster | C |
| `prvm_cmds.c`, lists of texts and the search for texts (19 functions, 680 code lines) | Same results, texts, places, flags, files, messages, errors and memory blocks for 3,000 random programs with 80 steps each, 600 sorted lists, 19,000 searches, and texts and lists that are too long. On Windows, C puts texts that count as equal in another order than on Linux; Rust does it as on Linux everywhere | Setting a text about 6 nanoseconds slower, reading one 3; joining, searching and sorting 2 to 4 times as fast; listing settings 34% slower | C |
| `image.c` (35 functions, 1,870 code lines) | Same pixels, sizes, messages, files and memory blocks for random TGA, PCX, LMP and WAL files, whole searches for an image with random files and settings, and random sizes for all changes of images | Copying pixels 51 to 69% faster, halving 33 to 80%, colors as amounts of light 41%, smooth resizing 21%. Turning an image by 90 degrees 72% slower and resizing without smoothing 73%, both less than 0.1 milliseconds for 256x256 pixels. Normal maps and repairing transparent edges 10% slower | C |
| `fs.c`, open files (20 functions, 640 code lines) | Same bytes, positions, results, messages, files and memory blocks for 1,000 random files with 40 steps each, 500 archives with compressed and stored files, 400 blocks of compressed data, and whole files. These are real files, on Linux and with the C library of Windows | Opening and reading equal, up to 4% slower or 5% faster; reading single bytes from memory 25% faster; decompressing a whole block of 800 KB 3 times as fast, because its buffer grows faster; writing a whole file 10% slower | C |
| `prvm_edict.c`, texts (7 functions, 190 code lines) | Same numbers, texts, lists, messages and errors for 4,000 random programs with 100 steps each, 1,200 texts at once and 256 MiB of temporary texts | Reading a text 15% faster, temporary ones 2 to 9% slower, the others equal | C |
| `prvm_edict.c`, loader (22 functions, 1,520 code lines) | Same programs down to each statement, variable, name and place, messages, settings, translations, memory blocks and errors for 300 random programs in all three formats, and for each error that C knows. Same forgotten texts and entities in 400 programs, and the same search for unused texts in 250 over 14 frames. Same for the three programs of Xonotic, in four languages | A program with 30,000 statements 6 to 7% faster, Xonotic's equal, searching for unused texts 7% slower (70 nanoseconds in a frame) | C |
| `prvm_edict.c`, entities (48 functions, 1,350 code lines) | Same entities, variables, texts, messages, files, results and errors for 1,800 random programs with 40 steps each and 1,500 odd maps, and the same entities used again for 3,000 sequences of times | Loading the entities of a map 74% faster, finding names 66%, making entities 14%, writing them 7% slower | C |
| `model_alias.c` (27 functions, 3,480 code lines) | Same models, images, messages and errors for 1,500 random files of each of the seven formats and 168 large ones, and the same vertices, bones, tags and traces in three random poses of each. The same for all 485 models of Xonotic | Moving vertices 21% faster to 26% slower (less than 3 microseconds for 1,000 vertices), traces equal to 14% slower, tags 17% faster. Loading a model with 1,000 vertices and 30 frames equal to 10% slower, for MDL, MD2 and MD3 12 to 29% (at most 0.4 milliseconds) | C |
| `zone.c` (21 functions, 840 code lines) | Same contents, sizes, places in the block, order, lists, messages, settings and errors for 2 million random requests, for arrays and for pools with many blocks, on Linux and Windows. In Xonotic, both need the same memory, and 0.1% of the time | With counters, which C doesn't have: about 3 nanoseconds more for each block, which takes 17 with C, large ones equal, freeing a pool 11% slower, arrays 4 to 51% faster | C |

Times are the fastest of 200 samples on a shared 4-core x86-64 machine, GCC 13 at the engine's release flags against rustc 1.97 or 1.100. Differences under 5% are noise. Repeat with `cargo bench` in `rust/oracle`.

## Engine checks

Build, platform and test status is in [BUILD_STATUS.md](../../BUILD_STATUS.md). In short, the server and the client build, run and behave the same with and without the replacements, on Linux and Windows, on a generated map.

## Intended differences from C

Bugs of the C code are listed in [KNOWN_BUGS.md](../../KNOWN_BUGS.md). Defined behaviour is kept.

- `gl_rmain.c`, memory for one frame: a negative `r_framedatasize` is the smallest size. In C, it depends on the computer.
- `model_brush.c`, traces for Quake 1: the light of surfaces with a picture that is one sample wide or high can differ.
- `model_brush.c`, openings between rooms: nodes have no list of openings, only leafs do.
- `model_brush.c`, loader of Quake 3 maps: messages about surfaces without enough vertices, about long keys and about damaged files can differ, and so can lightmaps with irregular sizes.
- `model_alias.c`: messages about wrong triangles, missing images and names that are too long can come before or after others than in C, because the whole file is read before the model is built.
- `zone.c`: messages about the memory name `zone.rs` and its lines. `mem_mutex` and `sentinel_seed` can't be used by other files, which none does. Names of pools that are too long are cut without a warning of the compiler. The check values around blocks come from the system's random numbers; the engine's own random numbers stay the same. On Windows, other threads can use the memory while one waits for more. If the check value in front of a block or pool is wrong, the message says `unknown` instead of where it was allocated. The options `MEMCLUMPING` and `FILE_BACKED_MALLOC`, which are off, don't exist in Rust.
- `zone.c`: `DP_ALLOC=c` or `DP_ALLOC=rust` chooses its version separately from the others.
- `zone.c`: the "actual" sizes of `memlist` and `memstats` are right. In C, they grow by 16 bytes with each block that is freed ([bug 197](../../KNOWN_BUGS.md#197)).
- `zone.c`: the commands `memreport`, `memtop`, `memframe` and `memcheck` only exist in the Rust version, and with `DP_ALLOC_DIAG=1` also `memmark`, `memleaks`, `memnotices`, the settings `memory_go_on` and `memory_reports`, a strict mode and one with protected pages, see [MEMORY.md](MEMORY.md). `memlist` and `memstats` are as in C, and don't include what Rust code uses outside of the pools.
- `sv_ents.c`: frames of the protocols DP1 to DP3 are remembered with their entities ([bug 7](../../KNOWN_BUGS.md#7)). Still nobody can join, because of the other part of this bug. Angles are compared as on x86.
- `EntityFrame_AddFrame_Server`, `EntityFrame_WriteFrame`, `EntityState_DeltaBits`, `EntityState_WriteExtendBits` and `EntityState_WriteFields` don't exist in the Rust build. Nothing else calls them.
- `EntityFrameQW_AllocDatabase` and `EntityFrameQW_FreeDatabase` don't exist in the Rust build. Nothing else calls them.
- Beams of lightning: if the place in the texture doesn't fit in an `int`, it is the nearest one that does. C leaves this undefined.
- DPV videos: `dpvsimpledecode_error` doesn't exist in the Rust build. Nothing else uses it. The other functions can only be called through `clvideo_t`, as `cl_video.c` does.
- `csprogs.c`: `cl_reqfields` and `cl_reqglobals` don't exist in the Rust build. Nothing else uses them. Numbers of fields that don't fit in an `int` become the lowest `int`, as in C on x86.
- `prvm_exec.c`: if a calculation has two different NaNs, the compiler decides which one is the result, in C as in Rust. If vectors partly overlap, C can use old numbers, depending on the optimization. The Rust version calculates one number after the other, as the C code is written.
- `cvar.c`: a setting of the engine that replaces one with the same name also gets its other names, and those of a deleted setting are freed.
- `cvar.c`: `FILLALLCVARSWITHRUBBISH` in `cvar.c`, which is switched off, has no effect on the Rust version.
- `thread_sdl.c`: `THREADDISABLE` and `THREADDEBUG` in `thread.h`, which are switched off, have no effect on the Rust version.
- `snd_xmp.c`: only replaced if libxmp is loaded when the engine starts, which is the default (`DP_LINK_XMP=dlopen`). A player that can't start is freed.
- `cap_ogg.c`: the list `mapping` can't be used by other files in the Rust build, which none does. If one of the libraries can't start to compress, recording stops with a message.
- `cd_shared.c`: the seven variables for lists of tracks, `music_playlist_active` to `music_playlist_sampleposition`, can't be used by other files in the Rust build, which none does. The settings are the same.
- `snd_ogg.c`: builds with `-DLINK_TO_LIBVORBIS` in `CC` or `CFLAGS_EXTRA` keep using the C file.
- `cl_demo.c`: `CL_PlayDemo`, `CL_PlayDemo_f`, `CL_Record_f` and `CL_TimeDemo_f` can't be called from other files in the Rust build, which none does. The numbers before each message are read and written with fewer calls.
- `sv_demo.c`: the size and the angles before each message are written with one call instead of four.
- `cl_collision.c`: the list of what a search has found belongs to each thread, instead of one for all of them. The message about too many entities, which can't happen, is gone.
- Recorded videos: sound that doesn't fit in an `int` is cut off, and what isn't a number becomes silence. C leaves this undefined.
- Saved games: numbers that don't fit in an `int` become the nearest one that does.
- `r_stats.c`: seven variables that nothing else uses don't exist in the Rust build: `r_stat_name`, `r_speeds_timestring`, `speedstringcount`, `r_speeds_longestitem`, `r_timereport_temp`, `r_timereport_current` and `r_timereport_start`. Times that don't fit in an `int`, for a frame of over 35 minutes, become the largest number.
- `r_modules.c`: `rendermodule` doesn't exist in the Rust build. Nothing else uses it.
- `com_game.c`: if a very long name for the lists of servers is cut off, the warning names a line of the Rust file.
- WAD files: names with 16 characters are never found; valid ones have at most 15. Lists and `gfx.wad` are in Rust's memory, so `memlist` doesn't show them.
- Dedicated servers can load WAD files ([bug 29](../../KNOWN_BUGS.md#29)).
- `-texgamma`, `-texcontrast` and `-texbrightness` without a value are ignored ([bug 30](../../KNOWN_BUGS.md#30)). Brightness that doesn't fit in an `int` counts as 0, as in C on x86.
- Damaged WAV files are refused with a message. So are damaged sprites, also those with impossible sizes or with a last scene that has no picture.
- Sounds with a negative speed are silent. Samples that don't fit in an `int` become the loudest there are, and something that isn't a number becomes silence. In C both depend on the processor.
- Errors about an entity or a field that a QuakeC program doesn't have name a line in `program.rs`, not the line of the caller.
- `cl_ents_nq.c`: transparencies of the Nehahra movie that don't fit in an `int` count as the smallest one, as in C on x86.
- `EntityState5_WriteUpdate` doesn't exist in the Rust build. Nothing else calls it.
- `cl_ents5.c`: the names SHADOW, LIGHT and NOSELFSHADOW aren't printed for `developer_networkentities 2`, because these flags can't be sent.
- Monsters: flags and directions that don't fit in an `int` become the smallest one, as in C on x86. If a trace hits something without saying what, the ground is the world. The counters `c_yes` and `c_no` don't exist in the Rust build. Nothing uses them.
- `EntityFrameQuake_WriteFrame` sends positions and angles that don't fit in an `int` as 0. C leaves that undefined.
- The queue of transparent surfaces is in Rust's memory. If all of them are exactly at the viewer, they count as nearest, as in C on x86.
- `protocolversioninfo`, `host_quakepal` and the 8 variables `mqt_*` and `trans_*` don't exist in the Rust build. Nothing else uses them. `defaultstate` is read-only, so writing to it crashes. No C code does.
- `DP_SMALLMEMORY`, which no makefile sets, isn't supported by `snd_mix.c`'s replacement either.
- 5 functions of `collision.c` don't exist in the Rust build: `Collision_BoundingBoxOfBrushTraceSegment`, `Collision_Cache_Init`, `Collision_CalcPlanesForTriangleBrushFloat`, `Collision_ClipTrace_Line_Sphere` and `Collision_PointInsideBrushFloat`. Nothing else calls them. Neither does the memory pool `collision_mempool`: the cache for traces uses Rust's memory, so `memlist` doesn't show it.
- `Collision_NewBrushFromPlanes` without corners gives a box around the origin.
- The number of traces that `r_speeds 1` shows is only counted on 64-bit machines.
- `World_EntitiesInBox` and `World_LinkEdict` also work for boxes that reach more than 2^31 cells far. In C, the result depends on the compiler ([bug 21](../../KNOWN_BUGS.md#21)).
- With the physics engine ODE (`DP_LINK_ODE`, off by default), `world.c` and `csprogs.c` stay in C, also with `DP_RUST=enabled`. Builds with `DP_SMALLMEMORY`, which no makefile sets, don't work with the Rust version, because their QuakeC programs are laid out differently.
- `PRVM_Prog_Load`: damaged programs can end with other messages. The memory for translated texts is laid out differently, and messages about the memory name other files and lines.
- `World_ClearLink`, `World_InsertLinkBefore` and `World_RemoveLink` don't exist in the Rust build. Nothing else calls them.
- `mdfour_begin`, `mdfour_update` and `mdfour_result` don't exist in the Rust build. Nothing calls them.
- Negative lengths count as zero.
- `CRC_Block_CaseInsensitive` only lowers ASCII letters. The C file follows the process locale, which the engine never sets.

- `stringlistsort` keeps the order of strings that only differ in case, or keeps the first of them. In C it depends on the C library which one comes first.
- `listdirectory` has no limit for the length of paths. In C, longer ones are cut off. Android's replacement for listing directories isn't supported.
- On Windows, `listdirectory` only lists directories. In C, a path without `/` at the end lists everything that begins with its last part. No caller passes one.
- `matchpattern` takes time in proportion to the lengths of text and pattern.
- Curved surfaces with an even number of columns or rows are ignored. The map loader rejects them first.
- `BIH_Build` without leafs makes an empty root node. The engine never does this.
- 13 functions of `mathlib.c` don't exist in the Rust build: the four `BoxPlaneCorner` ones, `Math_RandomSeed_Reset`, `Math_rand64`, both `Math_randomrange` ones, `R_ConcatRotations`, both `RadiusFromBounds` ones, `RotatePointAroundVector` and `VectorVectorsDouble`. Nothing calls them.
- 10 functions of `matrixlib.c` don't exist in the Rust build: `Matrix4x4_Blend`, `Matrix4x4_CopyRotateOnly`, `Matrix4x4_CopyTranslateOnly`, `Matrix4x4_FromArrayDoubleGL`, `Matrix4x4_SimpleUntransform`, three of the `Matrix4x4_ToArray` ones, `Matrix4x4_ToOrigin3Quat4Float` and `Matrix4x4_Transpose`. Nothing else calls them.
- The setting `MATRIX4x4_OPENGLORIENTATION` in `matrixlib.h`, which no build uses, isn't supported.
- `identitymatrix`, `vec3_origin`, `ixtable` and `m_bytenormals` are read-only, so writing to them crashes. No C code does. `ixtable` is filled at build time, not by `Mathlib_Init`.
- `Mathlib_Init` no longer tests the random number generator at each start. The differential tests cover it.
- `LoopingFrameNumberFromDouble` with a result that doesn't fit in an `int` gives the nearest one that does. C leaves this undefined.
- `noise4f` with coordinates beyond 2^31 gives some value. C leaves this undefined.
- Info strings with an empty last key or value end there.
- `InfoString_SetValue` no longer cuts off text after the changed key beyond 16 KiB. No caller has a buffer that large.
- Positions and angles that are too large for an `int` are sent as 0 in 8 or 16 bits, as C does on x86. C leaves this undefined.
- `u8_mbstowcs`, `u8_wcstombs`, `utf8_lengths` and `utf8_range` don't exist in the Rust build. Nothing else uses them.
- `u8_quake2utf8map` is read-only, so writing to it crashes. No C code does.
- `Mod_Skeletal_AnimateVertices_Generic` and `Mod_Skeletal_AnimateVertices_SSE` run the same code. Bones and frames that don't exist have no influence, or the pose without any movement. Negative values of `r_skeletal_debugbonecomponent` count from the end.
- `Portal_CheckPolygon` and `Portal_CheckBox` don't exist in the Rust build. Nothing calls them.
- `Portal_Visibility` ignores the corners of an opening beyond 256, and planes beyond 1,024.
- `SVBSP_AddPolygon`: a fragment callback must not access the tree. No caller passes one.

## Benchmarks over 10% slower

- `COM_InitGameType`: about 0.1 microseconds more, once when the program starts.
- `R_Modules_DeviceLost`: 3 nanoseconds more for 12 parts, when the graphics device is lost.
- `Mem_Alloc` and `Mem_Free`: about 3 nanoseconds more for each block because of the counters, and 4 more with a lock, as in the client, where a block of 64 bytes takes 41 with C. Xonotic uses about 500 blocks per second in a match. Knowing where each block comes from costs 60 to 90 nanoseconds, only in builds with `DP_ALLOC_DIAG=1`.
- `EntityStateQW_ReadPlayerUpdate`: 6 nanoseconds more for each player that a QuakeWorld server tells about, because two functions in C have to say where everything is.
- `EntityFrame_WriteFrame`: about 0.4 microseconds more for 60 entities, only with the protocols DP1 to DP3, which nobody can join.
- `cap_avi.c`, sound: about 0.5 microseconds more for a block of 2,048 samples, which is 12 microseconds for a second of video. Probably because of numbers that don't fit.
- `CL_TracePoint` and `CL_TraceBox`, short traces: 10 to 20 nanoseconds more for each one. Long ones are between 18% faster and 9% slower.
- `snd_ogg.c`, samples that are decompressed already: about 40 nanoseconds more for 1,000 frames, in the same kind of loop as in `snd_wav.c`.
- `InfoString_GetValue`: about 0.05 microseconds more for the last key of a player's string. It runs when a player joins or changes a setting, and for each server in the server list.
- `Q3PatchTesselationOnX`: 0.03 microseconds more for a surface of 9x9 control points. It runs twice for each curved surface when a map loads, so a map with 10,000 of them loads less than 1 millisecond slower.
- `MSG_Write` with Quake's protocol: about 0.2 microseconds more for 32 entities, partly to check for numbers that don't fit. The C code takes between 0.65 and 0.9 microseconds, depending on where the linker puts it; the Rust code always takes 0.87. DP7, the default, is faster than C.
- `Matrix4x4_ToBonePose7s`: about 6 nanoseconds more per bone, partly to check for numbers that don't fit, which C leaves undefined. It runs when a model is loaded, and when a server sends a skeleton that QuakeC controls.
- `Mod_Skeletal_AnimateVertices_SSE`, positions alone: about 1.3 to 3 microseconds more for a model with 60 bones and 4,000 vertices. It runs for shots at such models, for example; drawing them happens in a shader, unless `r_glsl_skeletal` is off.
- `AnglesFromVectors`: about 17 nanoseconds more per call with Rust 1.100. With 1.97 it was as fast as C. The reason isn't known yet.
- `BoxOnPlaneSide`: about 0.3 nanoseconds more per call. It runs many times per frame, for what is in view, so 100,000 calls cost 0.03 milliseconds more. An earlier version of this page said 3 to 8% slower; repeated runs of the same code show 10 to 14% on a quiet machine.
- `SVBSP_AddPolygon`, queries: about 0.07 microseconds more per triangle. Clearing the space for cut polygons, which C doesn't do, is part of it; the rest isn't explained. It runs when a light with shadows is loaded, not every frame, unless `r_shadow_realtime_dlight_svbspculling` is on (off by default).
- `u8_tolower` and `u8_toupper`: about 2 nanoseconds more per letter beyond ASCII. The C version is a list of all 2,084 letters, the Rust one looks for the range that a letter is in. Only QuakeC uses them, to convert text.
- `prvm_exec.c`: about 0.2 nanoseconds more per instruction in programs that only calculate with numbers. C jumps from each instruction to the next one with an extension of GCC and Clang that Rust doesn't have, the Rust version goes through one shared jump. Real programs also call functions and use entities, which is faster.
- `World_EntitiesInBox`, small boxes: 2 to 5 nanoseconds more per search, partly to check for numbers that don't fit, which C leaves undefined. Traces and movement search a few times per object and frame.
- `S_MixToBuffer`: a block of 1,024 frames, which is 21 milliseconds of sound at 48 kHz, takes up to 7 microseconds more with 32 sounds in mono or stereo. Converting to 16 bits is 0.6 microseconds of that, or 2 with 8 speakers, because numbers that don't fit are checked, which C leaves undefined.
- Fetching samples of WAV files: about 18 nanoseconds more per 1,000 samples.
- `SV_movestep`: about 23 nanoseconds more per step of a monster, not counting the traces, which take most of the time in a game. Each field of the entity is looked up again, because code of the game can change it.
- `PHYS_NudgeOutOfSolid`: 2 to 15% slower in different runs, at most 16 nanoseconds per call, not counting the traces.
- `EntityFrameCSQC_WriteFrame`: 0.3 microseconds more for a message about 60 entities, not counting the game's own code.
- `u8_strlen`: single runs are up to 22% slower, but repeated ones give between 1% faster and 18% slower for the same code. The machine is shared, so this counts as equal.

## Next

The steps for each file are in the [Rust README](../README.md#replacing-a-c-file). Stages 1 to 3 are complete. Files that are too large are replaced [in parts](../README.md#replacing-a-part-of-a-file). The order now follows what costs the most time in Xonotic.

## Reproducing the analysis

Needs `gcc`, `make`, `ctags`, `binutils`, `libsdl2-dev`, `libjpeg-dev` and Python 3. `SRC` is a clone at commit `6d754e43`; build in a separate copy, `BUILD`.

```sh
sed -i 's/^cvar_t r_vis_bouncevis;/extern &/' "$BUILD/render.h"
make -C "$BUILD" sdl-debug && make -C "$BUILD" sv-debug
OBJ="$BUILD/build-obj/debug"
python3 rust/tools/analyze.py "$SRC" "$OBJ/darkplaces-sdl" "$OBJ/darkplaces-dedicated" rust/docs/analysis/data
python3 rust/tools/migration_order.py rust/docs/analysis/data
python3 rust/tools/runtime_diff.py rust/docs/analysis/data CONSOLE_LOG...
```

A console log for the last script is the engine's output, colour codes removed, after `cvarlist` and `cmdlist`.
