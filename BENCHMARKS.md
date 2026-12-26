# Speed and memory

Measured numbers to compare against, known regressions, and how to measure again. Raw data and scripts are in [rust/docs/measurements](rust/docs/measurements/README.md).

**Conditions, if nothing else is said:** 2026-12-26, commit `2c32dace`, Linux, a shared virtual machine with 4 cores (Xeon, 2.1 GHz), GCC 13, Rust 1.100, release builds. C is `DP_RUST=disabled` and Rust `DP_RUST=enabled`, from the same commit. Later commits up to `d98a49eb` don't change what was measured. The benchmarks of single functions are from there. Nobody measured a real graphics driver, macOS or ARM. Results on a real Windows computer are awaited, see [HANDOFF.md](HANDOFF.md#windows-validation).

Always measure C again on your own machine, and compare with that. The numbers here only show what to expect.

## Xonotic: who uses the processor

Xonotic 0.8.6, four scenarios: a demo, a match with 8 bots, a time trial, and capture the flag with 10 bots. OpenGL calls that draw are left out, so that Mesa's software renderer doesn't hide the engine. Shares are without Mesa.

| | Rust | C | Libraries |
|---|---|---|---|
| C build | 0% | 88.4% | 11.6% |
| Rust build, `7d15a584`, 2026-12-24 | 11.8% | 77.6% | 10.7% |
| Rust build, `2c32dace`, 2026-12-26 | 66.4% | 22.3% | 11.3% |

Of the 66.4%, 21.4 are in crates without `unsafe` and 45.0 in `dp-ffi`, mostly the interpreter for QuakeC.

By subsystem in percent, Rust build:

| Subsystem | Rust | C |
|---|---|---|
| QuakeC | 34.8 | 3.4 |
| Collision and physics | 13.8 | 0.7 |
| Renderer | 0.6 | 11.0 |
| Models | 6.9 | 0.0 |
| Mathematics | 6.3 | 0.0 |
| Client | 0.3 | 3.1 |
| Server | 0.2 | 2.7 |

The most expensive functions that are still C: `SV_PrepareEntityForSending` (2.2), `R_View_WorldVisibility` (1.8), `R_DrawModelSurfaces` (1.6), `R_DrawParticles` (0.9), `_R_CullBox` (0.9), `RSurf_PrepareVerticesForBatch` (0.7). The first 120 of each build are in `data/*-functions-top120.csv`.

## Xonotic: frame times and memory

Medians of three runs of each engine, in turn. Differences in time are within the spread of runs of the same engine. In the matches, Rust needs 7 to 9 MB less memory.

| | Demo | 8 bots | Time trial | Capture the flag |
|---|---|---|---|---|
| Average frame, C / Rust, ms | 2.97 / 3.03 | 4.02 / 4.02 | 4.00 / 4.00 | 4.02 / 4.02 |
| 99% of the frames are below, ms | 5.65 / 5.41 | 7.81 / 7.77 | 4.98 / 5.16 | 7.88 / 7.93 |
| 99.9% are below, ms | 7.8 / 7.2 | 11.3 / 10.4 | 5.8 / 6.7 | 10.9 / 10.8 |
| Processor time for a frame, ms | not measured | 2.79 / 2.81 | 2.12 / 2.16 | 3.02 / 3.07 |
| Highest memory of the process, MB | 1,718 / 1,725 | 3,089 / 3,080 | 3,026 / 3,019 | 3,299 / 3,291 |

Matches are limited to 250 frames in a second, so their average says little. The demo runs as fast as it can.

## Memory over time

| What | Result |
|---|---|
| Dedicated server, 200 changes between two maps | Level after about 100: 395 MB with C, 394 MB with Rust (`VmRSS`, 405,304 and 403,680 KB) |
| Server with 8 bots for 100 minutes, strict mode | 325 to 331 MB, no mistakes found |
| Client, 16 changes of maps, strict and guard mode | Level, no mistakes found |
| Restart of the renderer | Loses about 62 KB each time in Xonotic, in C and Rust ([bug 266](KNOWN_BUGS.md#266)) |
| Loading a map | The command buffer grows by 0.6 to 2 KB, with a limit, in C and Rust |
| "sprung a leak" from `memlist`, 2,520 bytes | At every start, the same in C. Four small blocks from `cmd.c` and `image.c` |

Pools of Xonotic on a Windows computer, `d9b2d01f`: 679 to 706 MB on two maps in turn, with no growth over 7 loads; 492 MB in the menu.

Which places allocate how much in 4 minutes of Xonotic is in `data/allocations.txt`: about 23 GB in total, half of it images while they are loaded. The memory system itself is compared with C's in [MEMORY.md](rust/docs/MEMORY.md#compared-with-c).

## Single functions

338 benchmarks at `d98a49eb`: 152 are over 10% faster than C, 52 over 10% slower, and the median is 5% faster. All of them are in [data/benchmarks.txt](rust/docs/measurements/data/benchmarks.txt), the slower ones also in [BUILD_STATUS.md](BUILD_STATUS.md). Differences under 5% are noise, and some benchmarks vary by 20% between runs.

### Regressions

Explained and accepted ones are in [PROGRESS.md](rust/docs/PROGRESS.md#benchmarks-over-10-slower). Not explained yet, or more than that page says:

| Benchmark | Against C | What is known |
|---|---|---|
| `Mod_ShadowMesh`, 20,000 triangles | 74 to 80% slower | It was 17% faster until the morning of 2026-12-26 (after `image.c`). A later commit changed the compiled code, probably what is inlined. Only when a map or model loads: 0.7 milliseconds more for 20,000 triangles |
| Interpreter, programs that only calculate with numbers | 53 to 55% slower, with vectors 13% | PROGRESS.md says 25%, measured earlier. Real programs also call functions and use entities, which is faster. In Xonotic, its main function takes 30.6% of the time, and 27.8% in C |
| `VM_bufstr_get`, `VM_buf_cvarlist` | 34 to 69% slower | A few nanoseconds for each call |
| `Image_Resample32`, sharp | 59 to 67% slower | 0.014 milliseconds for each picture |
| `AnglesFromVectors` | 18% slower with Rust 1.100, equal with 1.97 | The reason isn't known |

Optimizations wait until the owner asks for them. Regressions of whole frames would come first, and there are none.

## Measure again

### Single functions

    rust/tools/verify.py bench                  # all, 3 to 5 minutes, result in build-obj/verify/bench.txt
    cd rust/oracle && cargo bench -- SVVM       # only those with this in their name

C and Rust alternate, and the fastest of 200 samples counts. Close other programs.

### Demos

    rust/tools/verify.py link demos

compares frame times and highest memory of both builds as well (`build-obj/verify/demos.md`). More than 2% plus 1 MB of extra memory is a failure.

### Xonotic

    export X=$HOME/measure SRC=$HOME/darkplaces-measure S=$PWD/rust/docs/measurements/scripts
    git worktree add --detach $SRC HEAD        # a checkout for the engines, it is cleaned
    $S/setup.sh          # once: game, maps, tools
    $S/build.sh          # the engines c, rust, diag, sv-c, sv-rust
    $S/profile.sh        # who uses the processor
    $S/frametimes.sh     # frame times and memory, alone on the machine
    $S/server.sh sv-c 26101 200 & $S/server.sh sv-rust 26102 200 & wait
    CFG=changes.cfg     EXTRA="-memdebug strict" $S/run.sh diag changes strict 370
    CFG=allocations.cfg $S/run.sh diag changes alloc 265 && python3 $S/allocations.py $X/out/alloc/log

[Their README](rust/docs/measurements/README.md) says what they need and how long they take.

### Windows

The owner has a package with a test suite for Windows (PowerShell), for speed, loading times, growth of memory, and strict and guard mode. It isn't in this repository. What its results mean is in [HANDOFF.md](HANDOFF.md#windows-validation).

## After each large part

Measure the profile, the frame times and the allocations again, put the new numbers here with the commit, and keep the old rows of the first table. Put new raw data in `rust/docs/measurements/data`. The history is in Git.
