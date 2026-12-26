# Roadmap

DarkPlaces is moving from C to Rust inside the existing engine, one file at a time, on the `rust-migration` branch. The engine builds and runs after every commit. Current state is in [PROGRESS.md](PROGRESS.md) and [BUILD_STATUS.md](../../BUILD_STATUS.md).

This replaces the earlier plan for a separate engine written from scratch.

## Rules

- Each migration is one commit: Rust code, comparison tests, benchmarks and the build switch.
- Results must equal the C file's, bit for bit for floating point. Any intended difference is written down.
- `unsafe` stays in `dp-ffi` and `dp-memory`. The logic goes in crates that forbid it.
- The interface is redesigned for Rust. Only the outer layer keeps the C signatures.
- Both configurations must pass `rust/tools/verify.py` before a commit, and GitHub's Linux and Windows checks before the next file is started. A broken build stops the migration until it is fixed.
- The C file stays, and stays the default, until its replacement is validated.

## A replacement is validated when

1. Its comparison tests and the engine smoke test pass.
2. Benchmarks show no slowdown that matters, or the slowdown is recorded and accepted.
3. It has run in real games, client included. This needs a machine with a GPU and game data.

Then Rust becomes the default for that file, and the C file is removed one release later.

## Stages

The order comes from [migration_order.csv](analysis/data/migration_order.csv), explained in the [analysis](analysis/codebase-analysis.md#migration-order).

| Stage | Files | What it takes |
|---|---|---|
| 1. Self-contained code | `com_crc16`, `mdfour`, `polygon`, then `curves`, `svbsp`, `bih`, `mathlib`, `fractalnoise`, `hmac`, `com_infostring` | Nothing from the engine beyond logging and temporary memory |
| 2. Engine services | `com_msg`, `matrixlib`, `filematch`, `utf8lib`, `portals`, `com_ents`, `com_ents4`, skeletal animation | One small Rust interface to the console, memory pools and cvars |
| 3. Collision and world | `collision`, the trace code in `model_brush`, `world` | Recorded traces and movement as the reference; the QuakeC entity layout defined once and shared |
| 4. Files and formats | `fs`, `wad`, `image*`, `snd_wav`, `snd_ogg`, then the model and BSP loaders | Fuzzing, since these read untrusted downloads |
| 5. Network | `lhnet`, `netconn`, `protocol`, the entity encoders, `crypto` | Byte-level packet tests; a Rust server with a C client and the reverse |
| 6. QuakeC | `prvm_edict`, `prvm_exec`, then the builtins | Tests for all 155 opcodes |
| 7. Server, client, sound | `sv_*`, `cl_*`, `snd_*`, `host` | `sv`, `svs`, `cl` and `cls` owned by Rust |
| 8. Renderer | `gl_*`, `r_*`, `vid_*` | Reference images from a machine with a GPU |

## Memory system

`zone.c` belongs to stage 2, but it gets more than a replacement. Each step is a commit of its own with all checks:

| Step | What | State |
|---|---|---|
| 1 | The pools and blocks in Rust, equal to C. `DP_ALLOC` chooses the version | Done |
| 2 | What uses how much: now, at most, per frame and per part of the engine, with console commands | Done |
| 3 | A strict mode that tests more, finds memory that is never freed, and reports in detail | Done |
| 4 | A mode with protected pages around blocks, and runs with sanitizers | Done |
| 5 | Long games, changes of maps, demos and players in a network, compared with C in memory and time | Done, see [MEMORY.md](MEMORY.md#compared-with-c) |

Stages overlap where the dependencies allow it. Stage 1 is 2% of the code and stages 7 and 8 are over 40%, so early speed says little about the total.

## Order since 2026-12-26

The memory system can show which files need the most memory, so these come first:

| Step | What | State |
|---|---|---|
| 1 | Lists of texts of `prvm_cmds.c`, `image.c`, and files of `fs.c`, which allocated 76% of all bytes | Done |
| 2 | Triangles and materials of `model_shared.c` | Done |
| 3 | `model_alias.c`, whose models are the largest part of the memory that C still keeps | Done |
| 4 | The loaders of `model_brush.c`: Quake 3 maps done, and the traces for Quake 1. The loaders for Quake 1, 2 and Source are next | Started |
| 5 | `gl_textures.c`, `cl_main.c`, `lhnet.c`, `r_shadow.c`, `gl_rmain.c` and the rest of `fs.c` | |

Each step measures the memory of the same session of Xonotic again.
