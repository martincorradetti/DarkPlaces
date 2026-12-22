# Progress

Last updated: 2026-12-22

| Stage | State |
|---|---|
| 1. Self-contained code | 4 of 10 files migrated |
| 2 to 8 | Not started |

4 of 118 C files have a Rust replacement: 797 of 138,471 code lines. All are off by default and none is validated in a real game yet.

## Migrated files

| File | Comparison with the C file | Speed against C | Default |
|---|---|---|---|
| `com_crc16.c` | Equal for all two-byte inputs, lengths to 1 MiB, 170,000 packet sequence numbers | 22% faster from 1 KiB; 3% slower for case-insensitive 16-byte names | C |
| `mdfour.c` | Equal for lengths 0 to 1000, about 1 MiB and about 512 MiB; RFC 1320 vectors | 1 to 4% faster from 1 KiB; 25% faster at 16 bytes | C |
| `polygon.c` | Bit-identical on 200,000 random cases per function and precision | Brush faces within 5% either way; single triangles about 40% faster | C |
| `curves.c` | Bit-identical on 5,000 random surfaces, 50,000 tessellation factors and 50,000 pairs of neighbours | Points 14 to 38% faster, triangle lists 17% faster; choosing the tessellation 16% slower | C |

Times are the fastest of 200 samples on a shared 4-core x86-64 machine, GCC 13 at the engine's release flags against rustc 1.97. Differences under 5% are noise. Repeat with `cargo bench` in `rust/oracle`.

## Engine checks

Build, platform and test status is in [BUILD_STATUS.md](../../BUILD_STATUS.md). In short, the server and the client build, run and behave the same with and without the replacements, on Linux and Windows, on a generated map. No real game, map, mod or graphics driver was used.

## Intended differences from C

- `mdfour_begin`, `mdfour_update` and `mdfour_result` don't exist in the Rust build. Nothing calls them.
- Negative lengths count as zero. In C they read or write out of bounds.
- `CRC_Block_CaseInsensitive` only lowers ASCII letters. The C file follows the process locale, which the engine never sets.

- Curved surfaces with an even number of columns or rows are ignored. The map loader rejects them first; in C the functions would read past the end of the grid.

## Benchmarks over 10% slower

- `Q3PatchTesselationOnX`: 0.03 microseconds more for a surface of 9x9 control points. It runs twice for each curved surface when a map loads, so a map with 10,000 of them loads less than 1 millisecond slower.

## Next

The steps for each file are in the [Rust README](../README.md#replacing-a-c-file). `svbsp.c`, then `bih.c`. (`svbsp.c` has its own polygon splitter with different rounding, so it can't share the one from `polygon.c`.)

## Reproducing the analysis

Needs `gcc`, `make`, `ctags`, `binutils`, `libsdl2-dev`, `libjpeg-dev` and Python 3. `SRC` is a clone at commit `6d754e43`; build in a separate copy, `BUILD`.

```sh
sed -i 's/^cvar_t r_vis_bouncevis;/extern &/' "$BUILD/render.h"
make -C "$BUILD" sdl-debug && make -C "$BUILD" sv-debug
OBJ="$BUILD/build-obj/debug"
python3 rust/tools/analyze.py "$SRC" "$OBJ/darkplaces-sdl" "$OBJ/darkplaces-dedicated" rust/docs/analysis/data
python3 rust/tools/migration_order.py rust/docs/analysis/data
python3 rust/tools/check_dispatch.py "$SRC"
python3 rust/tools/runtime_diff.py rust/docs/analysis/data CONSOLE_LOG...
```

A console log for the last script is the engine's output, colour codes removed, after `cvarlist` and `cmdlist`.
