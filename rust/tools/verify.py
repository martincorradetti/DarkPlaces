#!/usr/bin/env python3
"""Check a migration step before committing it.

    rust/tools/verify.py                 every check, in the order below
    rust/tools/verify.py rust link       only some of them
    rust/tools/verify.py --write-status  also record the result in BUILD_STATUS.md

Checks:
    lists        makefile, BSDmakefile, dp-ffi and oracle name the same C files
    rust         formatting, lints and unit tests of the Rust crates
    compile      every C file and the Rust library, for both values of DP_RUST
    link         server and client, for both; Rust exports what the C file did; the server
                 also with other memory systems (DP_ALLOC and DP_ALLOC_DIAG)
    equivalence  Rust against the original C functions, called side by side
    runtime      both servers and both clients run a generated map (rust/smoke)
    demos        the same demos, frame by frame, in both servers and both clients
                 (rust/difftest); downloads LibreQuake, 115 MB, the first time
    clean        a build from scratch, of tracked files only, gives the same objects
    bench        Rust against C; reported, never a failure

"compile" and "link" build in the working tree and reuse what is up to date.
"clean" then catches stale objects and files that were never added to git.
A check that can't run on this machine is reported as "not run", never as passed,
and makes the script fail. Linux only.
"""

import argparse
import datetime
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "rust"
OUT = ROOT / "build-obj" / "verify"
STATUS = ROOT / "BUILD_STATUS.md"
CONFIGS = ("disabled", "enabled")
# Other memory systems, with DP_RUST and other flags: that of one with everything else of the
# other, and one that finds out more about each block.
MIXED = {
    "disabled-rust": ("disabled", ("DP_ALLOC=rust",)),
    "enabled-c": ("enabled", ("DP_ALLOC=c",)),
    "enabled-diagnostic": ("enabled", ("DP_ALLOC_DIAG=1",)),
}
SERVER, CLIENT = "darkplaces-dedicated", "darkplaces-sdl"
TARGETS = ("sv-release", "sdl-release")
# Exported by the C file, deliberately absent from Rust, and used by nothing.
NOT_REPLACED = {
    "cap_ogg": {"mapping"},
    "cd_shared": {"music_playlist_active", "music_playlist_current", "music_playlist_index", "music_playlist_list",
                  "music_playlist_playing", "music_playlist_random", "music_playlist_sampleposition"},
    "cl_demo": {"CL_PlayDemo", "CL_PlayDemo_f", "CL_Record_f", "CL_TimeDemo_f"},
    "cl_ents_qw": {"EntityFrameQW_AllocDatabase", "EntityFrameQW_FreeDatabase"},
    "collision": {"Collision_BoundingBoxOfBrushTraceSegment", "Collision_CalcPlanesForTriangleBrushFloat",
                  "Collision_Cache_Init", "Collision_ClipTrace_Line_Sphere", "Collision_PointInsideBrushFloat",
                  "collision_mempool"},
    "csprogs": {"cl_reqfields", "cl_reqglobals"},
    "dpvsimpledecode": {"dpvsimpledecode_close", "dpvsimpledecode_error", "dpvsimpledecode_getaspectratio",
                        "dpvsimpledecode_getframerate", "dpvsimpledecode_getheight", "dpvsimpledecode_getwidth",
                        "dpvsimpledecode_video"},
    "image": {"fixtransparentpixels", "imageformats_dq", "imageformats_gfx", "imageformats_other", "imageformats_tenebrae",
              "imageformats_textures"},
    "mathlib": {"BoxPlaneCorners", "BoxPlaneCorners_Separate", "BoxPlaneCornerDistances",
                "BoxPlaneCornerDistances_Separate", "Math_RandomSeed_Reset", "Math_rand64", "Math_randomrangef",
                "Math_randomrangei", "R_ConcatRotations", "RadiusFromBounds", "RadiusFromBoundsAndOrigin",
                "RotatePointAroundVector", "VectorVectorsDouble"},
    "matrixlib": {"Matrix4x4_Blend", "Matrix4x4_CopyRotateOnly", "Matrix4x4_CopyTranslateOnly", "Matrix4x4_FromArrayDoubleGL", "Matrix4x4_SimpleUntransform", "Matrix4x4_ToArrayDoubleD3D", "Matrix4x4_ToArrayDoubleGL", "Matrix4x4_ToArrayFloatD3D", "Matrix4x4_ToOrigin3Quat4Float", "Matrix4x4_Transpose"},
    "model_shared": {"Mod_BuildVertexRemapTableFromElements", "Mod_CreateShaderPassFromQ3ShaderLayer",
                     "Mod_LookupQ3Shader", "Mod_ShadowMesh_AddVertex", "Mod_ShadowMesh_Alloc",
                     "Mod_ShadowMesh_CalcBBox", "Mod_VertexRangeFromElements"},
    "mdfour": {"mdfour_begin", "mdfour_update", "mdfour_result"},
    "meshqueue": {"mqt_array", "mqt_count", "mqt_total", "mqt_viewmaxdist", "mqt_viewplanedist", "trans_hash",
                  "trans_hashpointer", "trans_sortarraysize"},
    "palette": {"host_quakepal"},
    "portals": {"Portal_CheckBox", "Portal_CheckPolygon"},
    "protocol": {"protocolversioninfo"},
    "r_modules": {"rendermodule"},
    "r_stats": {"r_speeds_longestitem", "r_speeds_timestring", "r_stat_name", "r_timereport_current",
                "r_timereport_start", "r_timereport_temp", "speedstringcount"},
    "utf8lib": {"u8_mbstowcs", "u8_wcstombs", "utf8_lengths", "utf8_range"},
    "zone": {"mem_mutex", "sentinel_seed"},
    "world": {"World_ClearLink", "World_InsertLinkBefore", "World_RemoveLink"},
    "sv_ents": {"EntityFrame_AddFrame_Server", "EntityFrame_WriteFrame", "EntityState_DeltaBits",
                "EntityState_WriteExtendBits", "EntityState_WriteFields"},
    "sv_ents5": {"EntityState5_WriteUpdate"},
    "sv_move": {"c_no", "c_yes"},
}
SLOWER = 10  # percent


class Failed(Exception):
    pass


class NotRun(Exception):
    pass


def run(*command, cwd=ROOT, env=None):
    """Runs a command, returns its output, and raises Failed with the end of it."""
    done = subprocess.run([str(c) for c in command], cwd=cwd, env={**os.environ, **(env or {})},
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    if done.returncode:
        lines = done.stdout.splitlines()
        # A parallel make can print a lot after the message that matters.
        errors = [line for line in lines if re.search(r"error|undefined reference|\*\*\*", line, re.I)
                  and " -W" not in line]
        raise Failed("\n".join([f"$ {' '.join(map(str, command))}", *errors[:20], "...", *lines[-15:]]))
    return done.stdout


def make(config, *arguments, cwd=ROOT, targets=TARGETS):
    return run("make", f"-j{os.cpu_count()}", *targets, f"DP_RUST={config}", "STRIP=:",
               f"CC={os.environ.get('CC', 'cc')} -Werror", *arguments, cwd=cwd)


def migrated(variable="MIGRATED"):
    return re.search(rf"^{variable}=(.*)$", (ROOT / "makefile").read_text(), re.M)[1].split()


def migrated_for(executable):
    """The migrated files that an executable has: some are only for the client."""
    return migrated() + (migrated("MIGRATED_CLIENT") if executable == CLIENT else [])


def migrated_parts():
    """The names of the parts of C files that are migrated, with the files that have them."""
    return {part.replace("/", "_"): part.split("/")[0] for part in migrated("MIGRATED_PARTS")}


def objects(tree, executable):
    return tree / "build-obj" / "release" / executable


def check_lists():
    names, parts = set(migrated_for(CLIENT)), migrated_parts()
    bsd = lambda variable: {name.removesuffix(".o") for name in
                            re.search(rf"^{variable}=(.*)$", (ROOT / "BSDmakefile").read_text(), re.M)[1].split()}
    for variable in ("MIGRATED", "MIGRATED_CLIENT"):
        if different := bsd(f"OBJ_{variable}") ^ set(migrated(variable)):
            raise Failed(f"OBJ_{variable} in BSDmakefile differs from the makefile: {', '.join(sorted(different))}")
    features = re.search(r"^\[features\]\n(.*?)\n\n", (RUST / "crates/dp-ffi/Cargo.toml").read_text(), re.M | re.S)[1]
    oracle = (RUST / "oracle/build.rs").read_text()
    compared = re.findall(r'\(\s*"(\w+)\.c",\s*"(\w+)",\s*&\[', oracle)
    for place, found in {
        "dp-ffi features": set(re.findall(r"^(\w+) = ", features, re.M))
        - {"default", "oracle", "memory_diagnostics", "memory_asan"},
        "dp-ffi default features": set(re.findall(r'"(\w+)"', re.search(r"default = \[(.*?)\]", features, re.S)[1])),
        "oracle/build.rs": set(re.findall(r'\(\s*"(\w+)\.c",\s*&\[', oracle)) | {part for _, part in compared},
    }.items():
        if different := found ^ (names | set(parts)):
            raise Failed(f"{place} differs from MIGRATED in the makefile: {', '.join(sorted(different))}")
    listed = set(re.findall(r"\b(\w+)\.o\b", (ROOT / "makefile.inc").read_text().split("OBJ_MENU=")[0]))
    if listed & names:
        raise Failed(f"still in OBJ_COMMON or OBJ_SND_COMMON in makefile.inc: {', '.join(sorted(listed & names))}")
    for part, name in parts.items():
        if name in names or (name, part) not in compared:
            raise Failed(f"{part} isn't a part of {name}.c everywhere")
        if f"#ifndef DP_RUST_{part.upper()}\n" not in (ROOT / f"{name}.c").read_text():
            raise Failed(f"{name}.c doesn't leave {part} out")
    missing = [name for name in names if not (ROOT / f"{name}.c").exists()]
    if missing:
        raise Failed(f"no original C file for {', '.join(missing)}")
    files = len(set(parts.values()))
    return f"{len(names)} migrated files and parts of {files} file{'s' * (files != 1)}"


def check_rust():
    passed = 0
    for directory in (RUST, RUST / "oracle"):
        run("cargo", "fmt", "--check", cwd=directory)
        run("cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings", cwd=directory)
    # Each file can be selected alone.
    for name in [*migrated_for(CLIENT), *migrated_parts()]:
        run("cargo", "check", "--locked", "-p", "dp-ffi", "--no-default-features", "--features", name, cwd=RUST)
    out = run("cargo", "test", "--locked", cwd=RUST)
    # The memory system of diagnostic builds.
    run("cargo", "clippy", "--locked", "--all-targets", "--all-features", "--", "-D", "warnings", cwd=RUST)
    run("cargo", "clippy", "--locked", "--all-targets", "--features", "memory_diagnostics", "--", "-D", "warnings",
        cwd=RUST / "oracle")
    out += run("cargo", "test", "--locked", "-p", "dp-memory", "--features", "diagnostics", cwd=RUST)
    passed = sum(map(int, re.findall(r"(\d+) passed", out)))
    return f"no warnings, {passed} unit tests"


def check_compile():
    for config in CONFIGS:
        # The link command is replaced by one that does nothing.
        make(config, "DO_LD=:")
    count = sum(len(list(objects(ROOT, executable).glob("*.o"))) for executable in (SERVER, CLIENT))
    return f"{count} objects, no warnings, and the Rust library"


def check_link():
    whole = {}
    for name, (config, flags) in MIXED.items():
        make(config, *flags, targets=TARGETS[:1])
        binary = (ROOT / SERVER).read_bytes()
        found = b"zone.rs" in binary, b"Memory diagnostics: " in binary
        if found != ("DP_ALLOC=c" not in flags, "DP_ALLOC_DIAG=1" in flags):
            raise Failed(f"{SERVER}, DP_RUST={config} {' '.join(flags)}: the wrong memory system")
        (OUT / name).mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / SERVER, OUT / name / SERVER)
    for config in CONFIGS:
        out = make(config)
        if config == "disabled":
            whole = {name: symbols(objects(ROOT, CLIENT) / f"{name}.o") for name in migrated_parts().values()}
        (OUT / config).mkdir(parents=True, exist_ok=True)
        for executable in (SERVER, CLIENT):
            link = [line for line in out.splitlines() if f"-o ../../../{executable} " in line and "builddate.c" in line]
            if config == "enabled" or link:  # nothing to link when up to date
                words = {Path(word).name for word in link[-1].split()} if link else set()
                known = {f"{name}.o" for name in migrated_for(CLIENT)}
                expected = {f"{name}.o" for name in migrated_for(executable)} if config == "disabled" else set()
                if words & known != expected:
                    raise Failed(f"{executable}, DP_RUST={config}: the link command has the wrong objects")
                if ("libdp_ffi.a" in words) != (config == "enabled"):
                    raise Failed(f"{executable}, DP_RUST={config}: wrong use of the Rust library")
            shutil.copy2(ROOT / executable, OUT / config / executable)
    # A function that only one platform or build uses would go unnoticed otherwise.
    # The client's library has all of them, the server's leaves some out.
    exported = symbols(objects(ROOT, CLIENT) / "rust-target/release/libdp_ffi.a")
    for name in migrated_for(CLIENT):
        missing = symbols(objects(ROOT, CLIENT) / f"{name}.o") - exported - NOT_REPLACED.get(name, set())
        if missing:
            raise Failed(f"{name}.c exports {', '.join(sorted(missing))}, but the Rust library doesn't")
    for name, before in whole.items():
        if missing := before - symbols(objects(ROOT, CLIENT) / f"{name}.o") - exported - NOT_REPLACED.get(name, set()):
            raise Failed(f"{name}.c exports {', '.join(sorted(missing))}, but not without the parts that are replaced")
    return "server and client, both configurations; server also with other memory systems"


def symbols(path):
    out = subprocess.run(["nm", "-g", "--defined-only", str(path)], capture_output=True, text=True, check=True).stdout
    return set(re.findall(r"^[0-9a-f]+ [A-Z] (\S+)$", out, re.M))


def check_equivalence():
    test = ["cargo", "test", "--locked", "--release"]
    out = run(*test, "--", "--include-ignored", cwd=RUST / "oracle")
    # The memory system as in diagnostic builds.
    out += run(*test, "--features", "memory_diagnostics", "--test", "zone*", cwd=RUST / "oracle")
    return f"{sum(map(int, re.findall(r'(\d+) passed', out)))} differential tests"


def check_runtime():
    binaries = {executable: [OUT / config / executable for config in CONFIGS] for executable in (SERVER, CLIENT)}
    mixed = [OUT / name / SERVER for name in MIXED]
    if not all(path.exists() for paths in (*binaries.values(), mixed) for path in paths):
        raise NotRun("run the link check first")
    if not (shutil.which("fteqcc") or shutil.which("fteqcc64")):
        raise NotRun("needs fteqcc")
    diagnostic = (binaries[SERVER][0], mixed[2])
    servers = [binaries[SERVER], mixed[:2], diagnostic, ("--memory", "strict", *diagnostic),
               ("--memory", "guard", *diagnostic)]
    smoke = [sys.executable, RUST / "smoke/smoke.py"]
    display = shutil.which("xvfb-run")
    with tempfile.TemporaryDirectory(prefix="dp-smoke-data-") as tmp, ThreadPoolExecutor() as pool:
        # The same files for both, like on GitHub.
        data = Path(tmp) / "data"
        run(*smoke, "--write-data", data)
        smoke += ["--data", data]
        # One after the other, because all servers use the same ports.
        server = pool.submit(lambda: [run(*smoke, *paths) for paths in servers][0])
        client = display and pool.submit(run, display, "-a", "-s", "-screen 0 1024x768x24", *smoke, "--client",
                                         "--screenshots", OUT / "screenshots", *binaries[CLIENT])
    server = server.result().splitlines()[-1] + ", also with other memory systems and with strict and guarded memory"
    if not client:
        raise NotRun(f"server {server}, but the client needs xvfb-run")
    client = client.result().splitlines()[-1]
    return f"server {server}; client {client}"


def check_demos():
    binaries = {executable: [OUT / config / executable for config in CONFIGS] for executable in (SERVER, CLIENT)}
    if not all(path.exists() for paths in binaries.values() for path in paths):
        raise NotRun("run the link check first")
    for tool in ("fteqcc", "xvfb-run"):
        if not shutil.which(tool):
            raise NotRun(f"needs {tool}")
    out = run("xvfb-run", "-a", "-s", "-screen 0 640x480x24", sys.executable, RUST / "difftest/difftest.py",
              "--server", *binaries[SERVER], "--client", *binaries[CLIENT],
              "--librequake", ROOT / "build-obj/librequake", "--report", OUT / "demos.md")
    return out.splitlines()[-1]


def check_clean():
    with tempfile.TemporaryDirectory(prefix="dp-clean-") as tmp:
        tree = Path(tmp)
        files = run("git", "ls-files", "-z").split("\0")
        for name in filter(None, files):
            if (ROOT / name).is_file():
                (tree / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, tree / name)
        # Only the files that are partly replaced are compiled again for the second one.
        for config in CONFIGS:
            make(config, cwd=tree)
        compared, stale = 0, []
        for executable in (SERVER, CLIENT):
            for fresh in sorted(objects(tree, executable).glob("*.o")):
                used = objects(ROOT, executable) / fresh.name
                if used.exists():
                    compared += 1
                    if used.read_bytes() != fresh.read_bytes():
                        stale.append(f"{executable}/{fresh.name}")
        if stale:
            raise Failed(f"stale objects in build-obj: {', '.join(stale)}")
    return f"built from tracked files; {compared} objects compared, none stale"


def check_bench():
    out = run("cargo", "bench", "--locked", cwd=RUST / "oracle")
    lines = [line for line in out.splitlines() if re.search(r"C .* ns .*Rust .* ns", line)]
    (OUT / "bench.txt").parent.mkdir(parents=True, exist_ok=True)
    (OUT / "bench.txt").write_text("\n".join(lines) + "\n")
    slow = [re.sub(r"\s{2,}.*\s", " ", line) for line in lines if float(line.split()[-1].rstrip("%")) > SLOWER]
    return f"{len(lines)} benchmarks, " + (f"over {SLOWER}% slower: {', '.join(slow)}" if slow
                                            else f"none over {SLOWER}% slower")


CHECKS = {name.removeprefix("check_"): function for name, function in list(globals().items())
          if name.startswith("check_")}


def write_status(results):
    version = lambda *command: run(*command).splitlines()[0]
    table = [f"Last full local run: {datetime.date.today()}, {os.uname().machine} Linux, "
             f"{version(os.environ.get('CC', 'cc').split()[0], '--version')}, {version('rustc', '--version')}.", "",
             "| Check | Result | Detail |", "|---|---|---|"]
    table += [f"| {name} | {state} | {detail.splitlines()[0]} |" for name, state, detail in results]
    begin, end = "<!-- verify.py begin -->", "<!-- verify.py end -->"
    text = STATUS.read_text()
    head, rest = text.split(begin)
    STATUS.write_text(head + begin + "\n" + "\n".join(table) + "\n" + end + rest.split(end)[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--write-status", action="store_true")
    parser.add_argument("checks", nargs="*", metavar="check", help=", ".join(CHECKS))
    args = parser.parse_args()
    unknown = set(args.checks) - set(CHECKS)
    if unknown:
        parser.error(f"unknown check: {', '.join(unknown)}")
    if args.write_status and args.checks:
        parser.error("--write-status records a full run, so don't name checks")

    results = []
    for name in args.checks or CHECKS:
        start = time.monotonic()
        try:
            state, detail = "passed", CHECKS[name]()
        except Failed as error:
            state, detail = "FAILED", str(error)
        except NotRun as error:
            state, detail = "not run", str(error)
        print(f"{name:<12} {state:<8} {time.monotonic() - start:5.0f} s  {detail}", flush=True)
        results.append((name, state, detail))
        # Nothing after a failed build says anything about the current source.
        if state == "FAILED" and name in ("lists", "compile", "link"):
            break
    if args.write_status:
        write_status(results)
    if len(results) < len(args.checks or CHECKS) or any(state != "passed" for _, state, _ in results):
        sys.exit("\nNot verified. Don't commit this migration.")


if __name__ == "__main__":
    main()
