# Memory system

The Rust version of `zone.c` counts what it allocates. This page says how to look at it.

## Commands

| Command | Shows |
|---|---|
| `memlist`, `memstats` | The same as in C |
| `memreport` | Everything: all pools together, what Rust code uses on its own, frames, each pool, and the largest parts of the engine and places in the code |
| `memreport file` | The same in the file `memreport.txt` in the directory of the user |
| `memtop` | What uses the most memory, by part of the engine. `memtop pools` and `memtop places` sort it differently, and a number says how many lines to show |
| `memframe` | How many blocks are allocated in each frame, since the start and since `memframe` was last used |

The user, the console of a server and `rcon` can use these. Other players can't.

- **Size** is what the engine asked for. Headers and alignment come on top, as "actual" in `memlist`. In C, "actual" also grows with each block that is freed; here it is what the system really gave.
- **Parts of the engine** come from the name of the file that allocates. Some files allocate for others, such as `fs.c` and `zone.c` itself. There, the pool decides. The lists are in [subsystem.rs](../crates/dp-memory/src/subsystem.rs).
- **Frames:** nobody says when a frame ends, so it is over when something is allocated in a later one. With `sv_threaded 1`, blocks of the server count for the frame that the client is in.
- **Rust code** uses memory outside of the pools, for example for lists that only it needs. This is only counted, without places. The lists of these commands are in there, too.

## Builds and modes

| Build | Mode | What it knows |
|---|---|---|
| All | `count` | Current and highest use, blocks and calls for each pool and for all together, blocks for each frame, and which places the blocks that exist come from |
| `DP_ALLOC_DIAG=1` | `track`, the default there | Also how many blocks each place has allocated so far, how long they lived, and for each block its number, frame, time and thread |

`-memdebug count` or `-memdebug track` on the command line chooses the mode. A diagnostic build needs 32 bytes more for each block, in both modes. `memlist` doesn't show these.

`DP_ALLOC_DIAG=1` needs the Rust version, so either `DP_RUST=enabled` or `DP_ALLOC=rust`.

## How it is made

- `crates/dp-memory` has the pools, blocks and counters. All `unsafe` code that reads or writes blocks is in `block.rs`, with the rules at its start. Miri runs its tests, in both kinds of builds.
- `crates/dp-ffi/src/zone.rs` is what C calls: it locks, asks the system for memory and prints.
- `crates/dp-ffi/src/zone/report.rs` has the commands. They copy what they need while the pools are locked, and write the text afterwards.
- `crates/dp-ffi/src/zone/counting.rs` counts the memory of Rust code, without a lock, because Rust may allocate at any time and in any thread.
