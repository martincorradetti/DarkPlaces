# Measurements

Raw data and scripts for [BENCHMARKS.md](../../../BENCHMARKS.md).

## Data

From 2026-12-26. `c-` is the build with `DP_RUST=disabled`, `rust-` the one with `DP_RUST=enabled`, both of `2c32dace`.

| File | Contents |
|---|---|
| `c-summary.txt`, `rust-summary.txt` | Profile of Xonotic: shares for each run, scenario, subsystem and the most expensive functions |
| `*-functions-top120.csv` | The 120 most expensive functions, in percent without the OpenGL driver, for each language and scenario |
| `*-subsystems.csv` | The same for subsystems |
| `frame-times.txt` | Median, lowest and highest of three runs. Times in ms |
| `server-200-*-rss.txt` | Number of the map change, `VmRSS` and `VmData` in KB |
| `allocations.txt` | What each source file allocated in one session of Xonotic with the diagnostic build |
| `benchmarks.txt` | All benchmarks of single functions, from `d98a49eb` |

"Rust FFI" is code of `dp-ffi` and the bridges, "Rust logic" that of the other crates, and "External" libraries. A function counts for the innermost source file that isn't Rust's standard library, so C macros and inlined functions count where they were written.

## Scripts

For Linux. They need `X`, the absolute path of an empty directory for the game, engines and results, and `build.sh` also `SRC`, a checkout that nothing else uses.

    sudo apt-get install cmake g++ make git curl perl zip bc xvfb x11-utils xdotool imagemagick binutils llvm \
      linux-tools-generic libxml2-dev libglib2.0-dev libpng-dev libjpeg-dev zlib1g-dev libsdl2-dev libgl1-mesa-dri
    sudo sysctl kernel.perf_event_paranoid=1

| Script | Does | Takes about |
|---|---|---|
| `setup.sh` | Gets Xonotic 0.8.6 from GitLab, and compiles its programs and four maps | 30 minutes, 10 GB |
| `build.sh` | Builds the five engines | 10 minutes |
| `run.sh` | One scenario with one engine. The others use it | |
| `profile.sh` | Profile of both engines; `an.py`, `cg.py` and `final.py` evaluate it | 25 minutes |
| `frametimes.sh` | Frame times of both engines; `ft.py` evaluates them | 35 minutes |
| `server.sh` | A server that changes maps, and its memory | 12 minutes for 200 changes |
| `allocations.py` | A table from the log of a run with `allocations.cfg` | |

- The data above was made with an earlier version of these scripts, which had fixed paths. They were made portable afterwards and tried with short runs.
- `frames.c` is loaded into the engine. It counts frames, and with `NODRAW=1`, the default, it leaves out what makes OpenGL draw. `NODRAW=0` draws with Mesa.
- The light of the maps is compiled with `-fast`, so they aren't identical with those of the release. That doesn't matter for a comparison of two engines.
- If `perf` says that the program for the running kernel is missing, set `PERF` to one below `/usr/lib/linux-tools-*/perf`.
- Matches with bots differ from run to run. Only differences larger than those between runs of the same engine mean something.
