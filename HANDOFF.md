# Where the migration stopped (2026-12-23, 18:00 UTC)

This branch, `wip/sv_move`, is **not verified**. Don't merge it before every check has passed.
Delete this file before merging.

## Verified

`rust-migration` at `d5d2b286993bc9ae5c25b5f3d9b98baff0035ccf`: 29 of 118 C files, all 8 GitHub
checks passed. The Windows binary is built from this commit.

## Unfinished: `sv_move.c` (file 30)

Passed so far, on Linux only:
- 96 unit tests, no compiler warnings
- differential tests (60,000 games with 3 actions each, 20,000 with strange numbers), also with
  traps for undefined behaviour in the C code
- 12 of 12 deliberate mistakes noticed by them
- server runtime test in C and Rust with 12 fixed random seeds: the monsters' lines are the same
- benchmarks: `SV_CheckBottom` -6%, `SV_movestep` +23% (99 to 122 ns, without real traces),
  `VM_SV_MoveToGoal` +3%

Not passed: the last run of `verify.py lists rust compile link equivalence runtime demos clean`
ended with an error, because `clean` only sees files that git knows and the new crate
`dp-physics` wasn't added yet. The results of the other checks in that run weren't looked at.
Not done: demos, client runtime test, Windows, independent review.

Next steps:
1. `git switch rust-migration; git merge --squash wip/sv_move`, without `HANDOFF.md`.
2. `python3 -B rust/tools/verify.py --write-status`. Everything has to pass.
3. Put a mistake into it on purpose and see that the runtime test and the demos notice it.
4. Documents: coverage table and platform state in `BUILD_STATUS.md`; `rust/docs/PROGRESS.md`
   (30 files, benchmarks, differences: `c_yes` and `c_no` left out, numbers that don't fit into an
   `int` become the smallest one, no entity becomes the world); candidates in
   `rust/docs/analysis/codebase-analysis.md`; crate `dp-physics` in `rust/README.md`; list
   `sv_move.c` as a file without independent review.
5. `KNOWN_BUGS.md` 42: `sv_move.c`, `SV_NewChaseDir` tries 215 instead of 225 degrees for the
   diagonal to the south west. By reading. Same in Rust.
6. Commit, push, wait for all 8 GitHub checks.

## Results that aren't in the documents yet

Deliberate mistakes against the demo comparison (arena and lq_e1m2), for the table in
`BUILD_STATUS.md`:
- Noticed: `collision` (surfaces moved by 1/32 unit), `com_msg` (rounding of positions)
- Not noticed: `world` (all grid cells shifted), `mathlib` (sign in one angle conversion),
  `matrixlib` (scale off by 0.0001), `fractalnoise`, `filematch`, `utf8lib`, `palette`,
  `meshqueue`. The differential and runtime tests have to cover these.

## After that

1. `phys.c`, then other files with few dependencies.
2. `model_brush.c`: its trace code needs the file to be split, postponed because there is no
   refactoring yet.
3. Find out why `AnglesFromVectors` is slower, and why the benchmark filter "200 queries" hangs.
4. Independent review of the files that were migrated without one.
5. Remove the branches `agent/*` and `integrate`, which are merged.
6. Never tested: real graphics drivers and sound cards, saved games, two machines, macOS, BSD.

Rules: no subagents until Martin says otherwise, one commit for each verified file, bugs of the C
code are only written down, no refactoring yet.
