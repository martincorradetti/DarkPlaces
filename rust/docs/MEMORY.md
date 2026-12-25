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
| `memcheck` | Tests all blocks now, and says how many there are. A block that was written past its end or in front of it ends the engine. In the strict mode it finds more, see below |

These need a build with `DP_ALLOC_DIAG=1`:

| Command | Shows |
|---|---|
| `memmark` | Nothing. It remembers how many blocks each place has now |
| `memleaks` | What has more blocks than at `memmark`, by place and by part of the engine. A number says how many lines to show. For example: `memmark`, change the map twice, `memleaks` |
| `memnotices` | What isn't a mistake but unusual: blocks that another part of the engine freed or that moved to another pool, and pools that several threads used, each with places and how often |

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
| `DP_ALLOC_DIAG=1` | `strict` | Also whether blocks are used as they should be |

`-memdebug count`, `-memdebug track` or `-memdebug strict` on the command line chooses the mode. A diagnostic build needs 32 bytes more for each block, in all modes. `memlist` doesn't show these.

`DP_ALLOC_DIAG=1` needs the Rust version, so either `DP_RUST=enabled` or `DP_ALLOC=rust`.

Without a lock, which is so if the engine has no threads, only the main thread may use the memory. Diagnostic builds stop if another one does.

`-memleaks` on the command line of a diagnostic build shows what still exists when the engine ends, and writes it to `memleaks.txt`. Settings, commands, maps and models are kept until then on purpose, so they are only counted. The list of these files is `KEPT_UNTIL_THE_END` in `diagnostics.rs`.

## Strict mode

The strict mode knows all blocks from a table of its own, so it doesn't have to trust what is written in front of a block. It finds:

| Mistake | When it is noticed |
|---|---|
| A block is freed or resized a second time | At once, while the first one is kept. Later, the address is just unknown |
| An address is freed that no block has, for example one inside of a block | At once |
| Something was written in front of a block or past its end, up to the width of the area | When the block is freed or resized, by `memcheck`, or at the end |
| Something was written into a freed block | When the block is given back to the system, by `memcheck`, or at the end |

- Each block has an area of 32 bytes behind it with a pattern. `-memwidth BYTES` makes it wider.
- Freed blocks are filled with another pattern and kept, so that nothing else gets their place. `-memkeep MB` says how many of them, 64 MB if it isn't there. The oldest go first, and larger blocks than that aren't kept.
- A report has the block, its pool and size, how far away the change is and what is there now, and where, when and in which thread the block was allocated and freed, and the mistake was noticed. It is printed, and is in `memmistakes.txt` in the directory of the user.
- Then the engine stops. With `memory_go_on 1` it goes on: a wrong free is ignored, and what was changed is repaired. If the list of the pool is damaged, it stops anyway. `memory_reports` is how many mistakes are described then, 20 if nothing else is set. Others are counted. Both settings can be changed at any time.

It doesn't find anything that is only read, such as data that was never written or that is freed already, although the pattern `dd` often shows the latter. It doesn't find writes that miss the areas, or memory that isn't from the pools, or which line wrote something. Sanitizers do.

A small block takes about 0.3 to 0.5 µs instead of 0.12 µs with `track`, and one of 1 MB about 0.4 ms, because all of it is filled and tested. A server with a small map uses about 36 MB more.

## How it is made

- `crates/dp-memory` has the pools, blocks and counters. All `unsafe` code that reads or writes blocks is in `block.rs`, with the rules at its start. Miri runs its tests, in both kinds of builds.
- `crates/dp-ffi/src/zone.rs` is what C calls: it locks, asks the system for memory and prints.
- `crates/dp-ffi/src/zone/report.rs` has the commands. They copy what they need while the pools are locked, and write the text afterwards.
- `crates/dp-ffi/src/zone/diagnostics.rs` has the modes of diagnostic builds and the texts about mistakes. `crates/dp-memory/src/strict.rs` finds them. No function of the engine is called while the pools are locked, and a report that needs memory itself doesn't start another one.
- `rust/oracle/tests/zone_strict.rs` makes each mistake of the table on purpose. The other tests of the memory system run in all modes, and `smoke.py --strict-memory` and `verify.py` run a server in the strict mode.
- `crates/dp-ffi/src/zone/counting.rs` counts the memory of Rust code, without a lock, because Rust may allocate at any time and in any thread.
