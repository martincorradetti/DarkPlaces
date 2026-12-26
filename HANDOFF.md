# Handoff

The state of the work, for whoever continues. Rules are in [AGENTS.md](AGENTS.md). Replace what is out of date instead of adding to the end; Git keeps the history.

**Writer: nobody**

Updated: 2026-12-26, by Claude.

## Now

- **Migration is paused by the owner.** It continues only when the results of the Windows tests have been reviewed and the owner says so.
- **Latest validated commit: `d98a49eb`** (`d98a49ebf2db33a469debaead4b8f039afbc5500`). All 9 local checks passed: 397 comparison tests, 315 unit tests, both runtime tests, demos. All 9 checks on GitHub passed. Later commits only change documents and add `rust/docs/measurements`.
- 68 of 118 C files and 12 parts of 5 more have a Rust version, about 31% of the lines and 66% of the processor time in Xonotic. C is the default. See [MIGRATION.md](MIGRATION.md).
- Nothing unfinished is on `rust-migration`.

## Allowed during the pause

- Analyze the C code and the Windows results.
- Review migrated code, and add tests that belong to it.
- Correct mistakes in Rust code that is already merged, if they change behaviour or can crash, with all checks.
- Correct documents, and repair a broken build.

Not allowed: replacing more C code, optimizations, changes of the architecture.

## Next steps

1. **Windows results.** The owner runs the test suite and gives the ZIP to Codex. Evaluate it as described [below](#windows-validation), and tell the owner what passed, what failed and what isn't clear.
2. **Independent analysis of the C code** by Codex, see [below](#independent-analysis). The owner compares it with that of another model.
3. The owner reviews both, and decides about the order in [MIGRATION.md](MIGRATION.md#next) and its open questions.
4. If the owner then resumes the migration: the loaders for Quake 1, 2 and Source in `model_brush.c`. The loader for Quake 1 has an unfinished start in a private checkpoint. Its remaining steps are:
   1. Apply the patch to `d98a49eb` or later (it applies without conflicts there), and make `model_brush_quake1.rs` compile. The safe reader in `dp-model` compiles, and its 7 unit tests pass.
   2. `ALLOW_UPDATES` has a wrong value there. It has to be `0x2000`.
   3. Put `#ifndef DP_RUST_MODEL_BRUSH_QUAKE1` around the functions that Quake 2 doesn't use, and add the part to the makefile with the parts it depends on.
   4. The C code of these loaders changed after the patch was made. Compare with `git log -p -5 -- model_brush.c model_shared.c`, and take that over.
   5. Tests, benchmarks, documents, review: [rust/README.md](rust/README.md#replacing-a-part-of-a-file).

## Windows validation

**What is tested.** `d98a49eb`, in three builds: `release` and `diagnostic` with all Rust parts, and `original-c`, the C code of the same commit. The owner uses Xonotic on their own computer. The suite is made of PowerShell scripts and comes in `RustPlaces-Windows-Tests-d98a49e.zip`, whose `README.txt` has expected results, limits and durations of each test. Its result is `RustPlaces-results-d98a49e-*.zip`.

**Handle it with care.** Unpack it in a new directory outside of the checkout. It describes a private computer, and the log of test 10 has names and chat of other people. Never commit it or parts of it. Report to the owner in your conversation; only a summary without such data goes into this file, after the owner agreed.

**Read it in this order:**

1. `SUMMARY.txt`: PASS, WARN, FAIL or INFO for each check. `system.txt`: does it say the right commit, computer and graphics driver?
2. `checks.csv`: which tests ran at all. A missing test is not a passed one.
3. `speed.csv` and `loading.csv`: compare `release` with `original-c`, never `diagnostic`. Use the raw values, and look at the spread between runs of one program before you believe a difference.
4. `states.csv` in the folders 04 and 05: memory after each round. The first round doesn't count, because things are loaded that stay. Growth only points to Rust if `original-c` doesn't grow the same way.
5. `match.csv` in 08: memory and frame times in a long match.
6. Reports of mistakes in 06 and 07 (strict and guard mode). A single "Memory mistake" is a finding, even if the game went on. The report has the place in the code.
7. Answers and logs of 09 and 10, which were played by hand.

**Known, and the same in C:** 2,520 bytes "leaked" at the start; about 62 KB lost with each restart of the renderer ([bug 266](KNOWN_BUGS.md#266)); up to 2 KB for each map in the command buffer; `menu.dat` grows with the highest frame rate of the menu and doesn't shrink; models and sounds stay loaded after leaving a game.

**Limits of the suite.** Before delivery it only ran under Wine, with PowerShell 7 and a software renderer, mostly shortened. Windows PowerShell 5.1, a real graphics driver, the counter for graphics memory and public servers (test 10) weren't tried. So an error in the suite is as likely as one in the engine: look at the logs first. Its limits for warnings and failures are estimates.

If something points to a vulnerability, it goes to the owner privately, not here.

## Independent analysis

The value of a second analysis is that it is independent. So, for one of the C code:

1. Look at the original: `git worktree add ../dp-original 6d754e43`. That is the last commit before the migration, equal to `master`.
2. Form your own view of architecture, memory ownership, performance, correctness and priorities, and write it down, **before** you read [codebase-analysis.md](rust/docs/analysis/codebase-analysis.md), [MIGRATION.md](MIGRATION.md), [BENCHMARKS.md](BENCHMARKS.md), [KNOWN_BUGS.md](KNOWN_BUGS.md), `PROGRESS.md`, `ROADMAP.md` or the private documents.
3. Then compare, and list what agrees, what differs and what only one of both found. Say how you know each thing: seen, measured or read.
4. Give the result to the owner. **Don't push it.** The owner decides what can be public.

What differs from the original C code outside of `rust/`: `git diff 6d754e43 origin/rust-migration -- '*.c' '*.h' '*makefile*' ':!rust'`. Reasons for a difference:

- `difftest.c`, `difftest.h` and the calls to them: recording for the demo tests, off unless asked for on the command line.
- `#ifndef DP_RUST_...` around functions that have a Rust version, and small functions that give Rust access.
- `render.h`: one setting was defined in a header, so current compilers couldn't link the engine ([bug 1](KNOWN_BUGS.md#1)).
- `4a9cd67d`: warnings of the compiler in `fs.c` and `gl_rsurf.c`.
- The makefiles: the switches and the lists of files.
- A few corrections that the owner approved. Keep them.

## Outstanding

| What | State |
|---|---|
| Results from a real Windows computer | Awaited |
| Files without an independent review | The first 21: `bih`, `collision`, `com_crc16`, `com_ents`, `com_ents4`, `com_infostring`, `com_msg`, `curves`, `filematch`, `fractalnoise`, `hmac`, `mathlib`, `matrixlib`, `mdfour`, `mod_skeletal_animatevertices_generic` and `_sse`, `polygon`, `portals`, `svbsp`, `utf8lib`, `world`. The comparison tests cover them. All later files and parts were reviewed. A good task for the pause |
| Rust 1.85 isn't enough, although `Cargo.toml` says so | `core::mem::take` of a pointer in `model_shared_materials.rs:771` needs a newer version. 1.100 works, 1.85 doesn't, those between weren't tried. `core::mem::replace(pass, core::ptr::null_mut())` corrects it. Then add `cargo +1.85 check --workspace` to `verify.py`. The code stays as it is until the Windows results are in, so that they belong to the newest code |
| `DP_RUST` with only some files | The compiler warns about unused functions. Harmless |
| Some benchmarks got slower or are slower than documented | Not investigated, see [BENCHMARKS.md](BENCHMARKS.md#regressions) |
| `dp-model` has no `unsafe`, but unlike the other safe crates doesn't forbid it with `#![forbid(unsafe_code)]` | One line, with the next change of code |
| `cargo bench -- "200 queries"` hangs | Reproduced, not investigated. `SVBSP 200 queries` probably needs the benchmark before it. The full run works |
| Once, the sound of the C and the Rust client differed on Windows | Not explained, see [BUILD_STATUS.md](BUILD_STATUS.md#unresolved-issues) |
| Old branches `agent/framedata`, `claude/*`, `wip/sv_move` on GitHub | Merged or out of date. Don't build on them. Deleting them is up to the owner |

## Checks that are left

The last session ended because of a usage limit. Whoever continues does these first:

1. See whether the 9 checks on GitHub passed for the commit that added this page (`git log --format=%H -1 -- AGENTS.md`). It only has documents and measurement scripts. The last code commit, `d98a49eb`, passed all.
2. The portable measurement scripts were tried on `d98a49eb` with short runs. `setup.sh`, `build.sh`, `profile.sh`, `server.sh`, `run.sh` and `allocations.py` work, and the profile gave the known shares (66% Rust, 23% C, 11% libraries). `frametimes.sh` was only tried in parts, with one run each while other programs ran, so its numbers weren't kept.
3. The corrections of these pages after an independent check weren't read by a second person.

## Assumptions

- Xonotic stands for real games. Nexuiz and LibreQuake were tried with the first seven files only, LibreQuake also in the demos. Other mods weren't.
- Code that no test in the engine reaches is right because the comparison tests say so. [BUILD_STATUS.md](BUILD_STATUS.md#test-coverage) says for each file what isn't reached, for example the protocols DP1 to DP4, which nobody can join.
- x86-64 with little-endian numbers and SSE. Results of undefined C code are taken as GCC gives them there.
- Numbers from a shared virtual machine are good enough to compare two builds, not to predict a frame rate.

## Never tested

Real sound output; two computers over a network; macOS, BSD, ARM and 32 bits; builds with `DP_LINK_ODE`; a game of many hours by a person; real graphics drivers, except for a short game of the owner with early builds.

## Private checkpoints

This repository is public, with all of its branches. Unfinished work and private documents are kept outside, in the package `RustPlaces-private-handoff` that the owner has. Its `START-HERE.md` says what is in it.

A checkpoint is a folder `checkpoints/YYYY-MM-DD-topic/` with:

- `README.md`: the commit it is based on, what works, what doesn't, what is missing, the next step, and who wrote it;
- the work as a patch: `git add -A && git commit -m "WIP topic" && git format-patch --binary -1 --stdout > work.patch`;
- its private tests, if there are any.

Give it to the owner before you stop, and mention here that it exists. Mark one that is finished as done, so that nobody continues with it.

| Checkpoint | About | State |
|---|---|---|
| `2026-12-26-quake1-loader` | Loader of Quake 1 maps, for `d98a49eb` | Unfinished, paused. Doesn't compile |

## How to update this page

Change `Updated`, `Writer`, the validated commit, `Now` and `Next steps` after each finished batch, and before a usage limit. A commit counts as validated when `verify.py --write-status` and the 9 checks on GitHub have passed for it. Write what you know, what you assume and what you didn't check.
