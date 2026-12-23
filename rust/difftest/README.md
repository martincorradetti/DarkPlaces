# Demo tests

`difftest.py` plays the same demos in two builds of the engine and compares what
happens, frame by frame and bit for bit. `rust/tools/verify.py demos` runs it on
the C and the Rust build, and so does GitHub on Linux and Windows.

    difftest.py --server C/darkplaces-dedicated RUST/darkplaces-dedicated \
                --client C/darkplaces-sdl RUST/darkplaces-sdl \
                --librequake build-obj/librequake

It needs `fteqcc`, and the clients need OpenGL. Without a screen, put
`xvfb-run -s "-screen 0 640x480x24"` in front.

## What is compared

| | Simulation | Playback |
| --- | --- | --- |
| Runs | a dedicated server that gets the player's input from the demo | a client that shows the demo |
| Exercises | physics, collision, QuakeC, network messages | parsing, interpolation, particles, lights, culling, client collision |
| State | all globals and entity fields of QuakeC, so also positions and velocities | entities as displayed, view, lights, particle sums, render statistics |
| Collision | question and answer of every trace | the same |
| Output | every message to the player | |

If anything differs, the test fails and prints the first frame and field that
differ, the largest deviation of each field, absolute and in units in the last
place, and traces that got the same question but gave another answer. It then
runs the reference build a second time, to tell a real difference from a test
that isn't repeatable.

Frame times and memory come from separate runs without state files. For each
frame the fastest of several runs counts. More than 2% plus 1 MB of extra peak
memory (the engine's pools or the heap) is a failure. Frame times are only
reported, because they vary too much between runs to fail on.

## Demos

| Demo | From |
| --- | --- |
| `arena` | A generated game (`arena.py`, `arena.qc`) with slopes, stairs, curves, water, a lift, a rotating door, monsters, projectiles and every kind of trace |
| `lq_e0m1`, `lq_e1m2`, `lqdm1` | Maps of [LibreQuake](https://github.com/lavenderdotpet/LibreQuake), a complete free game, played with random input |
| `demo2` | Comes with LibreQuake, played by a person. Playback only |

`--librequake DIR` downloads the game (115 MB) once and checks its hash.

After changing the arena map or `arena.qc`, or the network protocol, record the
demos again and commit them:

    xvfb-run difftest.py --record C/darkplaces-sdl --librequake build-obj/librequake

## Your own game and demos

    difftest.py --client C/darkplaces-sdl RUST/darkplaces-sdl --game ~/quake --demo my.dem

`--game` is the directory that contains `id1`. An ordinary demo only holds what
the server sent, so it can only be used for playback. For simulation too, record
the player's input: start a map with `-difftest_recordinput
+sv_autodemo_perclient 2`, play, and pass the demo from `id1/demos` with
`--server` and `--map NAME`. Without `-difftest_recordinput` the engine has the
original bug, which writes something else in place of the input.

## Intended changes

`--tolerance FIELD=X` accepts deviations up to X in one field. verify.py doesn't
use it: a replacement has to give identical results.

## How it works

The engine has five options, in `difftest.c`. Without them it behaves as before.

| Option | Effect |
| --- | --- |
| `-difftest_clock SECONDS` | Each frame advances time by this much, without waiting, and random numbers start from a fixed seed |
| `-difftest_state FILE` | Writes the state after each frame. `statefile.py` reads it |
| `-difftest_times FILE` | Writes the time and memory use of each frame |
| `-difftest_recordinput` | Demos made with `sv_autodemo_perclient 2` hold what the client sent |
| `-difftest_replay DEMO` | Dedicated server: connects a player that sends the input from this demo, and quits at its end |

## Limits

- It compares two builds, so it can't notice what is wrong in both.
- A simulation isn't the game that was recorded: the server starts a few frames
  earlier and uses other random numbers. It is the same in both builds.
- Only code that the demos reach is tested. [BUILD_STATUS.md](../../BUILD_STATUS.md)
  lists faults that were put into the Rust code on purpose and which of them the
  demos noticed. The tests in `oracle` and `smoke` are there for the others.
- Pixels, sound, menus and real graphics drivers aren't compared.
