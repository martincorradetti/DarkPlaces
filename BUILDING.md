# Building and checking

For the branch `rust-migration` on Linux and Windows. What has been tested on which platform is in [BUILD_STATUS.md](BUILD_STATUS.md).

## Choose a build

| Command | Result |
|---|---|
| `make sdl-release` | Client, everything from C. Needs no Rust. This is the default |
| `make sdl-release DP_RUST=enabled` | Client with every Rust replacement |
| `make sv-release DP_RUST=enabled` | Dedicated server. The same switches work for both |
| `... DP_RUST="collision world"` | Only these replacements. The names are in `MIGRATED`, `MIGRATED_CLIENT` and `MIGRATED_PARTS` in `makefile` |
| `... DP_RUST=enabled DP_ALLOC=c` | All of Rust, but C's memory system. `DP_ALLOC=rust` is the reverse |
| `... DP_RUST=enabled DP_ALLOC_DIAG=1` | Diagnostic build: `memmark`, `memleaks`, strict and guard mode, see [MEMORY.md](rust/docs/MEMORY.md) |
| `... DP_RUST=enabled DP_ALLOC_DIAG=1 DP_SANITIZE=address STRIP=:` | Also with AddressSanitizer, Linux only |
| `... STRIP=:` | Keeps the names of functions, for debuggers and for addresses of crashes |

The programs are `darkplaces-sdl` and `darkplaces-dedicated`, with `.exe` on Windows. Changing the switches needs no `make clean`. Add `-j$(nproc)`.

## Linux

Tested on Ubuntu 24.04, x86-64, with GCC 13.3, Rust 1.100 and Python 3.13. GitHub uses Ubuntu 24.04, too.

    # to build
    sudo apt-get install build-essential git curl libsdl2-dev libjpeg-dev zlib1g-dev
    # for all checks
    sudo apt-get install python3 fteqcc xvfb xauth libgl1-mesa-dri libglx-mesa0 \
        libvorbisfile3 libvorbisenc2 libtheora0 libxmp4

A current Rust, with Cargo, `rustfmt` and `clippy`. 1.100 is tested, 1.85 is too old by one line ([HANDOFF.md](HANDOFF.md#outstanding)), and so is Ubuntu 24.04's own package. Use [rustup](https://rustup.rs):

    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

Then:

    git clone https://github.com/martincorradetti/DarkPlaces.git && cd DarkPlaces
    git checkout rust-migration
    make -j$(nproc) sv-release sdl-release DP_RUST=enabled

The engine itself uses no crates from the internet. The tests in `rust/oracle` download `cc` and `libz-sys`, and what those need.

## Windows

### On Windows

This is what GitHub does. The programs only run where the DLLs below are found.

1. Install [MSYS2](https://www.msys2.org), and open its **UCRT64** terminal.
2. `pacman -Syu`, then `pacman -S git make mingw-w64-ucrt-x86_64-{gcc,rust,SDL2,python}`
3. In the checkout:

       make -j$(nproc) sv-release sdl-release DP_MAKE_TARGET=mingw DP_LINK_JPEG=dlopen DP_RUST=enabled CC=gcc

The Visual Studio project builds C only.

### On Linux, for Windows

The programs that the owner gets are made like this.

    sudo apt-get install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64
    rustup target add x86_64-pc-windows-gnu
    curl -fLO https://github.com/libsdl-org/SDL/releases/download/release-2.32.10/SDL2-devel-2.32.10-mingw.tar.gz
    tar xzf SDL2-devel-2.32.10-mingw.tar.gz -C /tmp

    SDL=/tmp/SDL2-2.32.10/x86_64-w64-mingw32
    make -j$(nproc) sdl-release DP_MAKE_TARGET=mingw DP_LINK_JPEG=dlopen DP_RUST=enabled \
        CC=x86_64-w64-mingw32-gcc WINDRES=x86_64-w64-mingw32-windres STRIP=x86_64-w64-mingw32-strip \
        SDLCONFIG_UNIXCFLAGS="-I$SDL/include/SDL2 -Dmain=SDL_main" \
        SDLCONFIG_UNIXLIBS="-L$SDL/lib -lmingw32 -lSDL2main -lSDL2 -mwindows"

Use a second checkout for Windows (`git worktree add`), or run `make clean` when you change between Linux and Windows. That also deletes what `verify.py` has downloaded and written to `build-obj`. `sv-release` needs no SDL.

### DLLs

`SDL2.dll` (`$SDL/bin`, or from MSYS2) has to be next to the client. Everything else is part of Windows or loaded only if it is there: libjpeg, libpng, zlib, libvorbis, libtheora, FreeType, libcurl, libxmp and the crypto libraries `d0_blind_id`. Xonotic brings them in `bin64`. A build that needs any other DLL isn't compatible with what the owner has installed. Check with:

    x86_64-w64-mingw32-objdump -p darkplaces-sdl.exe | grep "DLL Name"

The client of today needs SDL2, KERNEL32, USER32, SHELL32, USERENV, WINMM, WS2_32, msvcrt, ntdll, bcryptprimitives and api-ms-win-core-synch-l1-2-0.

### A release for the owner

- One commit that passed all checks here and on GitHub. Both builds from that commit: release, and diagnostic with `DP_ALLOC_DIAG=1`.
- Each in its own ZIP, as `darkplaces-rust.exe`, without game data. Together with the full hash of the commit and a short list of changes. Keep the copies built with `STRIP=:`, to find the place of a crash by its address.
- Start both with a real game before delivery, and say where they were tried. Wine only shows that they start and play, not how fast they are.

## Check a change

    rust/tools/verify.py --write-status

runs everything on Linux in 20 to 30 minutes, and writes the results to `BUILD_STATUS.md`. Every check has to pass. The first run also downloads LibreQuake (115 MB). To run some of them:

| Check | What it does | Minutes |
|---|---|---|
| `lists` | The makefiles, `dp-ffi` and `oracle` name the same files | 0 |
| `rust` | Format, Clippy, unit tests | 1 |
| `compile`, `link` | Both configurations, without warnings, and also other memory systems | 3 |
| `equivalence` | Rust against the original C functions | 9, the first time up to 15 |
| `runtime` | Both servers and both clients play a generated map | 2 |
| `demos` | The same demos in both builds, frame by frame. After `link` | 2 |
| `clean` | A build from scratch, from the files that Git knows | 1 |
| `bench` | Benchmarks. Never fails | 3 |

- `equivalence` prints nothing until it is done. If your tools have a time limit, run it in the background, or start it again: what is compiled stays.
- `clean` only sees files after `git add`.
- `runtime` and `demos` use fixed network ports: don't run two of them on one computer at the same time.
- Don't change files or build in the same checkout while it runs.

### More checks

In `rust/oracle`:

    # tests of one file
    cargo test --release --test collision
    # undefined behaviour of C stops the test; see rust/README.md for the exceptions
    CFLAGS="-fsanitize=signed-integer-overflow,float-cast-overflow -fsanitize-trap=all" \
        CARGO_TARGET_DIR=/tmp/ub cargo test --release --test collision
    # do the tests compile for Windows?
    cargo test --release --no-run --target x86_64-pc-windows-gnu

In `rust`, the memory system with Miri (needs `rustup toolchain install nightly --component miri,rust-src`):

    cargo +nightly miri test -p dp-memory

At the top of the checkout:

    # runtime test with AddressSanitizer: C server as reference, Rust with ASan
    make -j$(nproc) sv-release && mv darkplaces-dedicated /tmp/reference
    make -j$(nproc) sv-release DP_RUST=enabled DP_ALLOC_DIAG=1 DP_SANITIZE=address STRIP=:
    python3 rust/smoke/smoke.py /tmp/reference ./darkplaces-dedicated

Your own game and demos: [rust/difftest/README.md](rust/difftest/README.md).

### On GitHub

Each push to `rust-migration` runs 9 checks ([workflow](.github/workflows/rust-migration.yml)): building on Linux and Windows, with C and with Rust, comparison and runtime tests on both, and a server with AddressSanitizer. They take about 30 minutes. A push to a branch `claude/...` runs them as well, but such a branch is public.

    C=$(git rev-parse HEAD)      # or the last commit without [skip ci]
    gh api repos/martincorradetti/DarkPlaces/commits/$C/check-runs \
        --jq '.check_runs[] | [.name, .status, .conclusion] | @tsv'

No output means that nothing was checked, not that it passed. If only "Equivalence / Linux" fails there, compare the versions of Rust first: GitHub has the newest one, whose lints know new rules.

## Problems

| Symptom | Reason |
|---|---|
| `edition2024` is required, or `*mut Pass: Default` is not satisfied | Rust is too old |
| Undefined references after switching branches | Build with `make clean` once |
| macOS: changed switches have no effect | GNU make 3.81 can't notice them. `make clean` |
| BSD | `BSDmakefile` doesn't work, in the original neither |
| The client doesn't start without a screen | `xvfb-run -s "-screen 0 1024x768x24"` in front of it |
| Wine doesn't start the program | Start it with an empty environment: `env -i HOME=$HOME PATH=$PATH DISPLAY=$DISPLAY wine ...` |
