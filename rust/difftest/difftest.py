#!/usr/bin/env python3
"""Play the same demos in two builds of the engine and compare what happens.

    difftest.py --server REFERENCE CANDIDATE --client REFERENCE CANDIDATE [options]

Each demo is used in two ways:

    simulation  A dedicated server gets the player input that the demo holds. It
                runs physics, collision and QuakeC. Everything that QuakeC can
                see is compared after each frame, as is every collision trace and
                every message to the player.
    playback    A client plays the demo. Entities as displayed, the view, lights,
                particles and the client's own traces are compared.

Time advances by exactly 1/64 second per frame, so a run doesn't depend on the
speed of the machine and the comparison is bit for bit. Frame times and memory
are measured in separate runs that write no state. A difference in state or too
much memory is a failure. Frame times are only reported.

"arena" is a small generated game. "librequake" is a complete free game, see
--librequake. Your own game and demos work too, see README.md.

Clients need a display with OpenGL 3.2 or newer. Mesa's software renderer will do:

    xvfb-run -s "-screen 0 640x480x24" difftest.py ...
"""

import argparse
import csv
import gzip
import hashlib
import json
import os
import random
import re
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import arena  # noqa: E402
import statefile  # noqa: E402

DEMOS = HERE / "demos"
STEP = "0.015625"  # exact in binary, so that no rounding decides how often a frame runs
TIMEOUT = 300
FROM_CLIENT = 0x80000000
SLOWER = 10  # percent, for the summary only
# A candidate may use this much more memory at its peak.
MEMORY_PERCENT, MEMORY_BYTES = 2, 1 << 20

LIBREQUAKE = ("https://github.com/lavenderdotpet/LibreQuake/releases/download/v0.09-beta/full.zip",
              "623e463b35811216244f9ba15e0c45abc1765288650b5e3d36a899b35e4bcf3d")

SIMULATION, PLAYBACK = "simulation", "playback"


class Demo:
    """map: where it was recorded, None if it holds no player input.
    seed, seconds: how --record makes it, None if it came with the game."""

    def __init__(self, game, name, level=None, seed=None, seconds=None, cvars=()):
        self.game, self.name, self.level, self.seed, self.seconds, self.cvars = game, name, level, seed, seconds, cvars

    @property
    def modes(self):
        return (SIMULATION, PLAYBACK) if self.level else (PLAYBACK,)

    def __str__(self):
        return f"{self.game}/{self.name}"


# Realtime lights with shadows are off by default, but svbsp.c is only used for them.
LIGHTS = ("+r_shadow_realtime_world", "1", "+r_shadow_realtime_world_lightmaps", "1")
SUITE = [
    Demo("arena", "arena", "arena", 1, 20, LIGHTS),
    Demo("librequake", "lq_e0m1", "lq_e0m1", 2, 15),
    Demo("librequake", "lq_e1m2", "lq_e1m2", 3, 15),
    Demo("librequake", "lqdm1", "lqdm1", 4, 15),
    Demo("librequake", "demo2"),  # played by a person; demo3 has a protocol that DarkPlaces lacks
]


class Problem(Exception):
    pass


# --- running the engine ------------------------------------------------------

class Run:
    """One run of the engine and the files it left."""

    def __init__(self, folder, binary, game, arguments, state=False, times=False, files=()):
        self.folder = folder
        user = folder / "user" / "id1"
        user.mkdir(parents=True)
        for name, data in files:
            (user / name).write_bytes(data)
        self.state_path, self.times_path, log = folder / "state", folder / "times.csv", folder / "log.txt"
        command = [str(Path(binary).resolve()), "-basedir", str(game), "-userdir", str(folder / "user"),
                   "-difftest_clock", STEP, "+sys_ticrate", STEP, "+sv_public", "-1", "+rcon_password", ""]
        if state:
            command += ["-difftest_state", str(self.state_path)]
        if times:
            command += ["-difftest_times", str(self.times_path)]
        # One rendering thread per client: several run at once, and times vary less.
        environment = {**os.environ, "LP_NUM_THREADS": "1"}
        with log.open("wb") as out:
            engine = subprocess.Popen(command + arguments, stdin=subprocess.DEVNULL, stdout=out,
                                      stderr=subprocess.STDOUT, env=environment)
            deadline = time.monotonic() + TIMEOUT
            outcome = None
            while outcome is None:
                try:
                    outcome = f"exit code {engine.wait(1)}"
                except subprocess.TimeoutExpired:
                    # After an error a client doesn't exit, but shows its menu.
                    if b"Host_Error" in log.read_bytes():
                        outcome = "an error"
                    elif time.monotonic() > deadline:
                        outcome = f"not done after {TIMEOUT} seconds"
            if engine.returncode is None:
                engine.kill()
                engine.wait()
        self.log = log.read_text(errors="replace")
        if outcome != "exit code 0" or "Host_Error" in self.log:
            raise Problem(f"{binary}: {outcome}\n{self.log[-3000:]}")

    def state(self):
        return self.state_path.read_bytes()

    def recorded(self):
        """The demo that the server wrote."""
        found = [path for path in (self.folder / "user").rglob("recorded_*.dem")]
        if len(found) != 1:
            raise Problem(f"expected one recorded demo, found {found}\n{self.log[-3000:]}")
        return found[0].read_bytes()


CLIENT_ARGUMENTS = ["-nosound", "+vid_fullscreen", "0", "+vid_width", "160", "+vid_height", "120", "+vid_vsync", "0",
                    # The default size takes a software renderer 60 ms to clear in each frame.
                    "+r_shadow_shadowmapping_texturesize", "1024",
                    "+cl_maxfps", "0", "+cl_maxidlefps", "0", "+cl_startdemos", "0", "+con_notify", "0"]


def simulation_arguments(demo):
    return ["-port", "0", "-difftest_replay", "input.dem", "+maxplayers", "1", "+skill", "1", "+sv_cheats", "1",
            "+sv_autodemo_perclient", "1", "+sv_autodemo_perclient_nameformat", "recorded", "+map", demo.level]


def playback_arguments(demo):
    return [*CLIENT_ARGUMENTS, *demo.cvars, "-demo", "input.dem"]


# --- demo files --------------------------------------------------------------

def demo_messages(data):
    """Yields (from client, message) for each message in a demo."""
    position = data.index(b"\n") + 1
    while position < len(data):
        size, = struct.unpack_from("<I", data, position)
        position += 16
        from_client, size = bool(size & FROM_CLIENT), size & ~FROM_CLIENT
        yield from_client, data[position:position + size]
        position += size


def server_messages(data):
    """What the server sent, without the build date in its greeting."""
    return [re.sub(rb"\nServer: [^\n]* \(progs ", b"\nServer: (progs ", message)
            for from_client, message in demo_messages(data) if not from_client]


def input_script(demo):
    """Console commands that make the player run, turn, jump and shoot at random times."""
    rng = random.Random(demo.seed)
    # All weapons in Quake, and no death: in single player that starts the map again, and with it a new demo.
    lines = ["defer 0.5 god", "defer 1.0 \"impulse 9\""]
    held = {"forward": 0.8, "attack": 0.5, "left": 0.35, "right": 0.35, "back": 0.1, "moveleft": 0.2, "moveright": 0.2,
            "jump": 0.3, "lookup": 0.05, "lookdown": 0.05}
    moment = 0.5
    while moment < demo.seconds:
        for key, chance in held.items():
            lines.append(f"defer {moment:.3f} \"{'+' if rng.random() < chance else '-'}{key}\"")
        if rng.random() < 0.3:
            lines.append(f"defer {moment:.3f} \"impulse {rng.randint(2, 8)}\"")
        moment += rng.uniform(0.2, 0.9)
    lines.append(f"defer {demo.seconds} quit")
    return "\n".join(lines) + "\n"


def record(demo, client, game, folder):
    arguments = ["-difftest_recordinput", *CLIENT_ARGUMENTS, *demo.cvars, "+sv_cheats", "1", "+skill", "1",
                 "+sv_autodemo_perclient", "2", "+sv_autodemo_perclient_nameformat", "recorded", "+map", demo.level, "+exec", "input.cfg"]
    data = Run(folder, client, game, arguments, files=[("input.cfg", input_script(demo).encode())]).recorded()
    moves = sum(from_client for from_client, _ in demo_messages(data))
    if moves < demo.seconds * 32:
        raise Problem(f"{demo}: only {moves} messages from the player were recorded")
    # Without a date, so that recording again changes nothing in git.
    (DEMOS / f"{demo.name}.dem.gz").write_bytes(gzip.compress(data, 9, mtime=0))
    print(f"{demo}: recorded {moves} messages from the player, {len(data)} bytes")


def fingerprint(game):
    """Identifies what the generated game is made from. Its compiled program differs with the compiler version."""
    return hashlib.sha256((game / "id1/maps/arena.bsp").read_bytes() + (HERE / "arena.qc").read_bytes()).hexdigest()


# --- comparing ---------------------------------------------------------------

class Report:
    """The outcome for one demo in one mode."""

    def __init__(self, demo, mode):
        self.demo, self.mode = demo, mode
        self.failures = []
        self.coverage = ""
        self.details = []
        self.times = self.memory = None


def compare_state(report, make, binaries, options):
    """Compares one run of each build. A second reference run tells a real difference from an unsteady test."""
    with ThreadPoolExecutor(2) as pool:
        reference, candidate = pool.map(lambda pair: make(f"state-{pair[0]}", pair[1], state=True),
                                        zip(("reference", "candidate"), binaries))
    data = reference.state(), candidate.state()
    counts = statefile.summary(data[0])
    report.coverage = ", ".join(f"{count:,} {what}" for what, count in counts.items() if count)
    if not counts["traces"] or counts["server frames"] + counts["client frames"] < 100:
        report.failures.append(f"the demo hardly ran: {report.coverage or 'nothing'}")
    result = statefile.compare(*data, options.tolerance)
    if not result.identical or result.tolerated:
        report.details += statefile.describe(result)
    if not result.identical:
        again = make("state-again", binaries[0], state=True)
        if again.state() != data[0]:
            report.failures.append("two runs of the reference differ, so this demo can't be compared")
            report.details += ["", "reference against itself:"] + statefile.describe(statefile.compare(data[0], again.state()))
        else:
            report.failures.append(f"state differs in {result.different_frames} of {result.frames} frames"
                                   if not result.stopped else f"state differs: {result.stopped}")
    if report.mode == SIMULATION:
        messages = server_messages(reference.recorded()), server_messages(candidate.recorded())
        report.coverage += f", {len(messages[0]):,} messages to the player"
        if messages[0] != messages[1]:
            index = next((i for i, (x, y) in enumerate(zip(*messages)) if x != y), min(map(len, messages)))
            report.failures.append(f"messages to the player differ from number {index} of {len(messages[0])}")


def percentile(values, share):
    return sorted(values)[min(len(values) - 1, int(len(values) * share))]


def measure(report, make, binaries, repeat):
    """Frame times and memory. The builds take turns, so that a slow phase of the machine hits both."""
    runs = ([], [])
    for number in range(repeat):
        for index in ((0, 1), (1, 0))[number % 2]:
            run = make(f"times-{number}-{index}", binaries[index], times=True)
            with run.times_path.open() as file:
                runs[index].append(list(csv.DictReader(file)))
    figures, noise = [], []
    for tables in runs:
        frames = min(map(len, tables))
        # Of each frame the fastest try: other programs can only make it slower.
        fastest = [min(float(table[i]["microseconds"]) for table in tables) for i in range(frames)]
        totals = [sum(float(row["microseconds"]) for row in table) for table in tables]
        noise.append((max(totals) / min(totals) - 1) * 100)
        peak = lambda column: min(max(float(row[column]) for row in table) for table in tables)
        figures.append({"median": statistics.median(fastest), "95%": percentile(fastest, 0.95),
                        "99%": percentile(fastest, 0.99), "total": sum(fastest),
                        "pools": peak("pool_bytes"), "heap": peak("heap_bytes"), "resident": peak("resident_bytes")})
    report.times = [(name, *(figure[name] for figure in figures)) for name in ("median", "95%", "99%", "total")]
    report.memory = [(name, *(figure[name] for figure in figures)) for name in ("pools", "heap", "resident")
                     if figures[0][name]]
    report.noise = max(noise)
    # Resident memory also depends on the system, so it is only reported.
    # C counts too much for the pools (KNOWN_BUGS.md, 197), so the heap is what a larger program shows in.
    for name, reference, candidate in report.memory:
        if name != "resident" and candidate > reference * (1 + MEMORY_PERCENT / 100) + MEMORY_BYTES:
            report.failures.append(f"peak {name} memory grew from {reference / 1e6:.2f} to {candidate / 1e6:.2f} MB")


def change(reference, candidate):
    return f"{(candidate / reference - 1) * 100:+.1f}%"


def print_report(report):
    print(f"\n{report.demo}, {report.mode}: {'FAILED' if report.failures else 'identical'}")
    print(f"  covered: {report.coverage}")
    for failure in report.failures:
        print(f"  FAILED: {failure}")
    for line in report.details:
        print(f"    {line}")
    if report.times:
        print("  frame times: " + ", ".join(f"{name} {a / 1000:.3f} to {b / 1000:.3f} ms ({change(a, b)})"
                                            for name, a, b in report.times) + f"; runs vary by {report.noise:.0f}%")
        print("  peak memory: " + ", ".join(f"{name} {a / 1e6:.2f} to {b / 1e6:.2f} MB ({change(a, b)})"
                                            for name, a, b in report.memory))


def markdown(reports):
    lines = ["| Demo | Mode | State | Median frame, C | Rust | Change | Peak heap, C | Rust | Change |",
             "|---|---|---|---|---|---|---|---|---|"]
    for report in reports:
        cells = [str(report.demo), report.mode, "; ".join(report.failures) or "identical"]
        for table, name, scale, unit in ((report.times, "median", 1000, "ms"), (report.memory, "heap", 1e6, "MB")):
            row = next((row for row in table or [] if row[0] == name), None)
            cells += [f"{row[1] / scale:.3f} {unit}", f"{row[2] / scale:.3f} {unit}", change(*row[1:])] if row else ["", "", ""]
        lines.append("| " + " | ".join(cells) + " |")
    lines += [""] + [f"- {report.demo}, {report.mode}: {report.coverage}" for report in reports]
    return "\n".join(lines) + "\n"


# --- games -------------------------------------------------------------------

def fetch_librequake(target):
    """Downloads LibreQuake, unless it is there."""
    if (target / "id1/pak0.pak").exists():
        return
    url, digest = LIBREQUAKE
    target.mkdir(parents=True, exist_ok=True)
    archive = target / "full.zip"
    print(f"downloading {url}")
    with urllib.request.urlopen(url) as source, archive.open("wb") as out:
        shutil.copyfileobj(source, out)
    with archive.open("rb") as file:
        found = hashlib.file_digest(file, "sha256").hexdigest()
    if found != digest:
        archive.unlink()
        raise Problem(f"{url} has SHA-256 {found}, expected {digest}")
    # Renamed at the end, so that an interrupted run doesn't leave half a game.
    partial = target / "partial"
    shutil.rmtree(partial, ignore_errors=True)
    with zipfile.ZipFile(archive) as contents:
        for name in contents.namelist():
            # The music isn't used, and is a large part of the size.
            if name.startswith("full/id1/") and not name.endswith("/") and "/music/" not in name:
                path = partial / name.removeprefix("full/id1/")
                path.parent.mkdir(parents=True, exist_ok=True)
                with contents.open(name) as source, path.open("wb") as out:
                    shutil.copyfileobj(source, out)
    partial.rename(target / "id1")
    archive.unlink()


def input_demo(demo):
    """The demo as a file for the engine, or None if it is part of the game."""
    path = DEMOS / f"{demo.name}.dem.gz"
    return gzip.decompress(path.read_bytes()) if path.exists() else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--server", nargs=2, metavar=("REFERENCE", "CANDIDATE"), help="dedicated servers, for simulation")
    parser.add_argument("--client", nargs=2, metavar=("REFERENCE", "CANDIDATE"), help="clients, for playback")
    parser.add_argument("--librequake", type=Path, metavar="DIR", help="also use LibreQuake from here; downloaded if missing")
    parser.add_argument("--only", nargs="+", metavar="DEMO", help="only these demos, such as arena or lq_e0m1")
    parser.add_argument("--game", type=Path, metavar="DIR", help="use this game instead, a directory with id1 in it")
    parser.add_argument("--demo", type=Path, metavar="FILE", help="a demo for --game")
    parser.add_argument("--map", help="the map that --demo was recorded on, to also use its player input")
    parser.add_argument("--data", type=Path, metavar="DIR", help="use an arena game written earlier")
    parser.add_argument("--write-data", type=Path, metavar="DIR", help="only write the arena game, to a new directory")
    parser.add_argument("--record", metavar="CLIENT", help="only record the demos again, with this client")
    parser.add_argument("--repeat", type=int, default=2, metavar="N",
                        help="runs for the times of each build, 0 for none (default 2; three times as many for simulation)")
    parser.add_argument("--tolerance", action="append", default=[], metavar="FIELD=X",
                        help="accept differences up to X in this field, for an intended change")
    parser.add_argument("--report", type=Path, metavar="FILE", help="also write a table in Markdown")
    parser.add_argument("--keep", type=Path, metavar="DIR", help="keep all files of the runs in this new directory")
    options = parser.parse_args()
    options.tolerance = {name: float(limit) for name, limit in (entry.split("=") for entry in options.tolerance)}

    if options.write_data:
        arena.write_game(options.write_data)
        return
    if bool(options.game) != bool(options.demo):
        parser.error("--game and --demo go together")
    if not options.record and not options.server and not options.client:
        parser.error("give --server or --client, or both")

    suite = [demo for demo in SUITE if demo.game == "arena" or options.librequake]
    if options.game:
        suite = [Demo("own", options.demo.stem, options.map)]
    if options.only:
        unknown = set(options.only) - {demo.name for demo in suite}
        if unknown:
            parser.error(f"no demo called {', '.join(sorted(unknown))}; there are {', '.join(demo.name for demo in suite)}")
        suite = [demo for demo in suite if demo.name in options.only]

    with tempfile.TemporaryDirectory(prefix="dp-difftest-") as temporary:
        root = options.keep or Path(temporary)
        root.mkdir(parents=True, exist_ok=bool(not options.keep))
        games = {"own": options.game}
        if any(demo.game == "arena" for demo in suite):
            games["arena"] = options.data or root / "arena"
            if not options.data:
                arena.write_game(games["arena"])
        if any(demo.game == "librequake" for demo in suite):
            fetch_librequake(options.librequake)
            games["librequake"] = options.librequake
        info = DEMOS / "recorded.json"

        if options.record:
            wanted = [demo for demo in suite if demo.seed]
            DEMOS.mkdir(exist_ok=True)
            with ThreadPoolExecutor(2) as pool:
                list(pool.map(lambda demo: record(demo, options.record, games[demo.game], root / f"record-{demo.name}"), wanted))
            if "arena" in games:
                info.write_text(json.dumps({"arena": fingerprint(games["arena"])}, indent=1) + "\n")
            return
        if "arena" in games and json.loads(info.read_text())["arena"] != fingerprint(games["arena"]):
            raise Problem("the arena map or arena.qc changed since its demo was recorded, so run difftest.py --record")

        reports = []
        for demo in suite:
            data = options.demo.read_bytes() if options.demo else input_demo(demo)
            files = [("input.dem", data)] if data else []
            for mode in demo.modes:
                binaries = options.server if mode == SIMULATION else options.client
                if not binaries:
                    continue
                arguments = simulation_arguments(demo) if mode == SIMULATION else playback_arguments(demo)
                if not data:  # it is inside the game's archives
                    arguments[arguments.index("input.dem")] = f"{demo.name}.dem"
                report = Report(demo, mode)

                def make(name, binary, **what):
                    return Run(root / f"{demo.name}-{mode}-{name}", binary, games[demo.game], arguments, files=files, **what)

                try:
                    compare_state(report, make, binaries, options)
                    if options.repeat:
                        # A simulation takes well under a second, so its times need more tries and can have them.
                        measure(report, make, binaries, options.repeat * (3 if mode == SIMULATION else 1))
                except (Problem, statefile.BadFile) as error:
                    report.failures.append(str(error))
                if not options.keep:  # the state files are large
                    for folder in root.glob(f"{demo.name}-{mode}-*"):
                        shutil.rmtree(folder)
                print_report(report)
                sys.stdout.flush()
                reports.append(report)

    if options.report:
        options.report.write_text(markdown(reports))
    failed = [report for report in reports if report.failures]
    if failed:
        sys.exit("\n".join([f"\n{len(failed)} of {len(reports)} demo runs FAILED:"]
                           + [f"{report.demo}, {report.mode}: {failure}" for report in failed for failure in report.failures]))
    slow = [f"{report.demo} {report.mode} {change(*report.times[0][1:])}" for report in reports
            if report.times and report.times[0][2] > report.times[0][1] * (1 + SLOWER / 100)]
    counts = {mode: sum(report.mode == mode for report in reports) for mode in (SIMULATION, PLAYBACK)}
    print(f"\nidentical: {counts[SIMULATION]} simulations and {counts[PLAYBACK]} playbacks"
          + (f"; frames over {SLOWER}% slower: {', '.join(slow)}" if slow else ""))


if __name__ == "__main__":
    try:
        main()
    except Problem as error:
        sys.exit(f"difftest.py: {error}")
