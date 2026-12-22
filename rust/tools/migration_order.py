#!/usr/bin/env python3
"""Rank the C files by how much engine they need around them.

    migration_order.py <analysis data directory>

Reads object_deps_sdl.csv, object_deps_dedicated.csv and files.csv, and writes
migration_order.csv next to them.

A symbol a file needs is a "service" when it is logging, allocation, string or
cvar and command plumbing. Those can be offered to Rust once, behind one small
interface. The others are what really ties a file to the rest of the engine.
"""

import csv
import re
import sys
from collections import defaultdict
from pathlib import Path

SERVICE = re.compile(
    r"Con_D?Printf?|Con_[A-Z]\w*Printf?|dpv?snprintf|dp__strl\w+|va|_?Mem_\w+|tempmempool|mem_bigendian"
    r"|Cvar_Register\w*|Cvar_SetValueQuick|Cvar_SetQuick|Cmd_AddCommand|Cmd_Arg[cv]|cvars_all|cmd_local"
    r"|developer\w*|Host_Error|Sys_Error|(Buff)?(Little|Big)\w+|Store(Little|Big)\w+|Sys_DirtyTime")


def rows(path):
    with path.open(newline="") as f:
        return list(csv.DictReader(f))


def main():
    data = Path(sys.argv[1])
    files = {Path(r["file"]).stem: r for r in rows(data / "files.csv") if r["file"].endswith(".c")}
    needs, users = defaultdict(set), defaultdict(set)
    for table in ("object_deps_sdl.csv", "object_deps_dedicated.csv"):
        for r in rows(data / table):
            needs[r["from"]] |= {(r["to"], name) for name in r["names"].split()}
            users[r["to"]].add(r["from"])

    out = []
    for name in sorted(set(needs) | set(users)):
        if name not in files:
            continue
        services = {s for _, s in needs[name] if SERVICE.fullmatch(s)}
        ties = {(to, s) for to, s in needs[name] if not SERVICE.fullmatch(s)}
        out.append({
            "file": f"{name}.c",
            "subsystem": files[name]["subsystem"],
            "code_lines": int(files[name]["code_lines"]),
            "engine_symbols": len(ties),
            "engine_files": len({to for to, _ in ties}),
            "service_symbols": len(services),
            "used_by_files": len(users[name]),
            "needs": " ".join(sorted({to for to, _ in ties})),
        })
    out.sort(key=lambda r: (r["engine_symbols"], r["service_symbols"], r["code_lines"], r["file"]))
    with (data / "migration_order.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, out[0], lineterminator="\n")
        writer.writeheader()
        writer.writerows(out)
    for limit in (0, 5, 20):
        chosen = [r for r in out if r["engine_symbols"] <= limit]
        print(f"at most {limit} engine symbols: {len(chosen)} files, "
              f"{sum(r['code_lines'] for r in chosen)} code lines")
    print(f"all: {len(out)} files, {sum(r['code_lines'] for r in out)} code lines")


if __name__ == "__main__":
    main()
