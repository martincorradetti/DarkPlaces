# Working on RustPlaces

RustPlaces is a fork of the DarkPlaces engine in which C files are replaced with Rust, one at a time, on the branch `rust-migration`. The engine stays complete and playable after every commit. This file has the rules for every AI coding agent that works on it. Claude and Codex take turns, so assume that the other one continues after you, without your conversation.

## Read first

1. [HANDOFF.md](HANDOFF.md): who may write now, what is finished, what is allowed next. **It can say that migration is paused.**
2. This file.

**If your task is the independent analysis of the C code, stop here** and follow [HANDOFF.md](HANDOFF.md#independent-analysis). The other pages have conclusions that you shouldn't know yet. Otherwise go on:

3. [MIGRATION.md](MIGRATION.md): what is migrated, what is next, and why things are built as they are.
4. [BUILDING.md](BUILDING.md): how to build and check. [BENCHMARKS.md](BENCHMARKS.md): how fast it is, and how to measure.
5. Before you replace a file: [rust/README.md](rust/README.md), which has the steps in detail.

If these files disagree with the code or with each other, find out which is right, and correct the other one. An instruction of the owner, Martin (`martincorradetti`), comes before everything here.

## What the owner decided

- Incremental migration inside the existing engine through C's interfaces. No rewrite from scratch, no separate engine.
- Correctness, maintainability, memory safety and speed come first. No mechanical translation of C architecture into Rust.
- The original C files stay in the repository, unchanged, as the reference and as the default build (`DP_RUST=disabled`). Only the owner decides on exceptions.
- Bugs of the C code are written down in [KNOWN_BUGS.md](KNOWN_BUGS.md) and not fixed, neither in C nor in Rust.
- Rust keeps all defined behaviour that players, mods and servers can observe, also when it is wrong. It never reproduces undefined behaviour or wrong memory accesses.
- No optimizations for their own sake, no JIT, no architectural redesign, and no unrelated changes during the migration.
- One verified migration is one commit. If a build or a check breaks, nothing new is started until it is fixed.
- Two agents at most work at the same time: one that leads, and one helper, for example for reviews.
- Routine technical decisions are the agent's. Ask the owner about critical ones: see [Ask first](#ask-first).

## Engineering standards

- Rust edition 2024. The goal is that Rust 1.85 is enough (`rust-version` in `rust/Cargo.toml`), so no `let` chains. One line misses it at the moment, see [HANDOFF.md](HANDOFF.md#outstanding).
- Logic goes into a crate that forbids `unsafe` (`rust/crates/dp-*`), with an interface that suits Rust. `dp-ffi` adapts it to the C signatures. `unsafe` is only allowed in `dp-ffi` and `dp-memory`.
- Every `unsafe` block is small and has a `SAFETY` comment that says why it is sound, not what it does. Clippy enforces that there is one.
- Ownership, `Drop` and safe types instead of manual memory handling, wherever C doesn't need to see the memory.
- No needless allocations or copies. No third-party crates in the engine. `cc` and `libz-sys` are only for the tests in `rust/oracle`.
- `cargo fmt` and Clippy without warnings, in `rust` and in `rust/oracle`. C code compiles without warnings on Linux.
- Comments and documents in plain, short English. Look at the files next to yours and follow their style.
- No placeholder is presented as finished. If something wasn't checked, say so.

## Constraints of the architecture

- **C's interface stays.** Exported functions and variables that other files use keep their name, type and initial value. Exports that nothing uses may go: add them to `NOT_REPLACED` in `rust/tools/verify.py`.
- **`longjmp`.** `Host_Error` and errors of QuakeC programs leave the frame with `longjmp`, over all functions in between. A Rust function that calls C code which may do that must not hold anything with a destructor (`Vec`, `Box`, guards) at that point, nor a reference to state that others can change.
- **Code of the game runs in between.** Calls into QuakeC can change any entity, move the list of entities, or stop the frame. Read again afterwards.
- **Panics end the process** (`panic = "abort"`). Damaged files and messages must lead to the same error as in C, or to the mildest safe result, and never to a panic.
- **Floating point is bit for bit the same.** Keep the order of operations, and the precision of each step (`float` or `double`).
- **Layouts of C structures** in `dp-ffi` are compared with the C headers by `rust/oracle`. Add yours there.
- **Memory** that C frees or reads comes from the engine's pools, with the same pool. Memory that only Rust sees is Rust's own.
- **Threads:** the client's sound runs in a thread of the audio library, and tasks run in worker threads. Don't assume a single thread in `zone`, `snd_*` and `taskqueue`.
- **Both ways must build:** `DP_RUST=disabled`, `DP_RUST=enabled`, and each file by itself. `make sv-release` needs no Rust for the first one.

## Testing

A migration is ready when all of these pass, in this order:

1. The Rust code compiles, and the whole engine compiles and links in both configurations.
2. **Comparison tests** in `rust/oracle` call the original C function and the Rust one with the same input, random and made by hand, and demand identical results, bit for bit. They count the interesting cases, to prove that they were reached.
3. **Deliberate mistakes:** break the Rust version in at least 12 ways, one at a time, and see a test fail for each. A mistake that nothing notices means that a test is missing.
4. The new tests once with undefined behaviour as an error, and compiled for Windows (commands in [BUILDING.md](BUILDING.md#more-checks)).
5. The runtime test (`rust/smoke`) reaches the code, on the server and the client, or `BUILD_STATUS.md` says what it doesn't reach. Nothing that it compares may depend on how many frames ran: GitHub's Windows machines are slow.
6. Benchmarks. Explain each one that is over 10% slower.
7. `rust/tools/verify.py --write-status`: all 9 checks. It needs about 25 minutes and writes `BUILD_STATUS.md`. Don't change files meanwhile.
8. An independent review, see below.
9. After the push, all 9 checks on GitHub.

After a test fails, run only that one again until it passes, then everything once. Don't change a test to accept a difference, unless the difference is intended: then list it in [PROGRESS.md](rust/docs/PROGRESS.md#intended-differences-from-c).

## Independent review

Whoever wrote the code doesn't review it. The reviewer can be a second agent, or the other AI, with nothing but the commit and these documents.

The reviewer:

1. Reads the C code first, and writes down what it does: results, order of calls, messages, memory pools, errors, and what happens at the limits. Only then reads the Rust code.
2. Checks each `unsafe` block against its comment: who owns the memory, how long it lives, alignment, aliasing, `longjmp`, calls that come back into the same code, and threads.
3. Looks at floating point (order, precision, NaN, conversions that don't fit), signed overflow, and sizes that come from files or the network.
4. Tries at least three mistakes of a kind that the author didn't try. Writes a test for anything suspicious.
5. Checks that the benchmarks measure what they say, and that documents and numbers are right.
6. Reports each finding with file and line, how to see it, how sure it is, and whether it must be corrected before the merge. "Nothing found" also says what was looked at.

The author corrects the findings, and the reviewer looks at the corrections. Say in the documents if a file had no independent review.

## One writer at a time

Only one agent changes `rust-migration` at any time. [HANDOFF.md](HANDOFF.md) has a line `Writer:` that says who.

1. `git fetch origin rust-migration && git show origin/rust-migration:HANDOFF.md`
2. If the writer is the other agent, only read, analyze and review, which nobody has to claim. Don't push. If its entry seems forgotten, ask the owner, and don't take over by yourself.
3. If it is `nobody`, put in your name, the time and the task, for example `**Writer: Codex, since 2026-12-27 09:00 UTC, correcting the tests of world.c**`. Push that as a commit of its own, with `[skip ci]` in the message. If the push is refused because someone was faster, start again at 1.
4. When you stop, bring `HANDOFF.md` up to date, set the writer to `nobody`, and push.

Never force-push or rewrite commits that were pushed. Work on several files at once in separate Git worktrees, and bring them together one by one.

## Commits

- Before a push, the last code commit has passed all checks on GitHub. After it, wait for the result before starting the next file.
- Message: `Replace X.c with Rust`, or what else changed, then a short plain explanation. End with the `Co-Authored-By` line of the AI that wrote it.
- Commits that only change documents can have `[skip ci]`. Commits with code never do. **Never push both together:** GitHub only looks at the newest commit of a push, and then checks nothing. Push the code, and the document commit afterwards.
- A new entry in `KNOWN_BUGS.md` needs a number. Ask the owner for the next free one, or look in the private package.
- With each migration, change what it makes out of date: `KNOWN_BUGS.md`, `rust/docs/PROGRESS.md`, `rust/docs/ROADMAP.md`, `MIGRATION.md`, `HANDOFF.md`, and `BENCHMARKS.md` if numbers changed. `verify.py` writes a part of `BUILD_STATUS.md`; its tables are written by hand.
- No pull requests, unless the owner asks for one.

## Security

This repository is public. Anything that is or could be a vulnerability is reported to the owner privately. It is never mentioned in this repository: not in code, comments, tests, commit messages, documents, branch names or pull requests, and not as a hint either. That includes results of an analysis of the C code, so keep those out of the repository until they have been sorted.

- Tests with such input are named `rust/oracle/tests/private_*.rs`. Git ignores them. Keep them with the private documents, too, because a checkout can get lost. Move them out of the checkout before `verify.py --write-status`, which counts all tests.
- Tell the owner in your conversation, or in a file outside of the checkout. No issue, no advisory, no push. Then go on with other work.
- The private documents and tests are in a package that the owner has. Ask for it if your task needs it. Don't upload it anywhere.
- Distinguish what was seen happening (confirmed) from what was only read in the code (suspected).

## Ask first

Ask the owner before you:

- resume the migration while `HANDOFF.md` says that it is paused, or change the order of the files;
- change the behaviour of C code, make Rust the default, or remove a C file;
- begin a change of the architecture, such as a new owner for `cl`, `cls`, `sv`, `svs` or `r_refdef`;
- add a dependency, or raise the oldest Rust version;
- publish anything: a release, a pull request, an issue, or a message to others.

## Before you stop

Usage limits can end a session without warning. So bring the handoff up to date after every finished batch, and before a limit is near, not only at the end:

1. Push what is finished and checked. **Never push unfinished or unchecked work** to `rust-migration`.
2. Save unfinished work as a private checkpoint, as [HANDOFF.md](HANDOFF.md#private-checkpoints) describes. Other branches of this repository are public, too.
3. Update `HANDOFF.md`: newest validated commit, state, next steps, assumptions, open questions and what wasn't checked. Remove what is no longer true.
4. Release the writer line, and push.
