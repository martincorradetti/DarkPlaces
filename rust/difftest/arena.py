"""The generated game for the demo tests: a map with a server program, arena.qc.

The map is a Quake 3 BSP with slopes, stairs, a curved hill, blocks with random
slanted sides, a pool, a lift and a rotating door. It needs no game data, and
reaches the same C files as a real map of that format would.
"""

import math
import random
import shutil
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "smoke"))
from smoke import box_planes, brush_face, pack_vertex, random_brush  # noqa: E402

SIZE, WALL, HEIGHT = 1024, 32, 480
SOLID, WATER = 1, 32  # contents flags
SHADERS = [(b"textures/arena/wall", SOLID), (b"textures/arena/curve", SOLID), (b"textures/arena/water", WATER)]


def ramp(lo, hi):
    """A box whose top slopes from its near bottom edge to its far top edge, along x."""
    run, rise = hi[0] - lo[0], hi[2] - lo[2]
    length = math.hypot(run, rise)
    normal = (-rise / length, 0.0, run / length)
    return box_planes(lo, hi) + [(*normal, normal[0] * lo[0] + normal[2] * lo[2])]


def world_brushes():
    solid = []
    for axis, (low, high) in enumerate(((-SIZE, SIZE), (-SIZE, SIZE), (-WALL, HEIGHT))):
        for side in (0, 1):
            lo, hi = [-SIZE, -SIZE, -WALL], [SIZE, SIZE, HEIGHT]
            lo[axis], hi[axis] = (low, low + WALL) if side == 0 else (high - WALL, high)
            solid.append(box_planes(lo, hi))
    solid += [box_planes((300 + 32 * i, -700, 0), (332 + 32 * i, -400, 12 * (i + 1))) for i in range(12)]
    solid += [ramp((-900, -300, 0), (-600, -50, 150)), box_planes((-600, -300, 0), (-420, -50, 150))]
    solid += [ramp((100, -250, 0), (250, 0, 130))]  # too steep to stand on
    rng = random.Random(1997)
    for _ in range(40):
        # On the floor, and out of the way of the hill, the lift and the start.
        while True:
            brush = random_brush(rng)
            x, y = rng.uniform(-900, 900), rng.uniform(-900, 900)
            if y > -650 and not (250 < x and 150 < y) and not (x < -250 and 250 < y):
                break
        cx, cy, cz = ((brush[a * 2][3] - brush[a * 2 + 1][3]) / 2 for a in range(3))
        move = (x - cx, y - cy, rng.uniform(10, 60) - cz)
        solid.append([(*n, d + sum(a * b for a, b in zip(n, move))) for *n, d in brush])
    # A pool on the floor, held by low walls that can be stepped over.
    water = [box_planes((-900, -900, 0), (-500, -500, 40))]
    solid += [box_planes((-500, -900, 0), (-488, -500, 16)), box_planes((-900, -500, 0), (-488, -488, 16))]
    return [(brush, 0) for brush in solid] + [(brush, 2) for brush in water]


def build_map():
    models = [
        world_brushes(),
        [(box_planes((-100, 300, 2), (60, 460, 14)), 0)],                      # lift
        [(box_planes((-120, -8, -50), (120, 8, 50)), 0)],                      # rotating door
        [(box_planes((-10, -10, -10), (10, 10, 10)) + [(0.6, 0.0, 0.8, 11.0)], 0)],  # balls and monsters
        [(box_planes((-4, -4, -4), (4, 4, 4)), 0)],                            # missiles
    ]
    planes, sides, brush_lump, vertices, triangles, faces, model_lump = [], [], [], [], [], [], []
    for index, brushes in enumerate(models):
        first_face, first_brush = len(faces), len(brush_lump)
        lo, hi = [9999.0] * 3, [-9999.0] * 3
        for brush, shader in brushes:
            brush_lump.append(struct.pack("<3i", len(sides), len(brush), shader))
            for number, plane in enumerate(brush):
                sides.append(struct.pack("<2i", len(planes), shader))
                planes.append(struct.pack("<4f", *plane))
                points = brush_face(brush, number)
                if len(points) < 3:
                    continue
                fan = [corner for i in range(2, len(points)) for corner in (0, i - 1, i)]
                faces.append(struct.pack("<12i14i", shader, -1, 1, len(vertices), len(points), len(triangles), len(fan),
                                         -1, 0, 0, 0, 0, *[0] * 14))
                vertices += [pack_vertex(point, plane[:3]) for point in points]
                triangles += fan
                for point in points:
                    lo = [min(a, b) for a, b in zip(lo, point)]
                    hi = [max(a, b) for a, b in zip(hi, point)]
        if index == 0:
            add_hill(vertices, faces)
        model_lump.append(struct.pack("<6f4i", *lo, *hi, first_face, len(faces) - first_face,
                                      first_brush, len(brush_lump) - first_brush))
    world_faces, _, world_brush_count = struct.unpack_from("<3i", model_lump[0], 28)
    bounds = (-SIZE, -SIZE, -WALL, SIZE, SIZE, HEIGHT)
    leaf = struct.pack("<12i", 0, 0, *bounds, 0, world_faces, 0, world_brush_count)
    lumps = [
        b'{\n"classname" "worldspawn"\n}\n\0',
        b"".join(struct.pack("<64s2i", name, 0, contents) for name, contents in SHADERS),
        b"".join(planes),
        struct.pack("<9i", 0, -1, -2, *bounds),
        leaf + leaf,
        struct.pack(f"<{world_faces}i", *range(world_faces)),
        struct.pack(f"<{world_brush_count}i", *range(world_brush_count)),
        b"".join(model_lump),
        b"".join(brush_lump),
        b"".join(sides),
        b"".join(vertices),
        struct.pack(f"<{len(triangles)}i", *triangles),
        b"", b"".join(faces), b"", b"", b"",
    ]
    offset = 8 + 8 * 18  # the engine's header struct always has room for 18 lumps
    header, body = struct.pack("<4si", b"IBSP", 46), b""
    for lump in lumps:
        header += struct.pack("<2i", offset + len(body), len(lump))
        body += lump + b"\0" * (-len(lump) % 4)
    return header.ljust(offset, b"\0") + body


def add_hill(vertices, faces):
    """A curved surface of 7x7 control points, low enough at the edges to walk onto."""
    size, x, y, step = 7, 300.0, 200.0, 100.0
    rng = random.Random(3)
    faces.append(struct.pack("<12i3i6f3i2i", 1, -1, 2, len(vertices), size * size, 0, 0, -1, 0, 0, 0, 0, 0, 0, 0,
                             x, y, 0.0, x + step * 6, y + step * 6, 200.0, 0, 0, 0, size, size))
    for row in range(size):
        for column in range(size):
            edge = min(row, column, size - 1 - row, size - 1 - column)
            height = 0.0 if edge == 0 else rng.uniform(20, 60) * edge
            vertices.append(pack_vertex([x + step * column, y + step * row, height], [0.0, 0.0, 1.0]))


def write_game(root):
    """Writes id1 with the map, its lights and the compiled server program."""
    fteqcc = shutil.which("fteqcc") or shutil.which("fteqcc64")
    if not fteqcc:
        raise SystemExit("fteqcc not found (Debian/Ubuntu: apt install fteqcc)")
    game = root / "id1"
    (game / "maps").mkdir(parents=True)
    (game / "maps" / "arena.bsp").write_bytes(build_map())
    # x y z radius red green blue style
    (game / "maps" / "arena.rtlights").write_text("0 -600 200 250 2 2 2 0\n600 400 300 300 2 1 0.4 0\n")
    (game / "quake.rc").write_text("stuffcmds\n")
    shutil.copy(HERE / "arena.qc", root / "arena.qc")
    (root / "progs.src").write_text("id1/progs.dat\narena.qc\n")
    done = subprocess.run([fteqcc, "-srcfile", "progs.src"], cwd=root, capture_output=True, text=True)
    if done.returncode or not (game / "progs.dat").exists():
        raise SystemExit("fteqcc failed:\n" + done.stdout + done.stderr)
