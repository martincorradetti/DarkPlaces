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

- **Size** is what the engine asked for. Headers and alignment come on top, as "actual" in `memlist` and "with headers" in `memreport`. In C, "actual" also grows with each block that is freed; here it is what the system really gave.
- **Parts of the engine** come from the name of the file that allocates. Some files allocate for others, such as `fs.c` and `zone.c` itself. There, the pool decides. The lists are in [subsystem.rs](../crates/dp-memory/src/subsystem.rs).
- **Frames:** nobody says when a frame ends, so it is over when something is allocated in a later one. With `sv_threaded 1`, blocks of the server count for the frame that the client is in.
- **Rust code** uses memory outside of the pools, for example for lists that only it needs. This is only counted, without places. The lists of these commands are in there, too.

## Builds and modes

| Build | Mode | What it knows |
|---|---|---|
| All | `count` | Current and highest use, blocks and calls for each pool and for all together, blocks for each frame, and which places the blocks that exist come from |
| `DP_ALLOC_DIAG=1` | `track`, the default there | Also how many blocks each place has allocated so far, how long they lived, and for each block its number, frame, time and thread |
| `DP_ALLOC_DIAG=1` | `strict` | Also whether blocks are used as they should be |
| `DP_ALLOC_DIAG=1` | `guard` | The same, and for some pools also the instruction that uses memory it shouldn't, even if it only reads |

`-memdebug` and one of these words on the command line chooses the mode. A diagnostic build needs 32 bytes more for each block, in all modes, and the area behind it in the mode `strict`. `memlist` doesn't show these, and leaves out the blocks of a pool if the list of them is damaged, which `memcheck` reports. But "with headers" in `memreport` has them. Neither has the pages of the mode `guard`.

`DP_ALLOC_DIAG=1` needs the Rust version, so either `DP_RUST=enabled` or `DP_ALLOC=rust`.

Without a lock, which is so if the engine has no threads, only the main thread may use the memory. Diagnostic builds stop if another one does.

`-memleaks` on the command line of a diagnostic build shows what still exists when the engine ends, and writes it to `memleaks.txt`. Settings, commands, maps and models are kept until then on purpose, so they are only counted at first. The file lists them separately at its end, because something new there could be a leak, too. The list of these files is `KEPT_UNTIL_THE_END` in `diagnostics.rs`.

## Strict mode

The strict mode knows all blocks from a table of its own, so it doesn't have to trust what is written in front of a block. It finds:

| Mistake | When it is noticed |
|---|---|
| A block is freed or resized a second time | At once, while the first one is kept. Later, the address is just unknown |
| An address is freed that no block has, for example one inside of a block | At once |
| Something was written in front of a block or past its end, up to the width of the area, or over what connects a pool with its blocks | When the block is freed or resized, by `memcheck`, or at the end |
| Something was written into a freed block | When the block is given back to the system, by `memcheck`, or at the end |

- Each block has an area of 32 bytes behind it with a pattern. `-memwidth BYTES` makes it wider.
- Freed blocks are filled with another pattern and kept, so that nothing else gets their place. `-memkeep MB` says how many of them, 64 MB if it isn't there. The oldest go first, and larger blocks than that aren't kept. Each one counts with its area and 128 bytes more.
- A report has the block, its pool and size, how far away the change is and what is there now, and where, when and in which thread the block was allocated and freed, and the mistake was noticed. It is printed, and is in `memmistakes.txt` in the directory of the user. This file can only be written after the start, so if the engine stops before its first frame, the report is only printed.
- Then the engine stops. With `memory_go_on 1` it goes on: a wrong free is ignored, and what was changed is repaired. If a block that is gone gets another size, there is a new one, but the engine stops if that call doesn't name the pool. If the list of the pool is damaged, it stops anyway, and nothing follows the wrong links until it has ended. `memory_reports` is how many mistakes are described then, 20 if nothing else is set. Others are counted. So are those that another thread makes, or the report itself, while one is written, whatever the setting says. Both settings can be changed at any time.

It doesn't find anything that is only read, such as data that was never written or that is freed already, although the pattern `dd` often shows the latter. It doesn't find writes that miss the areas, or memory that isn't from the pools, or which line wrote something. The guard mode and AddressSanitizer do.

A small block takes about 0.3 to 0.5 µs instead of 0.12 µs with `track`, and one of 1 MB about 0.4 ms, because all of it is filled and tested. A server with a small map uses about 36 MB more.

## Guard mode

The guard mode does all that the strict mode does. In addition, each block of some pools has pages of its own. After the last one is a page that nothing can use, and when the block is freed, all of its pages become like that. A wrong use stops the engine at the instruction that does it:

    Memory mistake: something was written past the end of a block
      block 2857 of 100 bytes at 0x7fd3b3e3cf90 in the pool Temporary Memory
      the address 0x7fd3b3e3d001 is 13 bytes after the end
      allocated at plant.c:7 in frame 428 by thread 1, 0 ms ago
      by the instruction at 0x7fd3f37061b1
      which is p.so+0x11b1

This goes to the standard error output, and on Windows also to a debugger. Then the engine handles the crash as always, with the functions that led there where the system can tell. `memory_go_on` has no effect on this. `addr2line` finds the line for the last number, if the engine is built with `STRIP=:` and `CFLAGS_EXTRA=-g`.

| Option | Meaning | Without it |
|---|---|---|
| `-memguard POOLS` | Which pools, with commas between the names. `*` at the end of a name stands for the rest of it, and `*` alone for all pools | `Temporary Memory`, `client*`, `server*`, `network connections`, `file management`, `sound`, `q3shaders` and `crypto` |
| `-memguardblocks NUMBER` | How many blocks can have their own pages at the same time | 25,000 |
| `-memguardsize MB` | How much space there is for addresses. Only blocks that exist need real memory | 1024, or 128 in programs for 32 bits |

- The data ends as close to the closed page as its alignment allows. Up to 15 bytes can be between them with the usual alignment. A pattern is there, so a change is noticed when the block is freed, as in the strict mode, but reading isn't noticed.
- If an address is in a closed page that belongs to no block, the report has the nearest block in front of it.
- What is in front of a block is only tested as in the strict mode.
- Addresses of freed blocks are used again as late as possible, after all others. Until then, using them stops the engine.
- If there are too many blocks, or no space for a large one, the engine says so once. Such blocks are only watched as in the strict mode. Linux limits how many parts with different rights a program can have, to 65,530 if nobody has changed it. Each block needs two, and the engine keeps 15,000 for everything else, so more than about 25,000 blocks need a higher `vm.max_map_count`. It says so if `-memguardblocks` is more than that.
- Each block needs at least one page of memory, 4 KB on most computers, and some microseconds more. All blocks of a server with a small map can have their own pages with `-memguard '*'`.
- The report exists on Linux (x86 and ARM with 64 bits) and Windows. Elsewhere, the engine only crashes.
- If the system uses the memory for the engine, for example when it reads from a file, it returns an error instead of stopping the engine.

## AddressSanitizer

    make sv-release DP_RUST=enabled DP_ALLOC_DIAG=1 DP_SANITIZE=address STRIP=:

This builds an engine in which the compiler tests each use of memory in C code, on Linux. The memory system tells it which bytes belong to nobody: headers, the areas behind blocks, and freed blocks as long as they are kept. The strict mode does that, so it is the default in such a build. Without this, a sanitizer only knows what the system gave to the engine, and misses the area between the data and the end of that.

It finds more than the guard mode: reads in front of blocks, all pools at once, and variables that aren't in a pool. It doesn't test Rust code, except for functions of the C library that Rust calls. The engine is slower in all it does.

ThreadSanitizer finds nothing in the test where threads use the memory at the same time. It needs a nightly version of Rust:

    cd rust/oracle
    CFLAGS=-fsanitize=thread RUSTFLAGS=-Zsanitizer=thread cargo +nightly test --release -Zbuild-std \
        --target x86_64-unknown-linux-gnu --features memory_diagnostics --test zone -- threads

## Compared with C

Measured on 2026-12-25 with Xonotic 0.8.6 on Linux, a computer with 4 shared cores, and OpenGL calls that draw nothing. Everything but the memory system was the same Rust code. Each number is the median of 5 runs, in turn with C's and Rust's memory system.

| | Demo | 8 bots | Time trial | Capture the flag, 10 bots |
|---|---|---|---|---|
| Average frame, C / Rust | 2.98 / 2.96 ms | 4.01 / 4.01 ms | 4.00 / 4.02 ms | 4.03 / 4.03 ms |
| 99% of the frames are below | 4.88 / 4.88 ms | 7.18 / 7.09 ms | 4.80 / 5.03 ms | 7.71 / 7.85 ms |
| Processor time for a frame | not measured | 2.85 / 2.81 ms | 2.18 / 2.26 ms | 3.10 / 3.19 ms |
| Memory of the process, at most | 1,723 / 1,730 MB | 3,087 / 3,087 MB | 3,025 / 3,026 MB | 3,295 / 3,298 MB |

- Runs of the same program differ by more than these numbers do. The matches are limited to 250 frames in a second, so their average says little, and the other rows say more.
- The longest frame of a run is between 7 and 105 ms with C, and between 11 and 207 ms with Rust. The 207 ms were in the very first run after the computer started, the next is 76 ms. Neither version is the better one in all four.
- A small block takes 3 to 4 ns more than in C (17 ns) to allocate and free, because more is counted. The client allocates 46 blocks in an average frame, and none in more than half of them. Blocks of 4 KB and more take the same time, and going through an array of the engine half the time.
- Long runs: a server with 8 bots stayed at 325 to 331 MB for 100 minutes. The one step in between is the list of entities, which grows by 256 when a match needs more, as in C. Another server went through 87 changes of maps and had 305.6 MB after the first few and 305.7 MB at the end. A client was at 590 MB after 4 changes and after 16.
- In the strict mode, 100 minutes of the same match had no mistakes. Neither had matches of the client in the strict and in the guard mode.
- Not tested here: a real graphics driver or sound card, macOS, BSD, ARM, and programs for 32 bits or browsers.

## How it is made

- `crates/dp-memory` has the pools, blocks and counters. All `unsafe` code that reads or writes blocks is in `block.rs`, with the rules at its start. Miri runs its tests, in both kinds of builds.
- `crates/dp-ffi/src/zone.rs` is what C calls: it locks, asks the system for memory and prints.
- `crates/dp-ffi/src/zone/report.rs` has the commands. They copy what they need while the pools are locked, and write the text afterwards.
- `crates/dp-ffi/src/zone/diagnostics.rs` has the modes of diagnostic builds and the texts about mistakes. `crates/dp-memory/src/strict.rs` finds them. No function of the engine is called while the pools are locked, and a report that needs memory itself doesn't start another one.
- `rust/oracle/tests/zone_strict.rs` makes each mistake of the table on purpose. The other tests of the memory system run in all modes, and `smoke.py --memory strict`, `smoke.py --memory guard` and `verify.py` run a server in these modes.
- `crates/dp-memory/src/guard.rs` has a table with an entry for each page, which says what block it belongs to. `crates/dp-ffi/src/zone/guard.rs` asks the system for pages, and has what runs after a wrong use. That can happen at any moment, so it only reads the table, without a lock and without allocating anything. It comes before the function of the engine for crashes, and always leaves the rest to that one. `rust/oracle/tests/zone_guard.rs` makes such mistakes in processes of their own.
- `crates/dp-memory/src/poison.rs` tells AddressSanitizer about blocks. `rust/oracle/tests/zone_asan.rs` tests this byte by byte, and GitHub runs it and a server with AddressSanitizer.
- `crates/dp-ffi/src/zone/counting.rs` counts the memory of Rust code, without a lock, because Rust may allocate at any time and in any thread.
