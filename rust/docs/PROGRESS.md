# Progress

Last updated: 2026-12-22

| Stage | State |
|---|---|
| 1. Self-contained code | 3 of 10 files migrated |
| 2 to 8 | Not started |

3 of 118 C files have a Rust replacement: 520 of 138,471 code lines. All three are off by default and none is validated in a real game yet.

## Migrated files

| File | Comparison with the C file | Speed against C | Default |
|---|---|---|---|
| `com_crc16.c` | Equal for all two-byte inputs, lengths to 1 MiB, 170,000 packet sequence numbers | 22% faster from 1 KiB; 3% slower for case-insensitive 16-byte names | C |
| `mdfour.c` | Equal for lengths 0 to 1000, about 1 MiB and about 512 MiB; RFC 1320 vectors | 1 to 4% faster from 1 KiB; 25% faster at 16 bytes | C |
| `polygon.c` | Bit-identical on 200,000 random cases per function and precision | Brush faces within 5% either way; single triangles about 40% faster | C |

Times are the fastest of 200 samples on a shared 4-core x86-64 machine, GCC 13 at the engine's release flags against rustc 1.97. Differences under 5% are noise. Repeat with `cargo bench` in `rust/oracle`.

## Engine checks

- Release builds of the client and the dedicated server link with all three replacements, and with none.
- The dedicated server gives identical output in both builds on the generated map: 400 traces, 126 brushes, a bouncing entity, hashes from QuakeC, and signed rcon commands.
- Changing one comparison in the polygon code makes both the comparison tests and this check fail.

Not checked:

- The client was linked but not run; there is no GPU here.
- No real game, map or mod was used.
- `BSDmakefile` was edited but not run. Rust builds on macOS, Windows and WebAssembly were not tried.

## Intended differences from C

- `mdfour_begin`, `mdfour_update` and `mdfour_result` don't exist in the Rust build. Nothing calls them.
- Negative lengths count as zero. In C they read or write out of bounds.
- `CRC_Block_CaseInsensitive` only lowers ASCII letters. The C file follows the process locale, which the engine never sets.

## Next

`curves.c`, then `svbsp.c`, which can call the Rust polygon code directly, then `bih.c`.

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
