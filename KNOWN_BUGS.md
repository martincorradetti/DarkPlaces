# Known bugs in the original C code

Ordinary bugs found in the C code of DarkPlaces during the migration to Rust. They are recorded here and **not fixed**, neither in C nor in the Rust replacements.

- **What Rust does:** a replacement keeps the defined behaviour that players, mods and servers can observe, also when it is wrong.
- **Numbers that are missing** aren't public.
- **What was checked:** each entry says whether the bug was seen happening ("reproduced") or only found by reading the code. Proposed solutions haven't been applied, except where an entry says that one was tried in a scratch copy.
- **Line numbers** are those of this branch. Entries keep their number, new ones go to the end.

| # | Bug | Where | Effect | Checked | In Rust so far |
|---|---|---|---|---|---|
| [1](#1) | Setting defined in a header | `render.h` | Doesn't link with current GCC | Reproduced | Already changed, to be able to build |
| [3](#3) | Dedicated server without a map | `sv_main.c` | Crash | Reproduced | Not migrated |
| [4](#4) | `-sessionid` cut off | `host.c` | Sessions can share a lock by mistake | Reproduced | Not migrated |
| [5](#5) | Large lights lose shadow culling | `gl_rsurf.c` | Slower | Reproduced | Not migrated |
| [6](#6) | Explosion shells not clipped | `r_explosion.c` | Shell starts inside walls | Reproduced | Same as C |
| [7](#7) | Protocol DP3 | `sv_ents.c` | Nobody can join | Reproduced | Same effect, only one of two causes |
| [8](#8) | Protocol DP4 | `sv_ents4.c` | Nobody can join | Reproduced | Same as C |
| [10](#10) | Bones on dedicated servers | `model_alias.c` | Shots at models hit the wrong place | Reproduced | Same as C |
| [11](#11) | Per-player demos without the player's input | `sv_user.c` | Incomplete recordings | Found by the demo tests | Not migrated |
| [12](#12) | Edge directions of brushes overwritten | `collision.c` | Collisions with turned doors are slightly wrong | Reproduced | Same as C |
| [13](#13) | Box around a moving brush | `collision.c` | None, nothing calls it | Reproduced | Left out |
| [15](#15) | Planes that should be left out of a brush | `collision.c` | Extra work in each trace | Reproduced | Same as C |
| [17](#17) | Edges are moved, not only turned | `collision.c` | Collisions with turned doors are slightly wrong | Reproduced | Same as C |
| [18](#18) | `allsolid` is the wrong way round | `collision.c` | Mods can take a stuck object for a free one | Reproduced | Same as C |
| [19](#19) | `collision_debug_tracelineasbox` | `collision.c` | Lines miss objects | Reproduced | Same as C |
| [20](#20) | Cache for traces after it grows | `collision.c` | Some traces are done twice | Reproduced | Same as C |
| [21](#21) | Extremely large boxes | `world.c` | Mods don't find objects | Reproduced | Avoided |
| [22](#22) | `sv_areastats` and `cl_areastats` | `world.c` | Always show 0 nodes | Reproduced | Same as C |
| [23](#23) | Point traces in Quake 1 maps | `model_brush.c` | Mods and the engine aren't told that a point is in a wall | By reading | Not migrated |
| [25](#25) | Messages from before a protocol change | `sv_user.c` | Players are dropped | Reproduced | Not migrated |
| [26](#26) | Frames and models over 255 that become small | `sv_ents_nq.c` | Wrong animation or model with old protocols | Partly reproduced | Same as C |
| [27](#27) | More objects than fit in a message | `sv_ents_nq.c` | Some are never visible with old protocols | By reading | Same as C |
| [29](#29) | WAD files on dedicated servers | `wad.c` | Server stops when it loads some Half-Life maps | Reproduced | Avoided |
| [30](#30) | `-texgamma` and two others as the last argument | `palette.c` | Crash at the start | Reproduced | Avoided |
| [31](#31) | Images that aren't freed | several | A little memory is lost | Partly reproduced | Mostly the same as C |
| [32](#32) | WAD files are opened again for each map | `wad.c` | More open files and memory over time | By reading | Same as C |
| [33](#33) | Undefined calculation | `meshqueue.c` | None on common machines | By reading | Avoided |
| [35](#35) | WAV files with 24 or 32 bits | `snd_wav.c` | Noise | Reproduced | Same as C |
| [37](#37) | Delayed sounds | `snd_mix.c` | Start up to 2,048 samples too early | Reproduced | Same as C |
| [38](#38) | Fast sounds | `snd_mix.c` | Some never end, or aren't repeated | Reproduced | Same as C |
| [40](#40) | One speaker | `snd_mix.c` | Half as loud, and one side of videos is silent | By reading | Same as C |
| [41](#41) | Sound with 32 bits | `snd_main.c` | Never used, although it is the default | Reproduced | Not migrated |
| [42](#42) | Diagonal of 215 instead of 225 degrees | `sv_move.c` | Monsters walk 10 degrees off | Reproduced | Same as C |
| [43](#43) | `nudgeoutofsolid` in client programs | `phys.c` | Wrong obstacles | By reading | Same as C |
| [44](#44) | Lost messages about shared entities | `sv_ents_csqc.c` | Some are sent again without need | By reading | Same as C |
| [45](#45) | Shared entity that is too large for a message | `sv_ents_csqc.c` | The rest of the message is lost | By reading | Same as C |
| [46](#46) | Lost message about a shared entity that the game withdraws | `sv_ents_csqc.c` | The client keeps it | Reproduced | Same as C |
| [47](#47) | Lost messages about shared entities after a new level | `sv_main.c` | Changes can be missing for a while | Partly reproduced in tests | Not migrated |
| [48](#48) | More is sent again than needed after packet loss | `sv_ents5.c` | More data | By reading | Same as C |
| [49](#49) | Skeletons with more than about 8 bones | `sv_ents5.c` | The server shuts down | Reproduced | Same as C |
| [50](#50) | New poses of a skeleton | `sv_ents5.c` | They aren't sent | By reading | Same as C |
| [52](#52) | A check for space looks at the wrong buffer | `sv_ents5.c` | None | By reading | Left out |
| [58](#58) | A skeleton that the server doesn't use any more | `cl_ents5.c` | The last pose stays | Reproduced | Same as C |
| [59](#59) | Full history of the client | `cl_ents.c` | Everything disappears for a moment, protocols DP1 to DP3 | Reproduced | Same as C |
| [60](#60) | Things that come back into sight | `cl_ents.c` | They glide from their old place, protocols DP1 to DP3 | By reading | Same as C |
| [63](#63) | Movements with the protocols DP1, DP4 and DP5 | `cl_input.c` | The server drops the player | Reproduced with DP1 | Not migrated |
| [65](#65) | `-dq` and `-edu2p` | `com_game.c` | The engine doesn't start | Reproduced | Same as C |
| [66](#66) | `-openquartz` and `-battlemetal` | `com_game.c` | Quake runs instead | Reproduced | Same as C |
| [67](#67) | Names of programs with "ad" | `com_game.c` | Arcane Dimensions runs instead | Reproduced | Same as C |
| [68](#68) | Errors about game directories | `fs.c` | The text is missing | By reading | Not migrated |
| [73](#73) | A QuakeWorld snapshot that is built on itself | `cl_ents_qw.c` | Entities appear twice, then the connection ends | Reproduced in a test | Same as C |
| [74](#74) | `r_draw2d 0` while loading | Not known | The client sometimes crashes | Reproduced | Same as C |
| [75](#75) | Half-Life's sprites with mode 2 | `model_sprite.c` | Wrong colors | Reproduced | Same as C |
| [76](#76) | Messages about sprites | `model_sprite.c` | A wrong number, missing characters | By reading | Same as C |
| [77](#77) | Full history of the server | `sv_ents.c` | The numbers of frames start again, protocols DP1 to DP3 | Reproduced in a test | Same as C |
| [78](#78) | `r_lightningbeam_qmbtexture` | `r_lightning.c` | Works the wrong way round | Reproduced in a test | Same as C |
| [79](#79) | The end of an explosion | `r_explosion.c` | Other explosions disappear, too | Reproduced in a test | Same as C |
| [86](#86) | `r_showspriteedges 1` | `r_sprites.c` | Some pictures of a sprite are missing | By reading | Same as C |
| [87](#87) | Labels at the edge of the screen | `r_sprites.c` | Some aren't turned | By reading | Same as C |
| [88](#88) | Upright sprites from above | `r_sprites.c` | They disappear | By reading | Same as C |
| [89](#89) | Sound with a thread | `snd_main.c` | A block can be silent | By reading | Not migrated |
| [90](#90) | Sound with 32 bits | `snd_sdl.c` | Noise on big-endian computers | By reading | Same as C |
| [91](#91) | `snd_restart` | `snd_sdl.c` | The audio library is never closed | By reading | Same as C |
| [92](#92) | Skies with images that aren't square | `r_sky.c` | Garbled | By reading | Same as C |
| [93](#93) | `loadsky` with a wrong name | `r_sky.c` | It says that the sky is set | By reading | Same as C |
| [94](#94) | `r_speeds_graph 1` | `gl_draw.c`, `r_stats.c` | Flat parts are invisible | Reproduced | Same as C |
| [95](#95) | Extreme settings of the graph | `r_stats.c` | No lines, or a place outside of the screen | By reading | Same as C |
| [103](#103) | `playvideo` | `cl_video.c` | A checkerboard instead of the picture | Reproduced | Not migrated |
| [104](#104) | The end of a video | `dpvsimpledecode.c` | Another sound can stop | By reading | Same as C |
| [105](#105) | Incomplete videos | `dpvsimpledecode.c` | No error | Reproduced in a test | Same as C |
| [106](#106) | Several threads for tasks | `taskqueue.c` | Only the first one works | By reading | Same as C |
| [107](#107) | Threads for tasks | `taskqueue.c` | They use a processor without work | By reading | Same as C |
| [108](#108) | A thread that can't be started | `taskqueue.c` | The engine waits forever | By reading | Same as C |
| [109](#109) | Tasks that are done | `r_shadow.c` | Results could be seen too early | By reading | Not migrated |
| [110](#110) | Texts in saved games | `sv_save.c` | Backslashes double, quotes cut the text off | Reproduced | Same as C |
| [111](#111) | The time in saved games | `sv_save.c` | Less exact | Reproduced in a test | Same as C |
| [112](#112) | Styles of light in saved games | `sv_save.c` | Some are lost | By reading | Same as C |
| [113](#113) | `cl_capturevideo_framestep` above 1 | `cap_avi.c` | The length in the file is too large | By reading | Same as C |
| [114](#114) | Videos with an odd size | `cl_screen.c` | They stay odd | Reproduced | Not migrated |
| [115](#115) | Videos with an odd size to a pipe | `cap_avi.c` | A warning for each picture | Reproduced in a test | Same as C |
| [116](#116) | A full disk while recording | `cap_avi.c` | Noticed too late | Reproduced in a test | Same as C |
| [117](#117) | An empty recorded video | `cap_avi.c` | It ends with an error | Reproduced in a test | Same as C |
| [118](#118) | `DP_VIDEO_CAPTURE=disabled` | `snd_main.c` | It doesn't compile | Reproduced | Not migrated |
| [119](#119) | Points as missiles | `cl_collision.c` | Monsters can be missed | By reading | Same as C |
| [120](#120) | Entities without a size | `cl_collision.c` | Only boxes hit them | By reading | Same as C |
| [121](#121) | `solid` between 4 and 5 | `cl_collision.c` | Not marked as a part of the map | By reading | Same as C |
| [125](#125) | `record` with a map and a track | `cl_demo.c` | It says the wrong track | By reading | Same as C |
| [126](#126) | `record` twice without a connection | `cl_demo.c` | The first file stays open | By reading | Same as C |
| [127](#127) | Median of `timedemo` | `cl_demo.c` | Wrong with negative numbers | By reading | Same as C |
| [128](#128) | `timedemo` with a missing file | `cl_demo.c` | The console closes anyway | By reading | Same as C |
| [135](#135) | The end of streamed Ogg files | `snd_ogg.c` | A short silence | Reproduced in a test | Same as C |
| [140](#140) | The same music again | `cd_shared.c` | It starts from the beginning | By reading | Same as C |
| [141](#141) | Music that has ended | `cd_shared.c`, `snd_main.c` | Another sound can be stopped or changed | By reading | Same as C |
| [142](#142) | `cd info` | `cd_shared.c` | Wrong numbers | Reproduced in a test | Same as C |
| [143](#143) | `cd eject` | `cd_shared.c` | Music goes on | Reproduced in a test | Same as C |
| [146](#146) | Ogg videos of an odd size | `cap_ogg.c` | The last column or row has wrong colors | By reading | Same as C |
| [147](#147) | A full disk while recording Ogg | `cap_ogg.c` | Not noticed | Reproduced in a test | Same as C |
| [152](#152) | Music modules skip | `snd_xmp.c` | Clicks, a few times per second | Reproduced in a test | Same as C |
| [153](#153) | Modules that can't start | `snd_xmp.c` | Uses more and more memory | Reproduced in a test | Corrected |
| [154](#154) | Barriers | `thread_sdl.c` | Threads can wait forever | By reading | Same as C |
| [155](#155) | Barriers | `thread_sdl.c` | Their memory isn't freed | By reading | Same as C |
| [156](#156) | Settings | `cvar.c` | A second name can equal the name of another setting | Compared with C | Same as C |
| [159](#159) | Settings | `cvar.c` | One that replaced another can't be changed by the engine | By reading | Same as C |
| [160](#160) | Threads | `taskqueue.c` | Tasks can be lost while threads stop | Reproduced in a test | Same as C |
| [161](#161) | Client programs | `csprogs.c` | The wrong entity is linked when memory for entities grows | By reading | Same as C |
| [164](#164) | Lines of sight in Quake 3 maps | `model_brush.c` | The wrong point is compared with the box that is looked for | Reproduced in a test | Same as C |
| [165](#165) | Moving parts of a map without brushes | `model_brush.c` | May collide like the whole map | By reading | Not migrated |
| [166](#166) | A message about broken triangles | `model_shared.c` | Counts the wrong list | By reading | Not migrated |
| [167](#167) | Traces of a point against surfaces | `model_brush.c` | Use the brushes instead | By reading | Same as C |
| [169](#169) | QuakeC programs with many texts | `prvm_edict.c` | Use more and more memory | Reproduced in a test | Same as C |
| [172](#172) | Places near walls | `model_brush.c` | The nearest place outside of a wall is calculated wrongly | By reading | Same as C |
| [174](#174) | Sounds in client programs | `csprogs.c` | The names of sounds fill the buffer for temporary texts | Compared with C | Same as C |
| [175](#175) | Unused texts of programs | `prvm_edict.c` | They are never freed | Compared with C | Same as C |
| [176](#176) | Programs that can't be loaded | `prvm_edict.c` | Their memory is never freed | Compared with C | Same as C |
| [177](#177) | Columns in `.lno` files | `prvm_edict.c` | Ignored if the file ends after them | Compared with C | Same as C |
| [178](#178) | New settings for vectors of programs | `prvm_edict.c` | Belong to the wrong variable | Compared with C | Same as C |
| [179](#179) | Entities in the test for leaks | `prvm_edict.c` | An error instead of a message | Compared with C | Same as C |
| [180](#180) | "actual" size in `memlist` | `zone.c` | Grows with each block that is freed | By reading | Not migrated |
| [185](#185) | `prvm_fields` | `prvm_edict.c` | Shows no fields for small programs | Reproduced in a test | Same as C |
| [186](#186) | Backslashes in entities | `prvm_edict.c` | Stay in the texts of later keys | Reproduced in a test | Same as C |
| [187](#187) | The key "angle " with a space | `prvm_edict.c` | Isn't read as an angle | Reproduced in a test | Same as C |
| [188](#188) | Saved states of entities | `prvm_edict.c` | A wrong number in a message | Compared with C | Same as C |
| [189](#189) | Breakpoints for fields | `prvm_edict.c` | Messages are missing or wrong | Compared with C | Same as C |
| [190](#190) | `prvm_edictcount` | `prvm_edict.c` | The help names another command | Compared with C | Same as C |
| [191](#191) | Unknown functions in saved games | `prvm_edict.c` | A space is missing | Compared with C | Same as C |
| [192](#192) | Breakpoints for wrong entities | `prvm_edict.c` | Programs can't be loaded anymore | By reading | Same as C |
| [193](#193) | Loading entities | `prvm_edict.c` | A setting stays after an error | By reading | Same as C |
| [196](#196) | Too little memory on Windows | `zone.c` | Waits for minutes instead of half a second | By reading | Same as C |
| [197](#197) | `memlist` and `memstats` | `zone.c` | The "actual" size only grows | Reproduced in a test | Corrected |
| [199](#199) | `buf_copy` | `prvm_cmds.c` | The texts of the first list are lost, and the second stays as it was | Reproduced in a test | Same as C |
| [200](#200) | `buf_implode` | `prvm_cmds.c` | The separator is also before the first text | Reproduced in a test | Same as C |
| [201](#201) | `buf_loadfile` | `prvm_cmds.c` | A file stays open, or a list gets a line that isn't in the file | Reproduced in a test | File closed, the line as in C |
| [202](#202) | `bufstr_find` and `matchpattern` | `prvm_cmds.c` | Patterns that start with `*` miss texts | Reproduced in a test | Same as C |
| [206](#206) | `Image_Resample32Lerp` | `image.c` | The last rows of images that get much higher are missing | Reproduced in a test | Same as C |
| [207](#207) | `fixtransparentpixels` | `image.c` | The memory for repaired edges is never freed | Reproduced in a test | It is freed |
| [208](#208) | `fixtrans` | `image.c` | Stops at the first image that can't be loaded | Reproduced in a test | Same as C, but the results are freed |
| [215](#215) | `FS_UnGetc` | `fs.c` | The next bytes replace the one that was put back | Reproduced in a test | Same as C |
| [216](#216) | `FS_Close` | `fs.c` | Memory is lost if closing fails | By reading | It is freed |
| [222](#222) | `Mod_ValidateElements` | `model_shared.c` | The message counts mistakes for the wrong list | Reproduced in a test | Same as C |
| [223](#223) | `Mod_ShadowMesh_AddVertex` | `model_shared.c` | Undefined conversion of negative numbers, slow on ARM | Reproduced in a test | Defined for all numbers |
| [229](#229) | `Mod_LoadTextureFromQ3Shader` | `model_shared.c` | Layers around the main one are loaded, but never drawn | Read in the code | Same as C |
| [230](#230) | `Mod_LoadQ3Shaders` | `model_shared.c` | A closing brace at the end of a line only counts in the first material file | Reproduced in a test | Same as C |
| [231](#231) | `Mod_LoadQ3Shaders` | `model_shared.c` | `animclampmap` repeats the texture | Reproduced in a test | Same as C |
| [232](#232) | `Mod_LoadQ3Shaders` | `model_shared.c` | The names of a game's own flags aren't freed if there are no material files | Read in the code | They are freed |
| [233](#233) | `Mod_LoadSkinFiles` | `model_shared.c` | A mesh without a material gets the one of an earlier line | Reproduced in a test | Same as C |
| [234](#234) | `Mod_ZYMOTICMODEL_Load`, `Mod_DARKPLACESMODEL_Load` | `model_alias.c` | Small models move less precisely than they could | Read in the code | Same as C |
| [235](#235) | `Mod_PSKMODEL_Load` | `model_alias.c` | A part of a PSK file with an unknown name isn't skipped | Read in the code | Same as C |
| [266](#266) | A renderer restart | `gl_rmain.c` | Loses about 62 KB of memory each time in Xonotic | Reproduced | Not migrated |

## 1

**A header defines a setting instead of declaring it**

- **Location:** `render.h:526`, `cvar_t r_vis_bouncevis;`
- **Reproduce:** build the upstream version with GCC 10 or newer. The linker reports 92 duplicate symbols.
- **Solution:** `extern cvar_t r_vis_bouncevis;`
- **State:** the only entry that is already changed in C on this branch, because nothing could be built without it. The change came before the rule to leave the C code alone. So did two others that newer compilers and the strict build ask for: `fs.c` checks the result of `getcwd`, and `gl_rsurf.c` has a cast and moved declarations.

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
- **Reproduce:** set `cl_particles_explosions_shell 1` and fire a rocket at a wall. Parts of the shell start behind the wall. The first corner always starts in the middle, also without a wall. The runtime test has such an explosion.
- **Solution:** `VectorCopy(trace.endpos, e->vert[j]);`
- **In Rust:** the same as in C.

## 7

**Nobody can join a server with protocol DP3**

- **Location:** two places in `sv_ents.c`.
  - Lines 132-138, `EntityState_WriteFields`: angles are written with 16 bits, but the client reads 8 bits. By reading, DP1, DP2 and DP4 are affected too.
  - From line 216, `EntityFrame_AddFrame_Server`: it gets a list of pointers to entities, but doesn't store the entities.
- **Reproduce:** `sv_protocolname DP3`, start a map and join. The client stops with "Bad server message".
- **Solution:** write 8 bits for those protocols, and copy the entities one by one through their pointers. With both changed in a scratch copy, a client joined and played the test map.
- **In Rust:** the angles are the same as in C, so still nobody can join. The entities are copied.

## 8

**Nobody can join a server with protocol DP4**

- **Location:** at least the angles of [bug 7](#7) and the movements of [bug 63](#63). There may be more.
- **Reproduce:** `sv_protocolname DP4`, start a map and join.
- **Solution:** both of those first, then try again.
- **In Rust:** the protocol doesn't work either: the client stops with "Bad server message".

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

## 15

**Planes without a face stay in a brush**

- **Location:** `collision.c`, `Collision_NewBrushFromPlanes`. A comment says that planes whose face was clipped away are left out, but they are kept.
- **Reproduce:** make a brush from the six planes of a box and a seventh one far outside. `numplanes` is 7. Reproduced with a small program.
- **Solution:** only add a plane once its face has at least three corners. Results of traces could change slightly, so compare them first.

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

## 25

**A new protocol drops all players at the next level**

- **Location:** `sv_user.c`, `SV_ReadClientMessage`. Messages that a player sent before knowing about the new protocol are read as if they used it.
- **Reproduce:** join a server with DP7, then enter `sv_protocolname QUAKE; changelevel <map>`. The server prints `SV_ReadClientMessage: unknown command char 0` and drops the player.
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

**A calculation with an undefined result**

- **Location:** `meshqueue.c:99-111`, `R_MeshQueue_RenderTransparent`: if everything transparent is exactly at the viewer, or with `r_transparent_sortmaxdist 0`, something that isn't a number is converted to `int`.
- **Reproduce:** by reading.
- **Solution:** use a factor of 0 if the largest distance is 0.

## 35

**WAV files with 24 or 32 bits play as noise**

- **Location:** `snd_wav.c:235-246`. They are accepted, but everything except 16 bits is played as 8 bits.
- **Reproduce:** play a WAV file with 24 bits. The runtime test has one.
- **Solution:** convert them to 16 bits, or refuse them.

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

**Client programs that get things out of walls use the server's fields**

- **Location:** `phys.c`, `PHYS_NudgeOutOfSolid`. For entities of the client's program (CSQC) it calls `SV_GenericHitSuperContentsMask`, which looks for the fields at the places of the server's program, instead of `CL_GenericHitSuperContentsMask`.
- **Reproduce:** by reading.
- **Solution:** choose the function by program, as for the traces.
- **In Rust:** the same as in C.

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
- **In Rust:** the same error.

## 50

**New poses of a skeleton aren't sent**

- **Location:** `sv_ents5.c:161`, `EntityState5_DeltaBits`. The state of an entity only has a pointer to its bones, and `VM_UpdateEdictSkeleton` (`prvm_cmds.c:250`) writes new poses to the same place. So this compares the memory with itself, and clients only get a pose when something else makes it necessary, such as a loss.
- **Reproduce:** by reading.
- **Solution:** keep a copy of the poses, or a number that changes with them, in the client's database.
- **In Rust:** the same place counts as no change, as in C.

## 52

**A check for enough space is never true**

- **Location:** `sv_ents5.c:493`, `EntityFrame5_WriteFrame`. "If there isn't at least enough room for an empty svc_entities, don't bother" looks at the temporary buffer, which is always empty here, instead of the message. The caller makes sure that there are 25 bytes, but other updates can have used them.
- **Reproduce:** by reading. The updates in front leave enough space, so nothing happens.
- **Solution:** `msg->cursize + 11 > maxsize`.
- **In Rust:** left out.

## 58

**The last pose of a skeleton stays**

- **Location:** `cl_ents5.c:131-186`, `EntityState5_ReadUpdate`. When the server goes back from a skeleton to normal animations, the client reads them, but keeps the skeleton, and `cl_main.c:1252` prefers it. The entity stays in its last pose until it goes out of sight and comes back.
- **Reproduce:** set `skeletonindex` of an entity to 0 while `sendcomplexanimation` stays 1. In a test, both versions still have the skeleton after such a message.
- **Solution:** clear `s->skeletonobject` for types 0 to 3.
- **In Rust:** the same as in C.

## 59

**Everything disappears when the history of the client is full**

- **Location:** `cl_ents.c:173-179`, `EntityFrame_AddFrame_Client`, called with a frame that is itself in the memory that `EntityFrame_ClearDatabase` sets to zeros. The entities that were just read are lost, and zeros are remembered as this frame. The client has already told the server that it arrived, so the next changes are applied to zeros, too, until each entity is sent completely.
- **Reproduce:** a server with protocol DP1 to DP3 that refers to the same old frame 64 times, because the player's messages get lost. The test `frames_match` in `rust/oracle/tests/cl_ents.rs` has such games.
- **Solution:** only set `numframes` to 0.
- **In Rust:** the same as in C.

## 60

**Entities glide from the place where they were last seen**

- **Location:** `cl_ents.c:313-343`, `EntityFrame_CL_ReadFrame`. All marks in `entities_active` are cleared first, and then the entities that have a mark, but aren't in the frame, should become inactive. None has one, so their `state_current.active` stays. When one is seen again, `CL_MoveLerpEntityStates` takes it for one that has moved.
- **Reproduce:** by reading. Look at a door with something behind it that moves while it is out of sight, with protocol DP1 to DP3 (after fixing [bug 7](#7)).
- **Solution:** don't clear the marks at the start.
- **In Rust:** the same as in C.

## 63

**The server drops players with the protocols DP1, DP4 and DP5**

- **Location:** `cl_input.c:2073`, `CL_SendMove`. There is no `break` after the movement of the protocols DP1, DP4 and DP5. The client goes on and sends the same movement in the format of DP6, too. The server can't read that.
- **Reproduce:** in a scratch copy where [bug 7](#7) is fixed, use `sv_protocolname DP1`, start a map and join. The server says "Unknown message sent to the server". With DP5, by reading.
- **Solution:** add the `break`. With it, a client joined and played the test map with DP1.
- **In Rust:** `cl_input.c` isn't migrated, so both builds have this.

## 65

**Deluxe Quake and EDU2 Prototype can't start**

- **Location:** `com_game.c`, `COM_ChangeGameTypeForGameDirs`. It looks for a game of the same group without a directory for mods. These two games are the only ones of their groups, and have one.
- **Reproduce:** `darkplaces-dedicated -dq` stops with "BUG: failed to find the base game!".
- **Solution:** use the game that was selected at the start if its group has no other.
- **In Rust:** the same as in C.

## 66

**`-openquartz` and `-battlemetal` run Quake**

- **Location:** `com_game.c`, `COM_ChangeGameTypeForGameDirs`. At the start, a game is only kept if it has a directory for mods. These two have none, so the first game of their group is used. For battleMETAL, the directory is wrong, too: `id1` instead of `metaldata`.
- **Reproduce:** start with one of the options. The console says "Game is DarkPlaces-Quake".
- **Solution:** always keep the selected game at the start.
- **In Rust:** the same as in C.

## 67

**Programs with "ad" in their name run Arcane Dimensions**

- **Location:** `com_game.c`, `COM_InitGameType`. The last game whose keyword is anywhere in the name of the program is used. `ad` is short and almost the last one.
- **Reproduce:** name the server `xonotic-upload` or `nexuiz-shadow`.
- **Solution:** only accept short keywords as whole words.
- **In Rust:** the same as in C.

## 68

**Errors about game directories have no text**

- **Location:** `fs.c:1657`, `1679`, `1687` and `1708`, `FS_SetGameDirs`. `abortonfail ? CON_ERROR : CON_WARN "text"` joins the text only to the second color. For errors, only the first color is printed.
- **Reproduce:** by reading. For example, use the command `gamedir` with a directory that doesn't exist.
- **Solution:** print the color with its own `%s`.
- **In Rust:** `fs.c` isn't migrated, so both builds have this.

## 73

**A QuakeWorld snapshot can be built on itself**

- **Location:** `cl_ents_qw.c`, `EntityFrameQW_CL_ReadFrame`. The new snapshot and the one it is built on are in the same place if their numbers differ by a multiple of 64. The new one is cleared first, so the old entities are gone, and those just read are copied again, until there are too many ("MAX_PACKETENTITIES").
- **Reproduce:** the test `rust/oracle/tests/cl_ents_qw.rs` has such snapshots. Real servers aren't known to send them.
- **Solution:** treat it like a snapshot that is too old.
- **In Rust:** the same as in C.

## 74

**The client sometimes crashes with `r_draw2d 0`**

- **Location:** not known. The crash happens in the graphics driver, called by `R_Mesh_Draw` for `SCR_DrawLoadingScreen`.
- **Reproduce:** start the client with `+r_draw2d 0` on a busy machine and join a server. With Mesa's software driver, it crashed in 14 of 92 attempts, and in none of 80 without the setting. The description of the setting warns: "dangerous to turn off".
- **Solution:** don't draw the picture for loading either, or ignore the setting while loading.
- **In Rust:** none of these files is migrated, so both builds have this.

## 75

**Half-Life's sprites with mode 2 have wrong colors**

- **Location:** `model_sprite.c:339`, `Mod_IDSP_Load`, `SPRHL_INDEXALPHA`. All 256 colors should be the last one of the palette, each a bit more visible than the one before. But `in += 3` moves on, so only the first one is right.
- **Reproduce:** show any sprite with this mode. The runtime test has one.
- **Solution:** remove `in += 3`.
- **In Rust:** the same as in C.

## 76

**Mistakes in the messages about sprites**

- **Location:** `model_sprite.c`. For a mode that doesn't exist, "unknown texFormat" names the size of the palette instead of the mode (line 361). "failed to load" has no new line (line 462). The message about the version of Quake 2's sprites lacks the last parenthesis. Also, the mode isn't converted on big-endian machines (line 309).
- **Reproduce:** by reading.
- **Solution:** print `rendermode`, add the characters, and use `LittleLong`.
- **In Rust:** the same as in C, except that the mode is right on all machines.

## 77

**The numbers of frames start again when the history of the server is full**

- **Location:** `sv_ents.c`, `EntityFrame_AddFrame_Server`. After 64 frames without an answer, it calls `EntityFrame_ClearDatabase`, which also forgets the numbers of the last frame and of the last one that arrived. The message then has the number 0, and the next ones begin with 1 again.
- **Reproduce:** the test `frames_match` in `rust/oracle/tests/sv_ents.rs` has such clients. Not seen in a game, because of [bug 7](#7).
- **Solution:** keep both numbers.
- **In Rust:** the same as in C.

## 78

**`r_lightningbeam_qmbtexture` works the wrong way round**

- **Location:** `r_lightning.c`, `CL_Beams_SetupExternalTexture`. `Mod_LoadTextureFromQ3Shader` returns true if it finds the texture, but then the setting is changed back to 0. So with the file, the generated texture is used anyway, and without it, beams show the picture for missing textures.
- **Reproduce:** a test with a made-up loader has both cases. In the game: set it to 1, with and without `textures/particles/lightning`. Not tried.
- **Solution:** `if (!Mod_LoadTextureFromQ3Shader(...))`.
- **In Rust:** the same as in C.

## 79

**Explosions disappear when the last one ends**

- **Location:** the end of `R_DrawExplosions` in `r_explosion.c`. `while (numexplosions > 0 && explosion[i-1].alpha <= 0) numexplosions--;` never changes `i`. So when the last explosion of the list is over, the number becomes 0, and all others can't be seen any more until there is a new one.
- **Reproduce:** a test has such explosions. In the game: set `cl_particles_explosions_shell 1`, make two explosions shortly after each other, and a third one when the first is over. It takes the first one's place, and disappears when the second one ends. Not tried.
- **Solution:** use `explosion[numexplosions-1]`.
- **In Rust:** the same as in C.

## 86

**With `r_showspriteedges 1`, only one of the mixed pictures is shown**

- **Location:** `r_sprites.c`, `R_Model_Sprite_Draw_TransparentCallback`. The loop that draws the lines uses `i`, like the loop around it, so the pictures up to number 5 are left out after the first one.
- **Reproduce:** set `r_showspriteedges 1` and look at an animated sprite with `r_lerpsprites 1`. Not tried.
- **Solution:** use another variable.
- **In Rust:** the same for these pictures.

## 87

**Some labels aren't turned at the edge of the screen**

- **Location:** `r_sprites.c`, `R_RotateSprite`. `dir[0] < MIN_EPSILON && dir[1] < MIN_EPSILON` should find pictures around their own center, but also finds those that are to the left of and below it.
- **Reproduce:** a sprite of the kind "label" with such a picture, out of view. Not tried.
- **Solution:** compare `fabs(dir[0])` and `fabs(dir[1])`.
- **In Rust:** the same as in C.

## 88

**Upright sprites disappear when seen from exactly above or below**

- **Location:** `r_sprites.c`, the kinds `SPR_VP_PARALLEL_UPRIGHT` and `SPR_FACING_UPRIGHT`. The direction to the viewer has no horizontal part then, and its length 0 is divided by.
- **Reproduce:** look straight down with such a sprite in view. The test has such views; not tried in the game.
- **Solution:** use another direction, such as the viewer's left side.
- **In Rust:** the same as in C.

## 89

**A block of sound can be silent**

- **Location:** `snd_main.c`, `S_Update`: `snd_usethreadedmixing` is set to false for a moment in each frame, and then to what it should be. If the audio thread asks for sound in between, it takes it from the ring, which is empty.
- **Reproduce:** needs unlucky timing. Not seen.
- **Solution:** calculate the new value first, and assign it once.
- **In Rust:** not migrated.

## 90

**Samples with 32 bits are always little-endian**

- **Location:** `snd_sdl.c`, `SndSys_Init`, which wants `AUDIO_F32`.
- **Reproduce:** only on a computer that stores the highest byte first, with `snd_width 4`. Not tried.
- **Solution:** `AUDIO_F32SYS`.
- **In Rust:** the same as in C.

## 91

**The audio library is never closed**

- **Location:** `snd_sdl.c`. `SndSys_Init` calls `SDL_InitSubSystem` each time, but neither `SndSys_Shutdown` nor a failure to open the device calls `SDL_QuitSubSystem`.
- **Reproduce:** `snd_restart`. No effect is known, except that SDL counts one more user each time.
- **Solution:** call `SDL_QuitSubSystem(SDL_INIT_AUDIO)` in both places.
- **In Rust:** the same as in C.

## 92

**Skies with images that aren't square are garbled**

- **Location:** `r_sky.c`, `R_LoadSkyBox`. For the names `rt`, `lf`, `up` and `dn`, rows and columns are swapped, but the texture still gets the width and height of the file.
- **Reproduce:** a sky with such names, and images of 64x32. Not tried.
- **Solution:** swap width and height if `flipdiagonal` is set.
- **In Rust:** the same as in C.

## 93

**A sky that doesn't exist counts as set the second time**

- **Location:** `r_sky.c`, `R_SetSkyBox`. It keeps the name even if no file was found, and returns true for the same name. Names over 127 characters are cut off before they are compared, so they are loaded again each time.
- **Reproduce:** `loadsky missing` twice. First it fails, then it says that the sky is set.
- **Solution:** forget the name after a failure.
- **In Rust:** the same as in C.

## 94

**Flat parts of the graph are invisible**

- **Location:** `gl_draw.c`, `DrawQ_Line`, which `r_stats.c` calls from right to left. The triangles of a line that is wider than high face away then, and aren't drawn. Other callers that draw from right to left should have the same problem.
- **Reproduce:** `r_speeds_graph 1; r_speeds_graph_filter_r quality; r_speeds_graph_maxdefault 200`. Seen in a screenshot.
- **Solution:** `DrawQ_Line` should set `MATERIALFLAG_NOCULLFACE`, or order the ends.
- **In Rust:** `r_stats.c` draws in the same order as C. `gl_draw.c` isn't migrated.

## 95

**Extreme settings of the graph don't work**

- **Location:** `r_stats.c`. `r_speeds_graph_maxtimedelta 0` divides by 0 (line 488), and a graph that is wider than the screen begins to the left of it (line 430).
- **Reproduce:** set `r_speeds_graph 1`, and one of these. Not tried.
- **Solution:** at least 1 for the first one, and at least 0 for the start.
- **In Rust:** the same as in C.

## 103

**Videos are played without their picture**

- **Location:** `cl_video.c`, `LinkVideoTexture`. It calls `Draw_NewPic` without pixels, and then `R_SkinFrame_LoadInternalBGRA` (`gl_rmain.c`, line 2574) doesn't make a texture that could be updated.
- **Reproduce:** put any DPV file into `video/x.dpv` and enter `playvideo x`. Its sound is played, but a checkerboard is shown. Seen in screenshots.
- **Solution:** give `video->imagedata` to `Draw_NewPic`. It is already there and cleared.
- **In Rust:** not migrated. `dpvsimpledecode.c` only makes the picture.

## 104

**Closing a video can stop another sound**

- **Location:** `dpvsimpledecode.c`, `dpvsimpledecode_close`. It stops the channel in which the sound of the video began. If that sound has ended, the channel can play something else by now.
- **Reproduce:** close a video whose sound is much shorter than its picture while many sounds play. Not tried.
- **Solution:** check that the channel still has the same sound.
- **In Rust:** the same as in C.

## 105

**Incomplete videos give no error**

- **Location:** `dpvsimpledecode.c`. The result of `hz_bitstream_read_blocks_read` isn't used, so what is missing in a frame doesn't change the picture, and nobody is told.
- **Reproduce:** cut off the end of a DPV file and play it. Compared in a test.
- **Solution:** use the result.
- **In Rust:** the same as in C.

## 106

**Only the first thread gets tasks**

- **Location:** `taskqueue.c`, `TaskQueue_DistributeTasks`. `enqueuethread` never changes, so all tasks go to the thread with this number. More threads don't make anything faster.
- **Reproduce:** `taskqueue_minthreads 4`. By reading.
- **Solution:** go on to the next thread after each task.
- **In Rust:** the same as in C.

## 107

**Threads without work never sleep**

- **Location:** `taskqueue.c`, `TaskQueue_ThreadFunc`. `sleepcounter` is set back to 0 in each round (line 100), so it never reaches the number at which a thread sleeps.
- **Reproduce:** `taskqueue_minthreads 1`, and look at the use of the processor. Not tried.
- **Solution:** only set it back after a task, or after sleeping.
- **In Rust:** the same as in C.

## 108

**If a thread can't be started, its tasks are never done**

- **Location:** `taskqueue.c`, `TaskQueue_Frame`. The number of threads grows even if `Thread_CreateThread` fails, so tasks are given to a thread that doesn't exist, and `TaskQueue_WaitForTaskDone` waits for them.
- **Reproduce:** needs a system that refuses new threads. By reading.
- **Solution:** only count threads that were started.
- **In Rust:** the same as in C.

## 109

**Tasks say that they are done without a memory barrier**

- **Location:** `r_shadow.c`, where tasks set `done` to 1. On processors that reorder writes, such as ARM, another thread can see this before it sees the results.
- **Reproduce:** needs threads and such a processor. Not tried.
- **Solution:** an atomic write with release semantics.
- **In Rust:** `taskqueue.c` reads it with acquire semantics, but the write is still in C.

## 110

**Texts of string buffers change when a game is saved and loaded**

- **Location:** `sv_save.c`. Texts of string buffers are written with `\\`, `\n` and `\"` for special characters, but the loader doesn't turn them back. So backslashes double each time, line breaks stay as two characters, and a quote ends the text.
- **Reproduce:** save a game whose program has a text with a backslash in a saved string buffer, load it and save it again. The runtime test does that.
- **Solution:** turn them back while loading (`parsebackslash` of `COM_ParseToken_Simple`).
- **In Rust:** the same as in C.

## 111

**The time of a saved game is less exact after loading**

- **Location:** `sv_save.c`, `SV_Loadgame_f`. The time goes through a `float`, so 123.456789 becomes 123.456787. The longer a game takes, the larger this gets.
- **Reproduce:** save a game after hours, and load it.
- **Solution:** use `double`.
- **In Rust:** the same as in C.

## 112

**A style of light that starts with a brace ends the list**

- **Location:** `sv_save.c`, `SV_Loadgame_f`. The styles of light end at the first `{`, where the global variables begin. A style can start with this character, too.
- **Reproduce:** only if a game's program sets such a style. Not tried.
- **Solution:** count the styles.
- **In Rust:** the same as in C.

## 113

**The length of a recorded video is wrong if frames are skipped**

- **Location:** `cap_avi.c`. The header gets `cls.capturevideo.frame`, which counts the frames of the game, not those in the file.
- **Reproduce:** record a video with `cl_capturevideo_framestep 2`. Not tried.
- **Solution:** divide by `cls.capturevideo.framestep`.
- **In Rust:** the same as in C.

## 114

**Odd sizes of recorded videos aren't corrected**

- **Location:** `cl_screen.c`, `SCR_CaptureVideo_BeginVideo`. It uses `width % 1` and `height % 1`, which are always 0.
- **Reproduce:** `cl_capturevideo_width 161; cl_capturevideo_height 121`. The runtime test records such a video.
- **Solution:** `% 2`.
- **In Rust:** not migrated. `cap_avi.c` can write such sizes.

## 115

**Pictures with an odd size give a wrong size for pipes**

- **Location:** `cap_avi.c`. The size that is written before a picture doesn't count the byte that fills it up to an even number, so "invalid size hint" is printed for each picture.
- **Reproduce:** record such a video into a pipe. Compared in a test.
- **Solution:** count this byte.
- **In Rust:** the same as in C.

## 116

**A write that is cut short isn't noticed**

- **Location:** `cap_avi.c`. Only a result of 0 from `FS_Write` counts as an error, so a full disk is noticed one write later.
- **Reproduce:** record a video on a disk that becomes full. Compared in a test.
- **Solution:** compare the result with the size.
- **In Rust:** the same as in C.

## 117

**An empty video ends with an error**

- **Location:** `cap_avi.c`. The index has 0 bytes then, so `FS_Write` returns 0, which counts as an error. With `-capturedemo`, the engine quits because of that.
- **Reproduce:** stop recording before the first picture. Compared in a test.
- **Solution:** don't write an empty index.
- **In Rust:** the same as in C.

## 118

**The engine can't be built without recording videos**

- **Location:** `snd_main.c`, line 1958, uses `cls.capturevideo`, which doesn't exist then.
- **Reproduce:** `make sdl-release DP_VIDEO_CAPTURE=disabled`.
- **Solution:** put this line into `#ifdef CONFIG_VIDEO_CAPTURE`. With that, both configurations could be built.
- **In Rust:** not migrated.

## 119

**`CL_TracePoint` can miss monsters for missiles**

- **Location:** `cl_collision.c`, `CL_TracePoint`, line 264. For `MOVE_MISSILE`, monsters count as 15 units larger, but the area in which entities are looked for isn't enlarged, unlike in `CL_TraceLine` and `CL_TraceBox`.
- **Reproduce:** a client's program that traces from a point to the same point as a missile, near a monster. Compared in a test, not tried in a game.
- **Solution:** enlarge the area, as for lines.
- **In Rust:** the same as in C.

## 120

**Lines and boxes treat entities without a size differently**

- **Location:** `cl_collision.c`. `CL_TracePoint` and `CL_TraceLine` leave out entities whose size is 0, `CL_TraceBox` doesn't.
- **Reproduce:** trace a line and a box against such an entity in a client's program. Not tried.
- **Solution:** decide for one of the two.
- **In Rust:** the same as in C.

## 121

**Entities with a `solid` that isn't a whole number**

- **Location:** `cl_collision.c`. One place cuts off the fraction, so an entity with 4.5 is traced with its model, but another one compares the number itself, so a hit doesn't count as one of the map.
- **Reproduce:** needs a program with such a number. Not tried.
- **Solution:** cut off the fraction in both places.
- **In Rust:** the same as in C.

## 125

**`record` prints the wrong CD track**

- **Location:** `cl_demo.c`, `CL_Record_f`. "Forcing CD track to" prints `cls.forcetrack`, which still has the value from before, instead of `track`.
- **Reproduce:** `record x map 5`.
- **Solution:** print `track`.
- **In Rust:** the same as in C.

## 126

**`record` doesn't close a demo that is already waiting**

- **Location:** `cl_demo.c`, `CL_Record_f`. It only checks whether the client is connected, not whether a demo is already being recorded, and overwrites `cls.demofile`.
- **Reproduce:** `record a; record b` without a connection. Not tried.
- **Solution:** call `CL_Stop_f` first.
- **In Rust:** the same as in C.

## 127

**The median of the number of frames is sorted as another type**

- **Location:** `cl_demo.c`, `CL_FinishTimeDemo`. `DO_MED(frames)` sorts numbers of type `int` with a function that compares them as `double`. On common computers, only negative numbers are sorted wrongly.
- **Reproduce:** `-benchmark` with several runs, of which some end before the frames are counted. Not tried.
- **Solution:** a function that compares `int`.
- **In Rust:** the same as in C.

## 128

**`timedemo` with a file that doesn't exist changes the state**

- **Location:** `cl_demo.c`, `CL_TimeDemo_f`. It hides the console and sets `cls.timedemo` even if the demo couldn't be opened.
- **Reproduce:** `timedemo missing`. Not tried.
- **Solution:** `CL_PlayDemo` returns whether it could open the demo, and `CL_TimeDemo_f` returns if not.
- **In Rust:** the same as in C.

## 135

**The wrong samples are cleared at the end of an Ogg file**

- **Location:** `snd_ogg.c`, `OGG_GetSamplesFloat`. If the file ends early, `memset(per_ch->buffer + done, 0, newlength - done)` should clear what couldn't be decompressed, but it doesn't count the samples from before that are still at the start of the buffer. So the last samples that were decompressed are cleared, too, and old ones stay at the end of the buffer.
- **Reproduce:** play a streamed Ogg file to its end. With this corrected, the test and the runtime test get other samples than C.
- **Solution:** start at `per_ch->buffer + per_ch->buffer_numframes * f + done`.
- **In Rust:** the same as in C.

## 140

**Music that is already playing starts again**

- **Location:** `cd_shared.c`, `CDAudio_Play_byName`. A track that is already played shouldn't start again, but the condition also wants `faketrack == -1`, which is never the case then.
- **Reproduce:** a map or a server that asks for the same track twice, or `cd loop 2` twice. The test compares it.
- **Solution:** compare `faketrack != -1` instead, and the names of tracks without a number.
- **In Rust:** the same as in C.

## 141

**After a track has ended, its channel can belong to another sound**

- **Location:** `cd_shared.c`. `faketrack` keeps the number of the channel after a track that isn't repeated has ended. If another sound gets this channel, a pause, the volume for music and `cd stop` change that sound, and a list of tracks waits for its end.
- **Reproduce:** `cd play` with a short track, then many other sounds, then `cd stop`. Not tried.
- **Solution:** forget the channel when the track has ended, and compare the sound of the channel.
- **In Rust:** the same as in C.

## 142

**`cd info` shows wrong numbers for some tracks**

- **Location:** `cd_shared.c`. `cdPlayTrack` only has 8 bits, so track 300 is shown as 44. A track with a name is shown as 0.
- **Reproduce:** `cd loop 300; cd info`, with a file for this track.
- **Solution:** an `int`, and the name.
- **In Rust:** the same as in C.

## 143

**`cd eject` doesn't stop music**

- **Location:** `cd_shared.c`, `CD_f`. It only stops music if `faketrack == -1`, so if there is none. The help says that it stops playing.
- **Reproduce:** `cd loop 2; cd eject`.
- **Solution:** call `CDAudio_Stop` always.
- **In Rust:** the same as in C.

## 146

**The last column or row of an Ogg video has wrong colors if the size is odd**

- **Location:** `cap_ogg.c`, `SCR_CaptureVideo_Ogg_ConvertFrame_BGRA_to_YUV`. The colors are stored for blocks of 2 by 2 pixels, and an odd column or row gets none, so they stay 0, which is green. The space that fills the picture up to a multiple of 16 also has these colors, which can be visible at the edge, since compressing mixes neighbors.
- **Reproduce:** `cl_capturevideo_width 161; cl_capturevideo 1`.
- **Solution:** repeat the last column and row up to the size of the compressed picture.
- **In Rust:** the same as in C.

## 147

**A full disk isn't noticed while an Ogg video is recorded**

- **Location:** `cap_ogg.c`. Nothing looks at what `FS_Write` returns, so recording goes on, and the file isn't complete.
- **Reproduce:** `cl_capturevideo 1` with a nearly full disk. The test has such disks; not tried in the game.
- **Solution:** set `cls.capturevideo.error`, as `cap_avi.c` does.
- **In Rust:** the same as in C.

## 152

**Music modules skip whenever more of them is rendered**

- **Location:** `snd_xmp.c`, `XMP_GetSamplesFloat`. What wasn't played yet is moved to the start of the buffer, but then the new samples are written to the same place (`per_ch->buffer + done`, where `done` is 0), instead of behind it. So a short part is lost, and an old one is repeated at the end. With 48,000 samples per second in stereo, this happens every 0.3 seconds.
- **Reproduce:** play a module (`play music.xm`) with libxmp installed.
- **Solution:** write behind what was kept: `per_ch->buffer + per_ch->buffer_numframes * f`.
- **In Rust:** the same as in C.

## 153

**A module that can't be started uses more and more memory**

- **Location:** `snd_xmp.c`, `XMP_GetSamplesFloat`. If `xmp_start_player` or `xmp_set_player` fails, the player of libxmp isn't freed, and the next request for samples makes another one.
- **Reproduce:** only seen with a made-up library. No file is known for which the real one does this.
- **Solution:** free the player with `xmp_end_player`, `xmp_release_module` and `xmp_free_context`.
- **In Rust:** the player is freed.

## 154

**Threads can wait forever if a barrier is used again at once**

- **Location:** `thread_sdl.c`, `_Thread_WaitBarrier`. A thread goes on when it finds `called` to be 0. If another one that was already released waits at the same barrier again before that, `called` isn't 0 any more, and the first thread waits again. `thread_pthread.c` and `thread_win.c` have the same code.
- **Reproduce:** needs unlucky timing. Nothing in the engine uses barriers.
- **Solution:** count the rounds, and wait until the round changes.
- **In Rust:** the same as in C.

## 155

**The memory of a barrier isn't freed**

- **Location:** `thread_sdl.c`, `_Thread_DestroyBarrier`, which frees the mutex and the condition variable, but not the barrier itself.
- **Reproduce:** destroy a barrier. Nothing in the engine uses them.
- **Solution:** call `Z_Free(b)` at the end.
- **In Rust:** the same as in C.

## 156

**A second name of a setting can equal the name of another setting**

- **Location:** `cvar.c`, `Cvar_RegisterVirtual`. It looks for a setting with that name with `Cvar_FindVar(&cvars_all, name, 0)`. The flags 0 fit no setting, so it never finds one and doesn't warn.
- **Reproduce:** `Cvar_RegisterVirtual(&sv_gravity, "sv_friction")` in the engine's code. It doesn't have such names at the moment.
- **Solution:** look with `~0` as flags.
- **In Rust:** the same as in C.

## 159

**A setting that replaced another one can't be changed by the engine**

- **Location:** `cvar.c`, `Cvar_RegisterVariable`. If a command made a setting with this name before, the function returns early and doesn't set `CF_REGISTERED`. `Cvar_SetQuick` then refuses each change.
- **Reproduce:** a comment in the code says that this can't happen at present, because commands run after the settings are registered.
- **Solution:** set `CF_REGISTERED` there, too.
- **In Rust:** the same as in C.

## 160

**Tasks can be lost while threads stop**

- **Location:** `taskqueue.c`, `TaskQueue_ThreadFunc`. A thread finds no tasks, then gets some and is told to stop, and stops without looking again. If no other thread is started, nothing does these tasks.
- **Reproduce:** needs unlucky timing. A test with a pause at this place shows it. `r_shadow.c`, the only user, waits for its tasks in the same frame, so it isn't known to happen in a game.
- **Solution:** look for tasks again after `quit` was seen.
- **In Rust:** the same as in C.

## 161

**The wrong entity is linked when memory for entities grows**

- **Location:** `csprogs.c`, `CLVM_end_increase_edicts`. The loop starts with number 1, but with the address of number 0, so it links the world, and not the last entity.
- **Reproduce:** a client program with more entities than there was space for at first. Not tried.
- **Solution:** start with `prog->edicts + 1`.
- **In Rust:** the same as in C.

## 164

**Lines of sight compare the wrong point**

- **Location:** `model_brush.c`, `Mod_CollisionBIH_TraceLineOfSight` and the first half of `Mod_Q3BSP_TraceLineOfSight`. If something is in the way, they check whether the trace ended in the box that is looked for. They use `trace.endpos`, but only the functions around the traces of a model set it, so it is always 0 0 0.
- **Reproduce:** `mod_q3bsp_tracelineofsight_brushes 1` in a Quake 3 map, with `sv_cullentities_trace 1`: an object that is partly in a wall can disappear. The comparison test shows it for the first function, which nothing calls at the moment.
- **Solution:** calculate the end, `start + fraction * (end - start)`, before the comparison.
- **In Rust:** the first function is the same as in C. The second one isn't migrated.

## 165

**A part of a map without brushes may collide like the whole map**

- **Location:** `model_brush.c`, `Mod_MakeCollisionBIH`. Without anything to put into the tree it returns early and leaves the tree as it is. The models for parts of a map begin as copies of the whole map, with its tree.
- **Reproduce:** a map with a `func_` entity that has no solid brushes. Not tried.
- **Solution:** clear `out` first.
- **In Rust:** not migrated.

## 166

**A message about broken triangles counts the wrong list**

- **Location:** `model_shared.c`, `Mod_ValidateElements`. Wrong numbers in `element3s` are counted in `invalidintcount`, so the message says that `element3i` has them.
- **Reproduce:** only with a mistake in the engine or a broken model. Not tried.
- **Solution:** use `invalidshortcount` and `invalidshortexample` in the second loop.
- **In Rust:** not migrated.

## 167

**Traces of a point against surfaces use the brushes**

- **Location:** `model_brush.c`, `Mod_CollisionBIH_TraceLineShared`. If the start is the end, it calls `Mod_CollisionBIH_TracePoint`, which always uses the tree for collisions, and not the one for surfaces that `Mod_CollisionBIH_TraceLineAgainstSurfaces` asks for.
- **Reproduce:** `traceline` against surfaces with the same start and end. Not tried in a game.
- **Solution:** give `Mod_CollisionBIH_TracePoint` the tree, too.
- **In Rust:** the same as in C.

## 169

**Lists of texts are never freed when they grow**

- **Location:** `prvm_edict.c`, `PRVM_NewKnownString`. When the lists for texts are full, they are copied to new ones with space for 128 more. The old ones stay in the memory of the program until it ends.
- **Reproduce:** a program that keeps many texts with `strzone`. With 10,000 texts, about 3.5 MB are lost, and with 100,000 about 350 MB.
- **Solution:** free the old lists after copying them, and make the new ones twice as large.
- **In Rust:** the same as in C.

## 172

**The nearest place outside of a wall is calculated wrongly**

- **Location:** `model_brush.c`, `Mod_BSP_FindNonSolidLocation_r_Triangle`. For a sphere that touches a triangle, it compares all three edges with the corners of the first edge, uses a point on an edge without taking it relative to the center, and away from the edges only looks at one corner.
- **Reproduce:** a light close to the corner of a wall is moved less or in another direction than intended. Not tried in a game.
- **Solution:** use the corners of each edge, subtract the center, and look at the nearest corner.
- **In Rust:** the same as in C.

## 174

**The names of sounds fill the buffer for temporary texts**

- **Location:** `csprogs.c`, `CL_VM_Event_Sound`. It gives the program the name of the sound as a temporary text, but doesn't set the end of the buffer back afterwards, as the functions for other messages do. So each name stays there.
- **Reproduce:** a game with `CSQC_Event_Sound`, such as Xonotic: `developer 1` shows that the buffer is enlarged after many sounds on the same level.
- **Solution:** keep `prog->tempstringsbuf.cursize` before the call, and set it again after it.
- **In Rust:** the same as in C.

## 175

**Unused texts of a program are never freed**

- **Location:** `prvm_edict.c`, `PRVM_GarbageCollection`. It frees texts without the flag `KNOWNSTRINGFLAG_GCMARK`. But each text gets that flag when it is made, and nothing ever removes it. It also skips global variables that are saved with the game, because it compares their type without removing `DEF_SAVEGLOBAL`.
- **Reproduce:** a program that calls `strzone` and forgets the result. With `prvm_garbagecollection_notify 1` and `developer 1` there is never a message, and `prvm_leaktest 1` finds the texts at the end of the level.
- **Solution:** remove the flag from all texts when a new round starts, and compare `d->type & ~DEF_SAVEGLOBAL`. Both only together: the first one alone would free texts that are in use.
- **In Rust:** the same as in C.

## 176

**The memory of a program that can't be loaded is never freed**

- **Location:** `prvm_edict.c`, `PRVM_Prog_Load` and `PRVM_Prog_Reset`. If loading ends with an error, `loaded` is still false. The next `PRVM_Prog_Reset` then clears everything without freeing the memory pool.
- **Reproduce:** start a map with a damaged `progs.dat` several times. Each time, `memlist` shows one more pool with the size of the program.
- **Solution:** free the pool whenever there is one.
- **In Rust:** the same as in C.

## 177

**Columns in `.lno` files are ignored if the file ends after them**

- **Location:** `prvm_edict.c`, `PRVM_LoadLNO`. It loads the columns if the file is larger than what is needed for them (`>`), not if it is large enough (`>=`).
- **Reproduce:** a file from GMQCC, which ends there. Stack traces have lines, but no columns.
- **Solution:** compare with `>=`.
- **In Rust:** the same as in C.

## 178

**A new setting for a vector belongs to the wrong variable**

- **Location:** `prvm_edict.c`, `PRVM_Prog_Load`. When it makes a setting for a variable like `vector autocvar_name`, the loop for x, y and z uses `i`, which is also the number of the variable. So the setting is connected with the fourth global variable instead, and all variables after that one are looked at again.
- **Reproduce:** a program with such a variable, and no setting with that name yet. Changing the setting changes the fourth variable, until the program is loaded again.
- **Solution:** use another variable for the loop.
- **In Rust:** the same as in C.

## 179

**The test for leaks ends with an error if a variable has a wrong entity**

- **Location:** `prvm_edict.c`, `PRVM_MarkReferencedEdicts`. It should print a message for a number below 0, but looks at `i`, the number of the variable, and not at `j`.
- **Reproduce:** a program with -1 in a global variable for entities when its level ends, with `prvm_leaktest 1`.
- **Solution:** check `j < 0`.
- **In Rust:** the same as in C.

## 180

**The "actual" size of memory pools grows all the time**

- **Location:** `zone.c`, `_Mem_Alloc` and `_Mem_FreeBlock`. The size of a block is counted with its alignment (usually 16 bytes) when it is allocated, but without it when it is freed.
- **Reproduce:** `memlist` during a long game: "actual" goes up although the other size doesn't.
- **Solution:** subtract the alignment, too, or don't add it.
- **In Rust:** not migrated.

## 185

**The list of fields isn't printed**

- **Location:** `prvm_edict.c`, `PRVM_Fields_f`. It collects the list and prints it each time it has 8 KB, but never prints the rest. It also goes through all entities there is space for, and not only those that exist.
- **Reproduce:** `prvm_fields server` with a small program: only the last line with the counts appears.
- **Solution:** print what is left after the loop, and use `num_edicts`.
- **In Rust:** the same as in C.

## 186

**Backslashes aren't read after a key without them**

- **Location:** `prvm_edict.c`, `PRVM_ED_ParseEdict`. After a key from `sv_entfields_noescapes`, such as `wad`, it doesn't read backslashes in all later keys of that entity either.
- **Reproduce:** an entity with `"wad" "a"` and then `"message" "x\ny"`.
- **Solution:** set `parsebackslash` for each key.
- **In Rust:** the same as in C.

## 187

**A space after the key `angle`**

- **Location:** `prvm_edict.c`, `PRVM_ED_ParseEdict`. It compares the key with `angle` before it removes spaces from its end.
- **Reproduce:** an entity with `"angle " "90"`.
- **Solution:** remove the spaces first.
- **In Rust:** the same as in C.

## 188

**A message about states has the wrong number**

- **Location:** `prvm_edict.c`, `PRVM_ED_Write`. It prints the number of the field as that of the entity (`ent=`).
- **Reproduce:** save a game of a program with a wrong state field.
- **Solution:** print the number of the entity.
- **In Rust:** the same as in C.

## 189

**Breakpoints for fields look at the wrong number**

- **Location:** `prvm_edict.c`, `PRVM_UpdateBreakpoints`. It compares `watch_edict`, the entity, with `ev_void`, and not the type of the field. So nothing is printed for entity 0, and an old one is printed if the field doesn't exist. After "no function ... to break on", it also says that the breakpoint is at statement -1.
- **Reproduce:** `prvm_edictwatchpoint server 0 origin`.
- **Solution:** compare `watch_field_type`.
- **In Rust:** the same as in C.

## 190

**The help of `prvm_edictcount` has the wrong name**

- **Location:** `prvm_edict.c`, `PRVM_ED_Count_f`. It says `prvm_count`.
- **Reproduce:** `prvm_edictcount` without a program.
- **Solution:** correct the text.
- **In Rust:** the same as in C.

## 191

**An unknown function is written without a space**

- **Location:** `prvm_edict.c`, `PRVM_UglyValueString`. The text `field %i(invalid!)` has no space before the bracket.
- **Reproduce:** write an entity with a field that has a wrong number.
- **Solution:** add the space.
- **In Rust:** the same as in C.

## 192

**A breakpoint for a wrong entity stays**

- **Location:** `prvm_edict.c`, `PRVM_EdictWatchpoint_f`. A negative number is an error, but it is stored first, so each program that is loaded later ends with the same error.
- **Reproduce:** `prvm_edictwatchpoint server -1 origin`, then `map`. The command without a field ends it.
- **Solution:** check the number before storing it.
- **In Rust:** the same as in C.

## 193

**Entities can be used again too early after an error**

- **Location:** `prvm_edict.c`, `PRVM_ED_LoadFromFile`. It sets `prvm_reuseedicts_always_allow` for the time of loading, and an error in between leaves it set until the next level is loaded.
- **Reproduce:** an error of the program while a map is loaded. It is harmless, because that also ends the game.
- **Solution:** set it back when a program is reset.
- **In Rust:** the same as in C.

## 196

**The engine waits for minutes before it says that there is no memory**

- **Location:** `zone.c`, `attempt_malloc`, only on Windows. It tries again 500 times and wants to wait for a millisecond in between, but `Sys_Sleep` takes seconds now and gets 1000, which it shortens to about one.
- **Reproduce:** on Windows, load something that needs more memory than there is. It takes up to 8 minutes until the error comes.
- **Solution:** `Sys_Sleep(0.001)`.
- **In Rust:** the same as in C, but other threads can use the memory meanwhile.

## 197

**The size of all memory only grows**

- **Location:** `zone.c`, `_Mem_FreeBlock`. `_Mem_Alloc` adds the space for alignment to `realsize` of the pool, and freeing a block doesn't subtract it.
- **Reproduce:** `memlist` or `memstats` during a long game. The "actual" and "total allocated size" grow by 16 bytes with each block that was freed, even if all memory is given back.
- **Solution:** subtract the alignment, too.
- **In Rust:** corrected. A byte behind each block, which was unused before, keeps the alignment.

## 199

**`buf_copy` empties the list that it should copy**

- **Location:** `prvm_cmds.c`, `VM_buf_copy`. It looks for the second list with the number of the first one, so it frees the texts of the first list and then copies what is left.
- **Reproduce:** a program that calls `buf_copy(a, b)`. Afterwards `buf_getsize(a)` is the same, but `bufstr_get(a, 0)` gives no text, and `b` hasn't changed.
- **Solution:** use the second argument for the second list, and free the text about its origin, or keep it.
- **In Rust:** the same as in C.

## 200

**`buf_implode` starts with the separator**

- **Location:** `prvm_cmds.c`, `VM_buf_implode`. It only counts the separator from the second text on, but always adds it.
- **Reproduce:** `buf_implode(list, ", ")` for the texts `a` and `b` gives `, a, b`.
- **Solution:** only add it if something is there already.
- **In Rust:** the same as in C.

## 201

**`buf_loadfile` leaves a file open and can add a line**

- **Location:** `prvm_cmds.c`, `VM_buf_loadfile`. It opens the file before it looks for the list, and doesn't close it if there is none. If the file ends with `\r`, it puts back the end of the file as if it was a character, and reads that as another line with the byte 255.
- **Reproduce:** `buf_loadfile("x.txt", 99)` without such a list, or with a list and a file that ends with `\r`.
- **Solution:** look for the list first, and only put back what is a character.
- **In Rust:** the file is closed. The additional line is the same as in C.

## 202

**Patterns that start with `*` miss texts**

- **Location:** `prvm_cmds.c`, `detect_match_rule` and `match_rule`, for `bufstr_find` and `matchpattern`. For a pattern with only one `*` at the start, they look for the first place with the rest of it, and only compare that place with the end of the text. The conditions for patterns that end with `*` are never true, which only makes them slower.
- **Reproduce:** `matchpattern("a_b_", "*_", 0)` and `matchpattern("a", "*", 0)` give 0.
- **Solution:** compare the end of the text, and the last character of the pattern in the conditions.
- **In Rust:** the same as in C.

## 206

**`Image_Resample32Lerp` leaves out the last rows of images that get much higher**

- **Location:** `image.c`, `Image_Resample32Lerp`. For the new rows that are at the last old row, it doesn't go on to the next row, so it writes the first of them again and again.
- **Reproduce:** hardly possible in the engine, only by calling the function. It is only used for less than twice the height, and then only one new row is at the last old one, except for a few heights from 6,557 on with `gl_picmip`.
- **Solution:** add the width of a row to `out` there, too.
- **In Rust:** the same as in C.

## 207

**The memory for repaired edges of images is never freed**

- **Location:** `image.c`, `fixtransparentpixels`. It allocates one byte for each pixel, and frees it on neither way out.
- **Reproduce:** with `r_fixtrans_auto 1`, load a map and look at the temporary pool in `memstats`.
- **Solution:** free it.
- **In Rust:** it is freed.

## 208

**`fixtrans` stops at the first image that can't be loaded**

- **Location:** `image.c`, `Image_FixTransparentPixels_f`. It returns instead of going on with the next image, and doesn't free the results of the search.
- **Reproduce:** `fixtrans textures/*` with a file that isn't an image.
- **Solution:** go on with the next one.
- **In Rust:** it stops as well, but the results are freed.

## 215

**The next bytes replace the one that was put back**

- **Location:** `fs.c`, `FS_Read`. After it has stored the byte from `FS_UnGetc`, it copies what is in the buffer, or the data in memory, to the start of the result again instead of behind the byte. For data in memory, the byte is also missing in the number it returns.
- **Reproduce:** read a byte of a file, put it back with `FS_UnGetc`, and read four bytes with one call. The engine itself only reads single bytes after `FS_UnGetc`, which works.
- **Solution:** copy to `buffer + done`, and add `done` to the number.
- **In Rust:** the same as in C.

## 216

**Memory is lost if closing a file fails**

- **Location:** `fs.c`, `FS_Close`. It returns before it frees the name, the state of zlib and the file itself.
- **Reproduce:** hardly possible, because closing only fails for a few file systems, for example when a network drive is full.
- **Solution:** free them first.
- **In Rust:** they are freed. The file isn't deleted then, as in C.

## 222

**Wrong numbers of vertices are counted for the other list**

- **Location:** `model_shared.c`, `Mod_ValidateElements`. The loop over `element3s` increments `invalidintcount` and sets `invalidintexample` instead of `invalidshortcount` and `invalidshortexample`. The message says that `element3i` has these mistakes, and that `element3s` has none.
- **Reproduce:** `rust/oracle/tests/model_shared_geometry.rs`, `validated_elements_match`.
- **Solution:** use the variables for the short numbers.
- **In Rust:** the same as in C. The numbers are corrected in both lists.

## 223

**Vertices of shadow meshes with negative positions**

- **Location:** `model_shared.c`, `Mod_ShadowMesh_AddVertex`. It converts a sum of coordinates from `float` to `unsigned int`, which C only defines for numbers that aren't negative and fit. On x86-64, the result is still spread well. On ARM, negative numbers become 0, so all these vertices are in one list, and finding one takes long.
- **Reproduce:** run `shadow_meshes_match` with `-fsanitize=float-cast-overflow`.
- **Solution:** convert to a signed number with 64 bits first.
- **In Rust:** as in the solution. What doesn't fit has a fixed place, too. The mesh is the same.

## 229

**Layers around the main one are never drawn**

- **Location:** `model_shared.c`, `Mod_LoadTextureFromQ3Shader`. It loads the layers before and after the main one, and stores their places in `startpreshaderpass`, `endpreshaderpass` and `startpostshaderpass`. No other code reads these. The last one is also set twice, most likely instead of `endpostshaderpass`, which nothing sets.
- **Reproduce:** load a material with layers before the one that comes before `$lightmap`, or after `$lightmap`. Their textures are loaded, but only the main layer and the one behind it are drawn.
- **Solution:** set `endpostshaderpass`, and draw these layers in the renderer. Or don't load them, which saves memory. Materials will look different if they are drawn, so that needs a comparison with Quake 3.
- **In Rust:** the same as in C.

## 230

**A closing brace at the end of a line only counts in the first material file**

- **Location:** `model_shared.c`, `Mod_LoadQ3Shaders`. The check behind the words of a line is `if (fileindex == 0 && !strcasecmp(com_token, "}")) break;`. In other files, the brace is ignored, and the next material becomes a part of this one. In the first file, what the line says is ignored.
- **Reproduce:** write `name { surfaceparm nolightmap }` in one line. As the first of all files, the flag is missing. In others, the material goes on.
- **Solution:** process the line first, and then end the material, in all files, as the code for layers does.
- **In Rust:** the same as in C.

## 231

**`animclampmap` repeats the texture**

- **Location:** `model_shared.c`, `Mod_LoadQ3Shaders`. Only `clampmap` sets `clampmap` of a layer.
- **Reproduce:** use `animclampmap 1 a b`. The textures are loaded without `TEXF_CLAMP`.
- **Solution:** set it for `animclampmap`, too.
- **In Rust:** the same as in C.

## 232

**Memory for a game's own flags is lost if there are no material files**

- **Location:** `model_shared.c`, `Mod_LoadQ3Shaders`. It returns if `FS_Search` finds nothing, before it frees `custsurfaceparmnames`.
- **Reproduce:** a game with `scripts/custinfoparms.txt` and no `scripts/*.shader`. No known game is like this.
- **Solution:** free them before that `return`.
- **In Rust:** they are freed.

## 233

**A mesh without a material gets the one of an earlier line**

- **Location:** `model_shared.c`, `Mod_LoadSkinFiles`. For a line such as `U_Head,` there are only two words, but the third is used, which is from an earlier line or file, or empty.
- **Reproduce:** `rust/oracle/tests/model_shared_materials.rs`, `skins_match`.
- **Solution:** use an empty text if there are fewer than three words.
- **In Rust:** the same as in C.

## 234

**Small models move less precisely than they could**

- **Location:** `model_alias.c`, `Mod_ZYMOTICMODEL_Load` and `Mod_DARKPLACESMODEL_Load`, `biggestorigin`. Positions of bones are stored as multiples of the largest one, but the loaders take the largest of all numbers of the transforms, which include the rotations. Models whose bones are all closer than one unit to each other lose precision.
- **Reproduce:** by reading. The formats PSK and IQM only use the positions.
- **Solution:** only use every fourth number, and only after the positions of bones with a parent have been multiplied by the scale of the first bone.
- **In Rust:** the same as in C, because it changes where vertices are.

## 235

**A part of a PSK file with an unknown name isn't skipped**

- **Location:** `model_alias.c`, `Mod_PSKMODEL_Load`, the loop for the PSK file. The loop for the PSA file has a message for unknown parts, but this one has neither a message nor a step over the contents, so these are taken for the next parts.
- **Reproduce:** by reading. Newer programs add such parts, for example `EXTRAUVS0`.
- **Solution:** step over `numrecords * recordsize` bytes and print the message of the other loop.
- **In Rust:** the same as in C.

## 244

**Brushes with many sides don't collide**

- **Location:** `collision.c`, `Collision_NewBrushFromPlanes`, `maxelementsbuf`. The buffer has space for 1024 numbers, but the limit is 256, which is 85 triangles. A column with 23 or more sides needs more, so it gets no brush, and everything moves through it. Only a message for developers says so.
- **Reproduce:** `rust/oracle/tests/collision.rs`, `columns_match`. The Xonotic map `afterslime` has such brushes.
- **Solution:** set the limit to the size of the buffer.
- **In Rust:** the same as in C, because it changes how things move, and a client and a server with different versions would disagree.

## 253

**Directions of light in the grid of a Quake 3 map depend on the compiler**

- **Location:** `model_brush.c`, `Mod_Q3BSP_LoadLightGrid`, the three conversions with `(char)`. The values are from 0 to 254, but a `char` ends at 127, and C doesn't define what happens above that. Compilers for x86 give the right byte. Those for ARM can give 127.
- **Reproduce:** run the test `model_brush_quake3` with `-fsanitize=float-cast-overflow`.
- **Solution:** convert to `unsigned char`.
- **In Rust:** the byte that the compilers for x86 give, on every processor.

## 254

**A trace of a point in a map of Quake 1 never says that the point is in something solid**

- **Location:** `model_brush.c`, `Mod_Q1BSP_TracePoint`. It doesn't copy the contents that count as solid to the result, so the function it calls compares with none. `Mod_Q1BSP_TraceLine` calls it if nothing moves, and `Mod_Q1BSP_TraceBox` if the box has no size, too.
- **Reproduce:** `traceline` in QuakeC from a point in a wall to the same point, or `tracebox` with a box without a size. `trace_startsolid` is 0. The contents of the point are right.
- **Solution:** copy the three masks, as the other traces do.
- **In Rust:** the same as in C.

## 255

**Traces through maps of Quake 1 don't say where they end**

- **Location:** `model_brush.c`, `Mod_Q1BSP_TraceLine` and `Mod_Q1BSP_TraceBox`. Only traces to surfaces set `endpos`. Most callers calculate it from `fraction`, but `Mod_Q1BSP_TraceLineOfSight` compares it with the box to look at.
- **Reproduce:** `sv_gameplayfix_q1bsptracelinereportstexture 0`, and a line of sight that is blocked, to a box around the origin of the map. It counts as visible.
- **Solution:** set `endpos` at the end, as `Mod_Q1BSP_TraceLineAgainstSurfaces` does.
- **In Rust:** the same as in C.

## 266

**A renderer restart loses memory**

- **Location:** `gl_rmain.c`, three places:
  - `R_SkinFrame_LoadInternalQuake`: `qpixels` is freed when the skin is drawn for the first time. If that never happened, `gl_main_shutdown` empties the list of skins without freeing it. The code already says `FIXME LEAK`.
  - `R_GetCubemap`: the entries of `r_texture_cubemaps`. `gl_main_shutdown` sets their number to 0, and `gl_main_start` clears the list.
  - `R_BuildNoTexture`: the picture from `Image_GenerateNoTexture`, once for each start of the renderer.
- **Reproduce:** Xonotic, `map stormkeep`, then `memlist`, `r_restart` several times, and `memlist` again. For each restart, the pool `Renderer` grows by 62,528 bytes and `Temporary Memory` by 1,024 bytes. The same with the C and the Rust build. Changing the map doesn't lose anything here.
- **Solution:** free `qpixels` of all skins and the entries for cube maps in `gl_main_shutdown`, and the picture in `R_BuildNoTexture` after the texture was made.
- **In Rust:** these functions aren't migrated.

## Not a bug in the engine

`BSDmakefile` can't be used at the moment, because `makefile.inc` contains conditions that only GNU make understands.
