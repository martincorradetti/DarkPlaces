#!/usr/bin/env python3
"""Run a generated map in two builds of the dedicated server and compare them.

    smoke.py <reference darkplaces-dedicated> [<candidate darkplaces-dedicated>]

The map is a Quake 3 BSP made of brushes with random slanted planes, so loading
it exercises the polygon clipper, and the server program (smoke.qc) prints
hashes, trace results and a bouncing ball. The harness also logs in over the
network with an HMAC-MD4 signed rcon command and a wrongly signed one.

Needs Python 3 and fteqcc. No game data is used.
"""

import math
import random
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PASSWORD = b"smoke-password"
TIMEOUT = 60


# --- map ---------------------------------------------------------------------

def box_planes(lo, hi):
    planes = []
    for axis in range(3):
        for sign, dist in ((1, hi[axis]), (-1, -lo[axis])):
            normal = [0.0, 0.0, 0.0]
            normal[axis] = float(sign)
            planes.append((*normal, float(dist)))
    return planes


def random_brush(rng):
    """A box with some corners cut off by planes at arbitrary angles."""
    centre = [rng.uniform(-450, 450), rng.uniform(-450, 450), rng.uniform(-200, 200)]
    half = [rng.uniform(16, 90) for _ in range(3)]
    planes = box_planes([c - h for c, h in zip(centre, half)], [c + h for c, h in zip(centre, half)])
    for _ in range(rng.randrange(0, 7)):
        n = [rng.gauss(0, 1) for _ in range(3)]
        length = math.sqrt(sum(x * x for x in n))
        n = [x / length for x in n]
        reach = min(half) * rng.uniform(0.7, 1.3)
        planes.append((*n, sum(a * b for a, b in zip(n, centre)) + reach))
    return planes


def build_map():
    rng = random.Random(1996)
    size, wall, height = 640, 32, 320
    brushes = []
    for axis, extent in enumerate((size, size, height)):
        for sign in (-1, 1):
            lo, hi = [-size, -size, -height], [size, size, height]
            lo[axis], hi[axis] = sorted((sign * extent, sign * (extent - wall)))
            brushes.append(box_planes(lo, hi))
    brushes += [random_brush(rng) for _ in range(120)]

    planes, sides, brush_lump = b"", b"", b""
    nplanes = 0
    for brush in brushes:
        brush_lump += struct.pack("<3i", nplanes, len(brush), 0)
        for plane in brush:
            planes += struct.pack("<4f", *plane)
            sides += struct.pack("<2i", nplanes, 0)
            nplanes += 1

    lo, hi = (-size, -size, -height), (size, size, height)
    leaf_brushes = struct.pack(f"<{len(brushes)}i", *range(len(brushes)))
    leaf = struct.pack("<12i", 0, 0, *lo, *hi, 0, 0, 0, len(brushes))
    lumps = [
        b'{\n"classname" "worldspawn"\n}\n\0',
        struct.pack("<64s2i", b"textures/smoke/wall", 0, 1),  # CONTENTS_SOLID
        planes,
        struct.pack("<9i", 0, -1, -2, *lo, *hi),
        leaf + leaf,
        b"",
        leaf_brushes,
        struct.pack("<6f4i", *lo, *hi, 0, 0, 0, len(brushes)),
        brush_lump,
        sides,
        b"", b"", b"", b"", b"", b"", b"",
    ]
    offset = 8 + 8 * 18  # the engine's header struct always has room for 18 lumps
    header, body = struct.pack("<4si", b"IBSP", 46), b""
    for lump in lumps:
        header += struct.pack("<2i", offset + len(body), len(lump))
        body += lump + b"\0" * (-len(lump) % 4)
    return header.ljust(offset, b"\0") + body


# --- rcon --------------------------------------------------------------------

def md4(data):
    """Independent MD4, so that the engine isn't checked against itself."""
    mask = 0xFFFFFFFF
    rol = lambda x, s: ((x << s) | (x >> (32 - s))) & mask
    state = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476]
    data += b"\x80" + b"\0" * ((55 - len(data)) % 64) + struct.pack("<Q", 8 * len(data))
    rounds = (
        (lambda x, y, z: (x & y) | (~x & z), 0, range(16), (3, 7, 11, 19)),
        (lambda x, y, z: (x & y) | (x & z) | (y & z), 0x5A827999,
         [i + 4 * j for i in range(4) for j in range(4)], (3, 5, 9, 13)),
        (lambda x, y, z: x ^ y ^ z, 0x6ED9EBA1,
         [0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15], (3, 9, 11, 15)),
    )
    for start in range(0, len(data), 64):
        words = struct.unpack("<16I", data[start:start + 64])
        a, b, c, d = state
        for func, constant, order, shifts in rounds:
            for step, k in enumerate(order):
                a = rol((a + func(b, c, d) + words[k] + constant) & mask, shifts[step % 4])
                a, b, c, d = d, a, b, c
        state = [(x + y) & mask for x, y in zip(state, (a, b, c, d))]
    return struct.pack("<4I", *state)


def hmac_md4(key, message):
    key = (md4(key) if len(key) > 64 else key).ljust(64, b"\0")
    inner = md4(bytes(k ^ 0x36 for k in key) + message)
    return md4(bytes(k ^ 0x5C for k in key) + inner)


def rcon(port, password, command):
    signed = b"%d.000000 %s" % (time.time(), command)
    packet = b"\xff\xff\xff\xffsrcon HMAC-MD4 TIME " + hmac_md4(password, signed) + b" " + signed
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.sendto(packet, ("127.0.0.1", port))


# --- running the engine ------------------------------------------------------

def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def run(binary, gamedir):
    port = free_port()
    log = gamedir / "smoke.log"
    with log.open("wb") as out:
        server = subprocess.Popen(
            [str(Path(binary).resolve()), "-basedir", str(gamedir), "-userdir", str(gamedir / "user"),
             "-port", str(port), "+rcon_password", PASSWORD.decode(), "+developer", "1",
             "+host_maxwait", "0", "+map", "smoke"],
            stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, cwd=gamedir)

        def wait_for(marker, what):
            deadline = time.monotonic() + TIMEOUT
            while marker not in log.read_bytes():
                if server.poll() is not None:
                    raise SystemExit(f"{binary}: exited with {server.returncode} before {what}\n"
                                     + log.read_text(errors="replace")[-3000:])
                if time.monotonic() > deadline:
                    raise SystemExit(f"{binary}: timed out waiting for {what}\n"
                                     + log.read_text(errors="replace")[-3000:])
                time.sleep(0.05)

        try:
            wait_for(b"SMOKE done", "the map to finish")
            rcon(port, b"wrong-password", b"echo SMOKE-BADAUTH")
            rcon(port, PASSWORD, b"echo SMOKE-RCON; modellist")
            wait_for(b"SMOKE-RCON", "the signed rcon command")
            rcon(port, PASSWORD, b"quit")
            code = server.wait(TIMEOUT)
        finally:
            if server.poll() is None:
                server.kill()
                server.wait()
    text = log.read_text(errors="replace")
    if code != 0:
        raise SystemExit(f"{binary}: exit code {code}\n{text[-3000:]}")
    # The rejected command text may be logged, but its output never on a line of its own.
    if any(line.strip() == "SMOKE-BADAUTH" for line in text.splitlines()):
        raise SystemExit(f"{binary}: accepted an rcon command signed with the wrong password")
    return [line for line in text.splitlines()
            if line.startswith("SMOKE ") or "Collision_NewBrush" in line]


EXPECTED = [  # published test vectors, so that two equally wrong builds don't pass
    "SMOKE crc 10673 ",  # CRC-16/CCITT-FALSE of "123456789" is 0x29b1
    "SMOKE md4 a448017aaf21d8525fc10ae87aa6729d",
    "SMOKE md4 31d6cfe0d16ae931b73c59d7e0c089c0",
    "SMOKE md4 e33b4ddc9c38f2199c3e7b164fcc0536",
]


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    assert md4(b"abc").hex() == "a448017aaf21d8525fc10ae87aa6729d"
    fteqcc = shutil.which("fteqcc") or shutil.which("fteqcc64")
    if not fteqcc:
        raise SystemExit("fteqcc not found (Debian/Ubuntu: apt install fteqcc)")

    results = []
    with tempfile.TemporaryDirectory(prefix="dp-smoke-") as tmp:
        for index, binary in enumerate(sys.argv[1:]):
            root = Path(tmp) / str(index)
            game = root / "id1"
            (game / "maps").mkdir(parents=True)
            (game / "maps" / "smoke.bsp").write_bytes(build_map())
            (game / "quake.rc").write_text("stuffcmds\n")
            shutil.copy(HERE / "smoke.qc", root / "smoke.qc")
            (root / "progs.src").write_text("id1/progs.dat\nsmoke.qc\n")
            done = subprocess.run([fteqcc, "-srcfile", "progs.src"], cwd=root, capture_output=True, text=True)
            if done.returncode or not (game / "progs.dat").exists():
                raise SystemExit("fteqcc failed:\n" + done.stdout + done.stderr)
            lines = run(binary, root)
            for prefix in EXPECTED:
                if not any(line.startswith(prefix) for line in lines):
                    raise SystemExit(f"{binary}: no line starts with {prefix!r}")
            hits = sum(line.startswith("SMOKE trace 0 0 0.") for line in lines)
            print(f"{binary}: ok, {len(lines)} lines, {hits} traces hit a brush")
            results.append(lines)

    if len(results) == 2:
        # How many frames run before the server quits varies, so stop at "done".
        a, b = (lines[:lines.index("SMOKE done") + 1] for lines in results)
        if a != b:
            for x, y in zip(a, b):
                if x != y:
                    raise SystemExit(f"first difference:\n  reference: {x}\n  candidate: {y}")
            raise SystemExit(f"different line counts: {len(a)} and {len(b)}")
        print(f"identical: {len(a)} lines")


if __name__ == "__main__":
    main()
