#!/bin/bash
# build.sh: builds the engines to compare from the checkout in $SRC (it is cleaned!) into $X/bin
set -e
: "${X:?}" "${SRC:?a checkout of rust-migration that nothing else uses}"; cd "$SRC"
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
export CARGO_PROFILE_RELEASE_DEBUG=2   # line tables for an.py; the code stays the same
b() { make clean >/dev/null; make -j4 $2 STRIP=: CFLAGS_EXTRA=-g "${@:4}" > "$X/bin/$1.log" 2>&1; cp $3 "$X/bin/$1"; echo "built $1"; }
b c        sdl-release darkplaces-sdl DP_RUST=disabled
b rust     sdl-release darkplaces-sdl DP_RUST=enabled
b diag     sdl-release darkplaces-sdl DP_RUST=enabled DP_ALLOC_DIAG=1
b sv-c     sv-release darkplaces-dedicated DP_RUST=disabled
b sv-rust  sv-release darkplaces-dedicated DP_RUST=enabled
