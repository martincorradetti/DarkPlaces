#!/usr/bin/env python3
"""Run a generated map in two builds of the engine and compare what they do.

    smoke.py [options] <reference executable> [<candidate executable>]

The map is a Quake 3 BSP made of brushes with random slanted planes and one
curved surface, so loading it exercises the polygon clipper and the curve code.
Two lights with shadows exercise the shadow volume tree in the client, an
explosion and a reflecting surface the noise functions. Lightning strikes between some
places. The sky is where the ceiling would be, behind a graph of statistics. A worm with four bones
exercises the skeletal animation. Boards and sprites show each colour of a palette,
some in the colours of a player. There are sprites of each game. Others are turned in
all ways, and some are labels that are out of view. Archives in two formats have more pictures, for a
sprite, for text, and for a map of Half-Life that is drawn as an object. Boards that
one can see through have to be drawn in the right order. Then the client finds what
the lights reach a second time, through the portals between the rooms. At last it
joins the map again with each of the old protocols, and sees worms that differ from
what it was told when it joined.
The server program (smoke.qc) prints hashes, trace results and a bouncing ball.

By default the executables are dedicated servers. The harness then also logs in
over the network with an HMAC-MD4 signed rcon command and a wrongly signed one.
With --client they are SDL clients, which host the map, join it and render it.
The ball is left out of that comparison because its path depends on the frame
rate, and screenshots are compared instead, pixel for pixel. Then the client runs
twice more to play sounds: once it records them in a video, with that of a video which
it plays, and once SDL's disk driver mixes them in a thread and writes them to a file. Last, it joins a small QuakeWorld
server that is a part of this script, because the engine can't host one. Both
kinds load and save games, some of which are damaged or from other engines, and the files
have to be the same. The client also records a demo while its server records another one,
and plays both. A picture shows that the view turns as it did. The client needs a
display with OpenGL 3.2 or newer. Mesa's software renderer in Xvfb will do:

    xvfb-run -s "-screen 0 1024x768x24" smoke.py --client ...

Needs Python 3, and fteqcc unless --data is given. No game data is used.
"""

import argparse
import itertools
import math
import os
import random
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import threading
import time
from pathlib import Path
import zipfile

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


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def brush_face(planes, index):
    """The corners of one side of a brush: a large square, cut by the other sides."""
    *normal, dist = planes[index]
    up = [0.0, 0.0, 1.0] if abs(normal[2]) < 0.9 else [1.0, 0.0, 0.0]
    up = [u - dot(up, normal) * n for u, n in zip(up, normal)]
    length = math.sqrt(dot(up, up))
    up = [u / length for u in up]
    right = [up[1] * normal[2] - up[2] * normal[1],
             up[2] * normal[0] - up[0] * normal[2],
             up[0] * normal[1] - up[1] * normal[0]]
    points = [[n * dist + 4096 * (r * i + u * j) for n, r, u in zip(normal, right, up)]
              for i, j in ((-1, -1), (-1, 1), (1, 1), (1, -1))]
    for other, (*n, d) in enumerate(planes):
        if other == index:
            continue
        kept = []
        for a, b in zip(points, points[1:] + points[:1]):
            da, db = dot(a, n) - d, dot(b, n) - d
            if da <= 0:
                kept.append(a)
            if (da < 0) != (db < 0) and da != db:
                kept.append([x + (y - x) * da / (da - db) for x, y in zip(a, b)])
        points = kept
    return points


def pack_vertex(point, normal):
    # Shaded by direction, so that a wrong plane shows up in the screenshot.
    colour = [int(127.5 + 100 * n) for n in normal]
    return struct.pack("<3f2f2f3f4B", *point, point[0] / 64 + point[2] / 64, point[1] / 64, 0, 0, *normal, *colour, 255)


CEILING = 5, 5  # the brush and its side that show the sky


def build_surfaces(brushes):
    """The vertex, triangle and face lumps: every brush side, and a curved sheet. Also
    the space that each face takes."""
    vertices, triangles, faces, bounds = [], [], [], []
    for number, brush in enumerate(brushes):
        for index, plane in enumerate(brush):
            points = brush_face(brush, index)
            if len(points) < 3:
                continue
            fan = [corner for i in range(2, len(points)) for corner in (0, i - 1, i)]
            texture = 2 if (number, index) == CEILING else 0
            faces.append(struct.pack("<12i14i", texture, -1, 1, len(vertices), len(points), len(triangles), len(fan),
                                     -1, 0, 0, 0, 0, *[0] * 14))
            vertices += [pack_vertex(point, plane[:3]) for point in points]
            triangles += fan
            bounds.append(([min(axis) for axis in zip(*points)], [max(axis) for axis in zip(*points)]))
    size = 5
    lo, hi = (-500.0, -500.0, -260.0), (500.0, 500.0, 260.0)
    faces.append(struct.pack("<12i3i6f3i2i", 1, -1, 2, len(vertices), size * size, 0, 0,
                             -1, 0, 0, 0, 0, 0, 0, 0, *lo, *hi, 0, 0, 0, size, size))
    bounds.append((lo, hi))
    for row in range(size):
        for column in range(size):
            height = (-250.0, 250.0)[(row + column) % 2] * (1 + row) / size
            vertices.append(pack_vertex([-500.0 + 250 * column, -500.0 + 250 * row, height], [0.0, 0.0, 1.0]))
    return b"".join(vertices), struct.pack(f"<{len(triangles)}i", *triangles), b"".join(faces), bounds


CUTS = -400.0, 200.0  # between the rooms of the map, along both axes; the first is in sight of a light
CLOSED = 2, 0  # the room that doesn't count as part of the map, so that nothing is seen through it


def build_tree(first_plane):
    """Planes and nodes that divide the map into 3x3 rooms, and the column and row
    of each room."""
    planes = [(float(axis == 0), float(axis == 1), 0.0, dist) for axis in range(2) for dist in CUTS]
    nodes, rooms = [], []

    def divide(axis, child):
        """Cuts off the last third, and then the second one."""
        index = len(nodes)
        nodes.extend([None, None])
        nodes[index] = (first_plane + 2 * axis + 1, child(2), index + 1)
        nodes[index + 1] = (first_plane + 2 * axis, child(1), child(0))
        return index

    def room(column, row):
        rooms.append((column, row))
        return -len(rooms)

    divide(0, lambda column: divide(1, lambda row: room(column, row)))
    return planes, nodes, rooms


def build_map(flooded=False, lit=False):
    rng = random.Random(1996)
    size, wall, height = 640, 32, 320
    brushes = []
    for axis, extent in enumerate((size, size, height)):
        for sign in (-1, 1):
            lo, hi = [-size, -size, -height], [size, size, height]
            lo[axis], hi[axis] = sorted((sign * extent, sign * (extent - wall)))
            brushes.append(box_planes(lo, hi))
    brushes += [random_brush(rng) for _ in range(120)]
    if flooded:  # full of water, so that sounds are muffled
        brushes = brushes[:6] + [box_planes((-size, -size, -height), (size, size, height))]

    planes, sides, brush_lump = b"", b"", b""
    nplanes = 0
    for index, brush in enumerate(brushes):
        brush_lump += struct.pack("<3i", nplanes, len(brush), 3 if index == 6 and flooded else 0)
        for plane in brush:
            planes += struct.pack("<4f", *plane)
            sides += struct.pack("<2i", nplanes, 0)
            nplanes += 1

    lo, hi = (-size, -size, -height), (size, size, height)
    leaf_brushes = struct.pack(f"<{len(brushes)}i", *range(len(brushes)))
    vertices, triangles, faces, bounds = build_surfaces(brushes)
    nfaces = len(bounds)
    cuts, nodes, rooms = build_tree(nplanes)
    planes += b"".join(struct.pack("<4f", *plane) for plane in cuts)
    edges = -size, *CUTS, size
    leafs, leaf_faces = b"", []
    for column, row in rooms:
        # What is in the closed room is only drawn because its neighbour has it too.
        last = 2 if (column + 1, row) == CLOSED else column
        room_lo, room_hi = (edges[column], edges[row]), (edges[last + 1], edges[row + 1])
        inside = [face for face, (face_lo, face_hi) in enumerate(bounds)
                  if all(face_lo[i] <= room_hi[i] and face_hi[i] >= room_lo[i] for i in range(2))]
        leafs += struct.pack("<12i", -1 if (column, row) == CLOSED else 0, 0, *lo, *hi,
                             len(leaf_faces), len(inside), 0, len(brushes))
        leaf_faces += inside
    # A grid with a sample of light for each 64x64x128 units.
    light = rng.randbytes(21 * 21 * 5 * 8) if lit else b""
    lumps = [
        # Entities with all kinds of fields. Not all of them have a function that makes them.
        (b"""{
"classname" "worldspawn"
"message" "The \\Flooded\\nHall" // and a comment
"_tool" "ignored"
"nowhere" "ignored, too"
}
{
"classname" "smoke_thing"
"angle" "90.5"
"origin " "10 -20.25 1e2"
"message" "back\\slash"
"enemy" "1"
"think" "StartFrame"
}
{
"classname" "info_nothing"
"origin" "1 2 3"
}
{
"classname" "smoke_gone"
}
{
}
\0""" if flooded else b'{\n"classname" "worldspawn"\n}\n\0'),
        struct.pack("<64s2i", b"textures/smoke/wall", 0, 1)  # CONTENTS_SOLID
        + struct.pack("<64s2i", b"textures/smoke/curve", 0, 1)
        + struct.pack("<64s2i", b"textures/smoke/sky", 0, 1)
        + (struct.pack("<64s2i", b"textures/smoke/water", 0, 32) if flooded else b""),  # CONTENTS_WATER
        planes,
        b"".join(struct.pack("<9i", *node, *lo, *hi) for node in nodes),
        leafs,
        struct.pack(f"<{len(leaf_faces)}i", *leaf_faces),
        leaf_brushes,
        struct.pack("<6f4i", *lo, *hi, 0, nfaces, 0, len(brushes)),
        brush_lump,
        sides,
        vertices, triangles, b"", faces, b"", light, b"",
    ]
    offset = 8 + 8 * 18  # the engine's header struct always has room for 18 lumps
    header, body = struct.pack("<4si", b"IBSP", 46), b""
    for lump in lumps:
        header += struct.pack("<2i", offset + len(body), len(lump))
        body += lump + b"\0" * (-len(lump) % 4)
    return header.ljust(offset, b"\0") + body


# --- model -------------------------------------------------------------------

BONES, BONE_LENGTH = 4, 40.0


def quaternion(axis, angle):
    half = math.radians(angle) / 2
    return [math.sin(half) * x for x in axis] + [math.cos(half)]


def build_model():
    """An Inter-Quake Model of a worm along the x axis: a tube with a bone in each
    fourth of it, and one frame for each of three poses."""
    sides, rings, radius = 8, 17, 14.0
    positions, texcoords, normals, tangents, indexes, weights = (b"" for _ in range(6))
    for ring in range(rings):
        along = ring / (rings - 1) * BONES
        bone = min(int(along), BONES - 1)
        # Next to a joint, vertices follow the two bones there, and the first bone too.
        part = along - bone
        if bone > 0 and part < 0.5:
            follow, share = (bone, bone - 1, 0, 0), (140, 85, 30, 0)
        else:
            follow, share = (bone, 0, 0, 0), (255, 0, 0, 0)
        for side in range(sides):
            angle = 2 * math.pi * side / (sides - 1)
            y, z = math.cos(angle), math.sin(angle)
            positions += struct.pack("<3f", along * BONE_LENGTH, radius * y, radius * z)
            texcoords += struct.pack("<2f", along / 2, side / (sides - 1))
            normals += struct.pack("<3f", 0, y, z)
            tangents += struct.pack("<4f", 1, 0, 0, 1)
            indexes += bytes(follow)
            weights += bytes(share)
    triangles = []
    for ring in range(rings - 1):
        for side in range(sides - 1):
            a = ring * sides + side
            triangles += [a, a + 1, a + sides, a + 1, a + sides + 1, a + sides]

    text = b"\0body\0worm\0bone\0pose\0"
    names = {name: text.index(b"\0" + name + b"\0") + 1 for name in (b"body", b"worm", b"bone", b"pose")}
    joints, poses, frames, anims = (b"" for _ in range(4))
    # Seven channels for each bone, position and rotation, packed into 16 bits each.
    low = [-50.0] * 3 + [-1.0] * 4
    step = [-2 * x / 65535 for x in low]
    for bone in range(BONES):
        origin = (BONE_LENGTH if bone else 0.0, 0.0, 0.0)
        joints += struct.pack("<Ii3f4f3f", names[b"bone"], bone - 1, *origin, 0, 0, 0, 1, 1, 1, 1)
        poses += struct.pack("<iI10f10f", bone - 1, 0x7f, *low, 1, 1, 1, *step, 0, 0, 0)
    turns = ((0, 0, 1), 0), ((0, 0, 1), 35), ((0.6, 0.8, 0), -50)
    for frame, turn in enumerate(turns):
        anims += struct.pack("<3IfI", names[b"pose"], frame, 1, 10, 1)
        for bone in range(BONES):
            channels = [BONE_LENGTH if bone else 0.0, 0.0, 0.0] + quaternion(*turn)
            frames += struct.pack("<7H", *(round((x - a) / b) for x, a, b in zip(channels, low, step)))

    header_size, count = 16 + 27 * 4, rings * sides
    body = b""

    def add(data):
        nonlocal body
        offset = header_size + len(body)
        body += data + b"\0" * (-len(data) % 4)
        return offset

    arrays = b"".join(
        struct.pack("<5I", kind, 0, form, size, add(data)) for kind, form, size, data in (
            (0, 7, 3, positions), (1, 7, 2, texcoords), (2, 7, 3, normals), (3, 7, 4, tangents),
            (4, 1, 4, indexes), (5, 1, 4, weights)))  # 7 is IQM_FLOAT and 1 is IQM_UBYTE
    fields = [
        len(text), add(text),
        1, add(struct.pack("<6I", names[b"body"], names[b"worm"], 0, count, 0, len(triangles) // 3)),
        6, count, add(arrays),
        len(triangles) // 3, add(struct.pack(f"<{len(triangles)}I", *triangles)), 0,
        BONES, add(joints), BONES, add(poses), len(turns), add(anims),
        len(turns), 7 * BONES, add(frames), 0,
        0, 0, 0, 0,
    ]
    return struct.pack("<16s3I24I", b"INTERQUAKEMODEL\0", 2, header_size + len(body), 0, *fields) + body


# --- images ------------------------------------------------------------------

EACH_COLOUR = bytes(range(256))  # an image of 16x16 pixels


def build_board():
    """A Quake model of a square that stands across the view of the client. Its skin has
    each of the 256 colours once: some glow, and some take the colours of a player."""
    header = struct.pack("<4si3f3ff3f8if", b"IDPO", 6, 0.1, 0.1, 0.1, -12.75, -12.75, -12.75, 30, 0, 0, 0,
                         1, 16, 16, 4, 4, 1, 0, 0, 1)
    corners = (0, 255, 255), (255, 0, 255), (255, 0, 0), (0, 255, 0)
    places = b"".join(struct.pack("<3i", 0, s, t) for s, t in ((0, 0), (16, 0), (16, 16), (0, 16)))
    # Visible from both sides.
    triangles = b"".join(struct.pack("<4i", 1, *corner) for corner in ((0, 1, 2), (0, 2, 3), (2, 1, 0), (3, 2, 0)))
    frame = struct.pack("<i4B4B16s", 0, 0, 0, 0, 0, 255, 255, 255, 0, b"board")
    frame += b"".join(struct.pack("<4B", *corner, 0) for corner in corners)
    return header + struct.pack("<i", 0) + EACH_COLOUR + places + triangles + frame


def build_sprite():
    """A Quake sprite that faces the viewer, with all colours."""
    return struct.pack("<4s2if3ifi5i", b"IDSP", 1, 2, 12, 16, 16, 1, 0, 0, 0, -8, 8, 16, 16) + EACH_COLOUR


def build_turned_sprite(kind):
    """The same, but above its place, and turned in the way with this number."""
    return struct.pack("<4s2if3ifi5i", b"IDSP", 1, kind, 24, 16, 16, 1, 0, 0, 0, -6, 20, 16, 16) + EACH_COLOUR


def build_half_life_sprite(mode):
    """A sprite of Half-Life, with its own palette. The mode is 1 if it shines, 2 if some colours are more
    visible than others, and 3 if one is invisible."""
    colours = random.Random(mode).randbytes(768)
    return (struct.pack("<4s3if3ifiH", b"IDSP", 2, 2, mode, 24, 32, 32, 1, 0, 0, 256) + colours
            + struct.pack("<5i", 0, -8, 8, 32, 32) + 4 * EACH_COLOUR)


def build_animated_sprite():
    """A sprite with 32 bits for each pixel: first two pictures in turn, then a larger one."""
    rng = random.Random(32)
    pictures = [struct.pack("<4i", -size // 2, size // 2, size, size) + rng.randbytes(4 * size * size) for size in (8, 8, 16)]
    return (struct.pack("<4s2if3ifi", b"IDSP", 32, 2, 12, 16, 16, 2, 0, 0)
            + struct.pack("<2i2f", 1, 2, 0.5, 0.25) + pictures[0] + pictures[1] + struct.pack("<i", 0) + pictures[2])


def build_quake2_sprite():
    """A sprite with the names of two pictures. The first one doesn't exist."""
    return struct.pack("<4s2i", b"IDS2", 2, 2) + b"".join(
        struct.pack("<4i64s", size, size, size // 2, size // 2, name)
        for size, name in ((8, b"sprites/missing.pcx"), (16, b"textures/smoke/sprite.spr_0.pcx")))


def build_wal():
    """A Quake 2 texture with all colours, which replaces the picture of a sprite."""
    return struct.pack("<32s6I32s3I", b"smoke", 16, 16, 100, 0, 0, 0, b"", 0, 0, 0) + EACH_COLOUR


def write_skies(game):
    """Two boxes with an image for each side. Their files are named in different ways."""
    rng = random.Random(6)
    skies = {"gfx/env/dusk_%s": ("rt", "lf", "bk", "ft", "up", "dn"), "dawn_%s": ("px", "nx", "py", "ny", "pz", "nz")}
    (game / "gfx" / "env").mkdir()
    for name, sides in skies.items():
        for side in sides:
            header = struct.pack("<3B9x2H2B", 0, 0, 2, 16, 16, 24, 0)
            (game / (name % side + ".tga")).write_bytes(header + rng.randbytes(16 * 16 * 3))


def build_wad(version, entries):
    """An archive of images, with the names in capitals."""
    data, table = b"", b""
    for name, content in entries.items():
        table += struct.pack("<3i4x16s", 12 + len(data), len(content), len(content), name.upper().encode())
        data += content
    return struct.pack("<4s2i", version, len(entries), 12 + len(data)) + data + table


def build_texture(name, seed):
    """A texture of Half-Life: 16x16 pixels, three smaller sizes, and its own palette."""
    rng = random.Random(seed)
    sizes = 256, 64, 16, 4
    offsets = [40 + sum(sizes[:i]) for i in range(4)]
    pixels = bytes(rng.choice((rng.randrange(256), 255)) for _ in range(sum(sizes)))
    return struct.pack("<16s6I", name.encode(), 16, 16, *offsets) + pixels + b"\0\1" + rng.randbytes(768)


def build_half_life_map():
    """Three squares side by side, as a map of Half-Life. One texture is in the map, the
    others are in the archive that the map names."""
    textures = build_texture("inside", 1), *(
        struct.pack("<16s6I", name, 16, 16, 0, 0, 0, 0) for name in (b"other", b"{fence"))
    offsets = [4 + 4 * len(textures) + sum(map(len, textures[:i])) for i in range(len(textures))]
    vertices, edges, surfedges, texinfos, faces = b"", struct.pack("<2H", 0, 0), b"", b"", b""
    for index in range(len(textures)):
        left = -36.0 + 24 * index
        square = (left, 12.0), (left + 24, 12.0), (left + 24, -12.0), (left, -12.0)
        vertices += b"".join(struct.pack("<3f", 0, *corner) for corner in square)
        texinfos += struct.pack("<8f2i", 0, 2 / 3, 0, 0, 0, 0, -2 / 3, 0, index, 0)
        # Visible from both sides.
        for order in ((0, 1, 2, 3), (3, 2, 1, 0)):
            first = len(edges) // 4
            faces += struct.pack("<2HiHH4Bi", 0, 0, len(surfedges) // 4, 4, index, 0, 255, 255, 255, 0)
            for a, b in zip(order, order[1:] + order[:1]):
                edges += struct.pack("<2H", 4 * index + a, 4 * index + b)
            surfedges += struct.pack("<4i", *range(first, first + 4))
    count = len(faces) // 20
    box = -40, -40, -40, 40, 40, 40
    lumps = [
        b'{\n"classname" "worldspawn"\n"wad" "\\half-life\\valve\\nothing.wad;\\valve\\smoke.wad"\n}\n\0',
        struct.pack("<4fi", 1, 0, 0, -50, 0),
        struct.pack(f"<{1 + len(offsets)}i", len(offsets), *offsets) + b"".join(textures),
        vertices, b"",
        struct.pack("<i2h6h2H", 0, -2, -1, *box, 0, count),  # everything is in the second leaf
        texinfos, faces, bytes(range(100, 250)) * 2,
        struct.pack("<i2h", 0, -1, -2),
        struct.pack("<2i6h2H4B", -2, -1, *box, 0, 0, 0, 0, 0, 0) + struct.pack("<2i6h2H4B", -1, -1, *box, 0, count, 0, 0, 0, 0),
        struct.pack(f"<{count}H", *range(count)),
        edges, surfedges,
        struct.pack("<9f7i", *box, 0, 0, 0, 0, 0, 0, 0, 1, 0, count),
    ]
    header, body = struct.pack("<i", 30), b""
    for lump in lumps:
        header += struct.pack("<2i", 4 + 8 * 15 + len(body), len(lump))
        body += lump + b"\0" * (-len(lump) % 4)
    return header + body


def write_images(game):
    """Palettes, and things that are drawn with them."""
    rng = random.Random(256)
    (game / "gfx").mkdir()
    (game / "gfx" / "palette.lmp").write_bytes(rng.randbytes(768))
    (game / "gfx" / "colormap.lmp").write_bytes(bytes(64 * 256) + bytes([32]))  # the last 32 colours glow
    (game / "gfx" / "colormap_palette.lmp").write_bytes(rng.randbytes(4 * 48))
    (game / "pics").mkdir()
    (game / "pics" / "colormap.pcx").write_bytes(rng.randbytes(1000))
    (game / "progs" / "board.mdl").write_bytes(build_board())
    (game / "progs" / "sprite.spr").write_bytes(build_sprite())
    for mode in 1, 2, 3:
        (game / "progs" / f"mode{mode}.spr").write_bytes(build_half_life_sprite(mode))
    for kind in range(9):  # the last one doesn't exist
        (game / "progs" / f"turned{kind}.spr").write_bytes(build_turned_sprite(kind))
    (game / "progs" / "animated.spr").write_bytes(build_animated_sprite())
    (game / "progs" / "quake2.sp2").write_bytes(build_quake2_sprite())
    (game / "textures" / "smoke").mkdir(parents=True)
    (game / "textures" / "smoke" / "sprite.spr").write_bytes(build_sprite())
    (game / "textures" / "smoke" / "sprite.spr_0.wal").write_bytes(build_wal())
    # The characters for text, and a picture that replaces the one of a sprite.
    (game / "gfx" / "picture.spr").write_bytes(build_sprite())
    (game / "gfx.wad").write_bytes(build_wad(b"WAD2", {
        "conchars": rng.randbytes(128 * 128),
        "picture.spr_0": struct.pack("<2i", 16, 16) + EACH_COLOUR[::-1],
    }))
    (game / "maps" / "squares.bsp").write_bytes(build_half_life_map())
    (game / "smoke.wad").write_bytes(build_wad(b"WAD3", {
        "other": build_texture("other", 2), "{fence": build_texture("{fence", 3)}))


def build_tga(kind, bits, origin, pixels, width=24, height=20):
    """A TGA file. The kinds are 1 for a palette, 2 for colours and 3 for grey, and 8 more if
    groups of pixels are packed. The pixels are bytes in the order of the file."""
    size = bits // 8
    palette = b"".join(struct.pack("<4B", i, 255 - i, i // 2, 255 * (i > 99)) for i in range(256)) if kind % 8 == 1 else b""
    header = struct.pack("<3B2HB4H2B", 7, bool(palette), kind, 0, 256 * bool(palette), 32 * bool(palette), 0, 0, width, height,
                         bits, origin << 4 | 8 * (bits == 32))
    if kind > 8:
        packed = b""
        for start in range(0, width * height, 8):  # eight pixels, and then the next eight as one that is repeated
            group = pixels[start * size:(start + 8) * size]
            packed += bytes([7]) + group if start % 16 == 0 else bytes([0x87]) + group[:size]
        pixels = packed
    return header + b"comment" + palette + pixels


def write_transparent_images(folder):
    """Images of all kinds that the engine reads itself, with holes in most of them."""
    rng = random.Random(24)
    folder.mkdir()
    count = 24 * 20
    colours = rng.randbytes(4 * count)
    holes = b"".join(colours[4 * i:4 * i + 3] + bytes([255 * (rng.random() < 0.2)]) for i in range(count))
    for origin, name in enumerate(("lower", "turned1", "upper", "turned3")):  # the engine can't read the turned ones
        (folder / f"{name}.tga").write_bytes(build_tga(2, 32, origin, holes))
    for name, kind, bits, pixels in (("packed", 10, 32, holes), ("palette", 1, 8, colours[:count]), ("palettepacked", 9, 8, colours[:count]),
                                     ("solid", 2, 24, colours[:3 * count]), ("solidpacked", 10, 24, colours[:3 * count]),
                                     ("grey", 3, 8, colours[:count]), ("greypacked", 11, 8, colours[:count])):
        (folder / f"{name}.tga").write_bytes(build_tga(kind, bits, 0, pixels))
    # The last colour of a palette is a hole.
    pixels = bytes(rng.choice((3, 100, 191, 255, 255)) for _ in range(count))
    (folder / "status.lmp").write_bytes(struct.pack("<2i", 24, 20) + pixels)
    header = struct.pack("<4B6H48x2BH", 10, 5, 1, 8, 0, 0, 23, 19, 24, 20, 0, 1, 24).ljust(128, b"\0")
    packed = b"".join(bytes([0xc1, pixel]) if pixel > 191 else bytes([pixel]) for pixel in pixels)
    (folder / "picture.pcx").write_bytes(header + packed + b"\x0c" + rng.randbytes(768))
    (folder / "zero.tga").write_bytes(b"")  # not an image


# --- sounds ------------------------------------------------------------------

def build_wave(rng, rate, channels, bits, frames, loop=None, kind=1):
    """A WAV file of a falling tone with some noise. It starts and ends with samples that
    aren't zero. The loop is where it starts and how long it is."""
    data = b""
    for i in range(frames):
        for channel in range(channels):
            sample = 0.5 * math.sin(700 * (1 + channel) * math.log(1 + 0.3 * i / rate)) + rng.uniform(-0.1, 0.1)
            sample = sample if abs(sample) > 0.1 else 0.1
            data += struct.pack("<B", int(128 + 127 * sample)) if bits == 8 else \
                struct.pack("<i", int(sample * 2147483000))[4 - bits // 8:]
    chunk = lambda name, contents: name + struct.pack("<I", len(contents)) + contents + b"\0" * (len(contents) % 2)
    chunks = chunk(b"fmt ", struct.pack("<2H2I2H", kind, channels, rate, 0, 0, bits))
    if loop:
        chunks += chunk(b"cue ", bytes(24) + struct.pack("<I", loop[0]))
        chunks += chunk(b"LIST", bytes(16) + struct.pack("<I", loop[1]) + b"mark")
    return chunk(b"RIFF", b"WAVE" + chunks + chunk(b"data", data))


def build_module():
    """A music module for ProTracker, with one pattern and two repeated instruments."""
    waves = [bytes(int(100 * math.sin(math.tau * i / 32)) & 255 for i in range(64)),
             bytes(4 * (i % 32) & 127 for i in range(64))]
    data = b"tune".ljust(20, b"\0")
    for i in range(31):
        length = len(waves[i]) // 2 if i < len(waves) else 0
        data += struct.pack(">22sH2B2H", b"", length, 0, 48 if length else 0, 0, max(length, 1))
    data += bytes([1, 127]) + bytes(128) + b"M.K."
    periods = 428, 339, 285, 214
    for row in range(64):
        for channel in range(4):
            sounding = row % (channel + 1) == 0
            period = periods[(row + channel) % 4] if sounding else 0
            # The first note makes it faster.
            effect = 0xF03 if row == channel == 0 else 0
            data += struct.pack(">2H", period, (1 + channel % 2) * sounding << 12 | effect)
    return data + b"".join(waves)


def build_sounds():
    rng = random.Random(11025)
    whole = build_wave(rng, 22050, 1, 16, 9000)
    return {
        "low": build_wave(rng, 11025, 1, 8, 6001),
        "stereo": build_wave(rng, 44100, 2, 16, 40000),
        "loop": build_wave(rng, 22050, 1, 16, 5000, loop=(1500, 2500)),
        "wide": build_wave(rng, 48000, 1, 24, 9000),  # becomes noise, because of a bug
        "badloop": build_wave(rng, 8000, 2, 8, 3000, loop=(1000, 9000)),
        # Damaged files: cut off in the samples and before them, without samples, and
        # with something that isn't supported.
        "cut": whole[:4] + struct.pack("<I", 1992) + whole[8:2000],
        "short": whole[:4] + struct.pack("<I", 22) + whole[8:30],
        "empty": whole[:36],
        "head": b"RIFF" + bytes(4) + whole[8:40],
        "float": build_wave(rng, 22050, 1, 32, 100, kind=3),
        "many": build_wave(rng, 22050, 3, 16, 100),
        "text": b"This is not a sound.",
    }


def build_video():
    """A DPV file that is over so soon that the client always reads all of it for its next frame,
    however fast it is. The frames change blocks of all kinds. The engine reads them, but because
    of a bug (see KNOWN_BUGS.md) it doesn't show them."""
    rng = random.Random(500)
    width, height, frames, rate = 62, 45, 8, 60000
    data = [b"DPVideo\0\0\1", struct.pack(">2H2I", width, height, rate << 16, 0)]
    for number in range(frames):
        bits = ""
        for y in range(0, height, 8):
            for x in range(0, width, 8):
                if number and rng.random() < 0.6:
                    bits += "0"
                    continue
                size = rng.randrange(8)
                bits += f"1{size:03b}" + "".join(f"{rng.getrandbits(24):024b}" for _ in range(1 << size))
                if size:
                    pixels = min(8, width - x) * min(8, height - y)
                    bits += "".join(f"{rng.getrandbits(size):0{size}b}" for _ in range(pixels))
        bits += "0" * (-len(bits) % 8)
        frame = int(bits, 2).to_bytes(len(bits) // 8, "big")
        data.append(b"VID0" + struct.pack(">I", len(frame)) + frame)
    return b"".join(data)


# Runs in the client, in a map full of water. While it records a video, each frame of the
# game is a frame of the video, however long it takes. So the sound doesn't depend on the
# speed of the machine.
SOUND_SCRIPT = """
snd_waterfx 0
wait
cl_capturevideo 1
wait; wait
echo SOUND start
play2 smoke/low
wait
play smoke/stereo; playvol smoke/loop 0.4
wait; wait
play2 smoke/wide smoke/badloop
wait
snd_waterfx 2
wait; wait; wait; wait
snd_softclip 1; playvol smoke/stereo 9
wait; wait
snd_waterfx 0.3; pausesound 1
wait
pausesound 0
wait; wait
stopsound
wait
play2 smoke/circle smoke/tone
wait; wait; wait; wait; wait; wait; wait; wait; wait
play2 smoke/tone
wait; wait
stopsound
wait
music_playlist_list0 "smoke/low smoke/tone"; music_playlist_sampleposition0 0; music_playlist_index 0
wait; wait; wait; wait; wait; wait
cd info; bgmvolume 0
wait; wait
cd info; bgmvolume 0.5
wait
music_playlist_index -1
wait
cd remap smoke/circle; cd loop 1 0.1
wait; wait
cd pause
wait
cd resume; cd info
wait; wait
cd stop; bgmvolume 1
wait
play2 smoke/cut smoke/short smoke/empty smoke/head smoke/float smoke/many smoke/text smoke/missing smoke/outside
wait; wait
soundlist
stopsound
playvideo smoke
wait; wait; wait; wait; wait; wait
echo SOUND done
cl_capturevideo 0
wait
snd_waterfx 0; stopsound
cl_capturevideo_ogg 1; cl_capturevideo 1
wait; wait
play2 smoke/low; play smoke/stereo; playvol smoke/loop 0.4
wait; wait; wait; wait; wait; wait
playvideo smoke
wait; wait; wait
cl_capturevideo 0
wait
quit
"""

# The same for a music module, in stereo. The second time, it plays from its start, and its
# sound is mixed with the first.
MODULE_SCRIPT = """
snd_waterfx 0
cl_capturevideo 1
wait; wait
echo SOUND start
play2 smoke/tune.mod
wait; wait; wait; wait; wait; wait
playvol smoke/tune.mod 0.5
wait; wait; wait
echo SOUND done
stopsound
wait
cl_capturevideo 0
wait
quit
"""


# Runs in the client without a map. The thread of the audio library mixes the sound, so
# when each one starts isn't known. They are too far apart to overlap, unless the machine
# is very busy. On Windows, the library writes hardly faster than it would play, and
# `stereo` takes almost a second.
THREAD_SCRIPT = """
alias first "play2 smoke/low; defer 1 second"
alias second "play2 smoke/stereo; defer 2 third"
alias third "snd_softclip 1; playvol smoke/stereo 9; defer 2 fourth"
alias fourth "play smoke/wide; defer 2 last"
alias last "echo SOUND done; quit"
echo SOUND start
defer 1 first
"""
DISK = "disk.raw"


# --- saved games -------------------------------------------------------------

def build_saved_game():
    """A game in the map full of water, whose program does nothing at the start: a player,
    a worm, and entities that aren't there any more. At the end is what only this engine
    knows, and something that no engine does."""
    lines = ["5", "A_game_of_the_smoke_test______kills:__3/_12"]
    lines += [f"{i * 1.25:.6f}" for i in range(16)]
    lines += ["2", "flooded", "123.456789"]
    lines += [("mmnmmommommnonmmonqnmmo", "m", "abcdefghijklmnopqrstuvwxyz")[i % 3] for i in range(70)]
    entities = ["{\n}"] * 12
    entities[0] = """{\n"classname" "worldspawn"\n"message" "The Flooded\\nHall"\n"model" "maps/flooded.bsp"
"modelindex" "1"\n"solid" "4"\n"movetype" "7"\n}"""
    entities[1] = """{\n"classname" "player"\n"health" "77"\n"origin" "-100.5 200.25 0.1"
"angles" "0 45 0"\n"mins" "-16 -16 -24"\n"maxs" "16 16 32"\n"unknown" "field"\n}"""
    entities[10] = """{\n"classname" "a \\"worm\\""\n"origin" "0.333333343 1e+10 -0"\n"model" "progs/worm.iqm"
"modelindex" "3"\n"goalentity" "1"\n"think" "ball_think"\n"nextthink" "123.5"\n}"""
    lines += ["""{\n"mapname" "flooded"\n"total_monsters" "12"\n"seed" "1234"\n"world" "0"\n"unknown" "global"\n}"""]
    for number, entity in enumerate(entities):
        lines += [f"// edict {number}", entity]
    lines += ["/*", "// DarkPlaces extended savegame", "sv.lightstyles 0 mmnmmommommnonmmonqnmmo", "sv.lightstyles 200 az",
              "sv.lightstyles 256 az", "sv.model_precache 1 maps/flooded.bsp", "sv.model_precache 3 progs/worm.iqm",
              "sv.sound_precache 2 smoke/low.wav", "sv.sound_precache -1 smoke/low.wav", 'sv.buffer 2 1 "string"',
              'sv.bufstr 2 0 "first"', 'sv.bufstr 2 130 "the last \\\\ one"', 'sv.bufstr 4 1 "without a line for its list"',
              "sv.future 1 2 3", "*/", ""]
    return "\n".join(lines).encode()


def write_saved_games(game):
    good = build_saved_game()
    (game / "start.sav").write_bytes(good)
    (game / "windows.sav").write_bytes(good.replace(b"\n", b"\r\n"))
    (game / "version4.sav").write_bytes(good.replace(b"5", b"4", 1))
    (game / "quake.sav").write_bytes(good[:good.index(b"/*")])  # without what is only for this engine
    (game / "nomap.sav").write_bytes(good.replace(b"flooded", b"nowhere", 1))
    (game / "cut.sav").write_bytes(good[:good.index(b" 130")])
    (game / "saved.cfg").write_text("\n".join(SAVED_COMMANDS + ["load again", ""]))


# Games are saved as soon as they are loaded, before time goes on or a player joins.
SAVED_COMMANDS = [
    "save", "save ../outside", "load missing", "load version4", "load nomap", "save nothing",
    "load start", "save again", "load again", "save folder/third.dat",
    "load windows", "save windows2", "load quake", "save quake2", "load cut", "save cut2",
]


def read_saved_games(gamedir):
    """All games that the engine has saved."""
    folder = gamedir / "user" / "id1"
    files = [folder / name for name in ("again.sav", "folder/third.dat", "windows2.sav", "quake2.sav", "cut2.sav")]
    if set(files) != {path for path in folder.rglob("*") if path.suffix in (".sav", ".dat")}:
        raise SystemExit(f"not the expected files in {folder}: {sorted(folder.rglob('*'))}")
    return {str(path.relative_to(folder)).replace("\\", "/"): path.read_bytes().decode("latin-1") for path in files}


SHOW_GLOBALS = [f"prvm_global server autocvar_{name}" for name in ("smoke_number", "smoke_vector", "smoke_text", "sv_gravity")]
SETTINGS_COMMANDS = [
    "echo SETTINGS start", "cvarlist", "map flooded", *SHOW_GLOBALS, "cvarlist smoke_",
    # Those of the program, which can't be deleted now, and others.
    "set smoke_number 2.5", 'smoke_vector " 1\t-2.5 3e2 4"', 'seta smoke_text "a \\"b\\" \\\\ c"', "sv_gravity 500", *SHOW_GLOBALS,
    "unset smoke_number sv_gravity smoke_missing", "unset",
    'set smoke_new 5 "What it is for"', "smoke_new", "smoke_new 6", "seta smoke_new 7", "smoke_new",
    "set smoke_old 1", "unset smoke_old", "smoke_old", "set smoke_old", "seta", "set map 3", "set version 4",
    # Another name, and a value that is limited.
    "showfps 1", "cl_showfps", "showfps", "maxplayers 3", "sys_ticrate 5", "sys_ticrate",
    "cvarlist sv_g", "cvarlist *cheat*", "cvarlist show", "cvarlist nothing", "cvarlist ?_*", "apropos smoke",
    "saveconfig first.cfg", "cvar_lockdefaults", "smoke_new 8", "sv_friction 3", "cl_showfps 2", "saveconfig second.cfg",
    "cvar_resettodefaults_nosaveonly", "cvarlist sv_", "cvar_resettodefaults_saveonly", "cvarlist cl_",
    "smoke_new 9", "cvar_resettodefaults_all", "smoke_new", *SHOW_GLOBALS,
    # Deletes those that didn't exist when the engine had started, if no program uses them.
    "loadconfig", "cvarlist smoke_", *SHOW_GLOBALS, "exec first.cfg", "cvarlist", "echo SETTINGS done", "quit",
]


def without_diagnostics(lines):
    """Without what the engine only says with DP_ALLOC_DIAG=1: its mode, and two more settings."""
    result, count = [], 0
    for line in lines:
        if line.startswith(("memory_go_on is ", "memory_reports is ")):
            count += 1
            continue
        if line.startswith(("Memory diagnostics: ", "Memory guard: the system ")):
            continue
        if count and re.match(r"\d+ cvar", line):
            number, rest = line.split(" ", 1)
            line, count = f"{int(number) - count} {rest}", 0
        result.append(line)
    return result


def check_memory(binary, gamedir, data, mode):
    """Whether the engine really tests its memory in this way, and not only thinks so."""
    shutil.copytree(data, gamedir)
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", "26125", "+map", "flooded",
               "+defer", "1", "memreport", "+defer", "1.5", "quit"]
    done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, cwd=gamedir, timeout=TIMEOUT)
    text = re.sub("\x1b\\[[0-9;]*m", "", done.stdout.decode(errors="replace")).replace("\r", "")
    wanted = [rf"Memory diagnostics: {mode}$", r"Strict: 0 mistakes so far, "]
    if mode == "guard":
        wanted.append(r"Guard: [1-9]\d* blocks have pages of their own, ")
    for line in wanted:
        if done.returncode or not re.search("^" + line, text, re.M):
            raise SystemExit(f"{binary}: exit code {done.returncode}, no line like {line!r}:\n" + text[-3000:])


def run_settings(binary, gamedir, data, client):
    """What the engine says about its settings, and the files that it saves them to."""
    shutil.copytree(data, gamedir)
    (gamedir / "id1" / "settings.cfg").write_text("\n".join([*SETTINGS_COMMANDS, ""]))
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", str(26123 + bool(client)), "+developer", "1"]
    if client:
        command += ["-nosound", "+vid_fullscreen", "0", "+vid_width", "320", "+vid_height", "240", "+cl_startdemos", "0"]
    else:
        (gamedir / "id1" / "smoke.wad").unlink()  # see run
    # Settings are only saved after the first frames. A server needs a map until then, see number 3
    # in KNOWN_BUGS.md.
    command += ["+map", "flooded", "+defer", "1", "exec settings.cfg"]
    # Not through a pipe: the engine doesn't wait if that is full, and leaves out lines.
    log = gamedir / "settings.log"
    with log.open("wb") as out:
        try:
            done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, cwd=gamedir, timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            raise SystemExit(f"{binary}: timed out with settings\n" + log.read_text(errors="replace")[-3000:])
    text = log.read_text(errors="replace")
    if done.returncode:
        raise SystemExit(f"{binary}: exit code {done.returncode} with settings\n" + text[-3000:])
    lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
    lines = lines[lines.index("SETTINGS start"):lines.index("SETTINGS done")]
    # Not the name of the executable, and a random number. Other messages can depend on the time.
    words = ' is "', "cvar", "is a command", "Unknown command ", "wrong number ", "Saving config ", "execing "
    lines = [line for line in lines if any(word in line for word in words) and not line.startswith(("cmdline is ", "qport is "))]
    lines = without_diagnostics(lines)
    for expected in "smoke_new is \"7\" [\"5\"] What it is for", "unset: unable to delete cvar \"smoke_number\"", '3 cvars beginning with "smoke_"':
        if not any(expected in line for line in lines):
            raise SystemExit(f"{binary}: no line with {expected!r}:\n" + "\n".join(lines[-3000:]))
    files = {path.name: path.read_text("latin-1").splitlines() for path in (gamedir / "user" / "id1").rglob("*.cfg")}
    if set(files) != ({"first.cfg", "second.cfg", "config.cfg"} if client else set()):
        raise SystemExit(f"{binary}: not the expected files: {sorted(files)}")
    return {"messages about settings": lines, **{f"settings in messages of {name}": file for name, file in files.items()}}


PROGRAM_COMMANDS = [
    "map flooded", "echo PROGRAMS start", "sv_cmd calculate", "sv_cmd something else", "prvm_gameplayfix_div0is0 0", "sv_cmd divide",
    "prvm_gameplayfix_div0is0 1", "sv_cmd divide", "sv_cmd world", "prvm_printfunction server turn_vectors", "prvm_printfunction server vtos",
    "prvm_printfunction server missing", "prvm_printfunction server", "prvm_profile server", "prvm_childprofile server", "prvm_callprofile server",
    "prvm_profile", "prvm_statementprofiling 1", "sv_cmd calculate", "prvm_printfunction server fibonacci", "prvm_statementprofiling 0",
    # Each statement that is run, and where a function starts.
    "prvm_traceqc 1", "sv_cmd world", "prvm_traceqc 0", "prvm_breakpoint server write_to_world", "sv_cmd world", "prvm_breakpoint server -",
    "prvm_edictwatchpoint server 0 frame", "prvm_edictset server 0 frame 1", "sv_cmd world", "prvm_edictwatchpoint server",
    "prvm_globalwatchpoint server v_forward", "sv_cmd calculate", "prvm_globalwatchpoint server",
    # What it knows about its entities and global variables.
    "prvm_edict server 0", "prvm_edict server 0 *a*", "prvm_edict server 5", "prvm_edict server 99999", "prvm_edict", "prvm_edicts server classname",
    "prvm_edictget server 0 message", "prvm_edictget server 0 message smoke_message", "smoke_message", "prvm_edictget server 0 nothing",
    'prvm_edictset server 0 message "a \\"new\\" one"', "prvm_edictget server 0 message", "prvm_edictset server 0 enemy 3", "prvm_edictset server 0 enemy", "prvm_edictset server 0",
    "prvm_edictset server 0 think StartFrame", "prvm_edictset server 0 think nothing", "prvm_edictset server 0 think 0", "prvm_edict server 0",
    "prvm_globals server *smoke*", "prvm_globals client", "prvm_global server v_forward", "prvm_globalget server v_forward smoke_forward", "smoke_forward",
    'prvm_globalset server v_forward " 1 2.5e1"', "prvm_global server v_forward", "prvm_globalset server nothing 1", "prvm_globalget server nothing",
    "prvm_fields server", "prvm_edictcount server", "prvm_edictcount", "prvm_edicts nobody",
    "prvm_edictwatchpoint server 0 nothing", "prvm_edictwatchpoint server", "prvm_breakpoint server missing", "prvm_breakpoint server 20", "prvm_breakpoint server",
    "prvm_coverage 7", "sv_cmd calculate", "prvm_coverage 0", "prvm_timeprofiling 1", "sv_cmd calculate", "prvm_timeprofiling 0",
]


# Loads the program with translations, and looks for what it has forgotten when it ends. Then writes
# a file for translators.
TRANSLATED_COMMANDS = [
    "map flooded", "echo PROGRAMS start", "prvm_language smoke", "prvm_leaktest 1", 'prvm_leaktest_ignore_classnames "ignored"',
    "map flooded", "prvm_global server dotranslate_smoke", "prvm_global server dotranslate_other", "prvm_printfunction server fibonacci",
    # Only what comes after the start counts.
    "wait", "sv_cmd forget", "prvm_language dump", "map flooded", "prvm_global server dotranslate_smoke", 'prvm_language ""', "map flooded",
]


def write_program_files(game):
    """A translation, and where in the source code the statements are, as other compilers say it."""
    (game / "progs.dat.smoke.po").write_text(
        'msgid ""\nmsgstr ""\n"Language: smoke\\n"\n\n# The first one.\nmsgid ""\n"Texts can be\\n"\n"translated."\nmsgstr "It \\"works\\"."\n', newline="\n")
    header = struct.unpack("<15i", (game / "progs.dat").read_bytes()[:60])
    statements, globaldefs, fielddefs, numbers = header[3], header[5], header[7], header[13]
    counts = 1, globaldefs, numbers, fielddefs, statements
    lines = [10 + i // 3 for i in range(statements)] + [1 + i % 3 for i in range(statements)] + [0]
    (game / "progs.lno").write_bytes(b"LNOF" + struct.pack(f"<{5 + len(lines)}i", *counts, *lines))


def run_programs(binary, gamedir, data, client):
    """What the engine says about a QuakeC program that calculates and makes mistakes."""
    shutil.copytree(data, gamedir)
    write_program_files(gamedir / "id1")
    if not client:
        (gamedir / "id1" / "smoke.wad").unlink()  # see run
    lists = {"calculate": PROGRAM_COMMANDS}
    if not client:
        # A dedicated server ends with the error. A client would forget the other commands and go on.
        lists |= {error: ["map flooded", f"sv_cmd {error}"] for error in ("recursion", "loop")}
        lists["translated"] = TRANSLATED_COMMANDS
    messages = {}
    for index, (name, commands) in enumerate(lists.items()):
        # Everything after the map is loaded happens in one frame, because the server also runs
        # the program in each frame, and how many there are depends on the time.
        (gamedir / "id1" / "programs.cfg").write_text("\n".join(["wait", commands[0], "wait", *commands[1:], "echo PROGRAMS done", "quit", ""]))
        command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", str(26133 + 2 * index + bool(client)), "+developer", "1"]
        if client:
            command += ["-nosound", "+vid_fullscreen", "0", "+vid_width", "320", "+vid_height", "240", "+cl_startdemos", "0"]
        command += ["+map", "flooded", "+defer", "1", "exec programs.cfg"]
        log = gamedir / f"{name}.log"  # see run_settings
        with log.open("wb") as out:
            try:
                done = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, cwd=gamedir, timeout=TIMEOUT)
            except subprocess.TimeoutExpired:
                raise SystemExit(f"{binary}: timed out with programs, {name}\n" + log.read_text(errors="replace")[-3000:])
        text = log.read_text(errors="replace")
        is_error = name in ("recursion", "loop")
        if done.returncode != is_error:
            raise SystemExit(f"{binary}: exit code {done.returncode} with programs, {name}\n" + text[-3000:])
        lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
        if not is_error:
            # Not how the map is loaded and shown, which happens in other orders on slow computers.
            lines = lines[lines.index("PROGRAMS start"):lines.index("PROGRAMS done")]
        # Not how long functions took, and what depends on the time, such as the number of frames.
        messages[f"messages about programs, {name}"] = [line for line in without_diagnostics(lines) if not re.match(r"\d+\.\d{4} |.*(profile reset|used by QC code)|.*\d% StartFrame$", line)]
    if not client:
        messages["texts for translators"] = (gamedir / "user" / "id1" / "progs.dat.pot").read_text().splitlines()
        for text in 'It "works".', "Unreferenced string", "Unreferenced edict", "Dumping to progs.dat.pot":
            if not any(text in line for line in messages["messages about programs, translated"]):
                raise SystemExit(f"{binary}: no line with {text!r}:\n" + "\n".join(messages["messages about programs, translated"]))
    return messages


def saved_messages(lines):
    """What the engine says about saved games."""
    words = ("Loading game ", "Loading extended ", "Saving game ", "Savegame ", "done.", "save <", "Relative ", "ERROR: couldn't open",
             "Warning: saving ", "unsupported ", "unexpected ", "Couldn't load map ", "Can't ", "SMOKE loaded ")
    return [line for line in lines if line.startswith(words) or "is not a" in line]


def read_thread_sounds(gamedir):
    """The sounds that the audio library wrote, without the silence between them, or None
    if this machine's library can't write to a file."""
    if not (gamedir / DISK).exists():
        return None
    data = (gamedir / DISK).read_bytes()
    # Each one starts at the start of a block.
    block = 4096
    blocks = [data[i:i + block].rstrip(b"\0") for i in range(0, len(data), block)]
    return [b"".join(part) for sounding, part in itertools.groupby(blocks, bool) if sounding]


def read_video(gamedir):
    """The video that the client recorded, as its sound, which has 16 bits and is stereo, its
    pictures, and everything else. That has zeros instead of the version of the engine."""
    files = sorted(gamedir.rglob("*.avi"))
    if not files:
        raise SystemExit("expected a video")
    data = files[0].read_bytes()
    size = lambda place: struct.unpack("<I", data[place + 4:place + 8])[0]
    version, movie = data.index(b"ISFT"), data.index(b"movi") + 4
    if size(0) + 8 != len(data):
        raise SystemExit(f"{files[0]}: the size is wrong")
    rest = [data[:version], b"ISFT", bytes(size(version)), data[movie - 12:movie]]
    sound, pictures, place = [], [], movie
    while data[place:place + 4] in (b"01wb", b"00dc"):
        end = place + 8 + size(place)
        (sound if data[place:place + 4] == b"01wb" else pictures).append(data[place + 8:end])
        rest.append(data[place:place + 8] + data[end:end + size(place) % 2])
        place = end + size(place) % 2
    # This has places in the file. They are the same, because all versions are equally long.
    rest.append(data[place:])
    return b"".join(sound), pictures, b"".join(rest)


def read_ogg_video(gamedir):
    """The second video that the client recorded. Each stream has a random number, so the pages
    are returned without them and without their checksums, and as numbers how many each stream
    has. Without the libraries for Ogg, the engine writes another AVI file."""
    files = sorted(gamedir.rglob("*.ogv"))
    if not files:
        files = sorted(gamedir.rglob("*.avi"))
        if len(files) != 2:
            raise SystemExit(f"expected two videos, found {files}")
        return b"", []
    data, pages, streams, place = files[0].read_bytes(), [], {}, 0
    while place < len(data):
        header = data[place:place + 27]
        if header[:4] != b"OggS":
            raise SystemExit(f"{files[0]}: no page at {place}")
        segments = data[place + 27:place + 27 + header[26]]
        end = place + 27 + len(segments) + sum(segments)
        serial = header[14:18]
        number = list(streams).index(serial) if serial in streams else len(streams)
        streams[serial] = streams.get(serial, 0) + 1
        pages.append(header[:14] + bytes([number]) + header[18:22] + data[place + 26:end])
        place = end
    return b"".join(pages), list(streams.values())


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


# --- QuakeWorld --------------------------------------------------------------

# Boards in the sight of our own player, which is at the origin.
QUAKEWORLD_BOARDS = {33 + i: (200, 90 - 30 * (i % 7), 60 - 30 * (i // 7)) for i in range(28)}
QUAKEWORLD_STEPS = 24  # after that, everything stays as it is
QUAKEWORLD_FULL = 6, 15  # at these steps, the server doesn't send changes


def quakeworld_entity(number, step):
    """What the server sends about an entity: model, frame, colours, skin, effects, and each
    coordinate with an angle. None if it isn't there."""
    step = min(step, QUAKEWORLD_STEPS)
    if number not in QUAKEWORLD_BOARDS or (step + number) % 11 == 0:
        return None
    x, y, z = QUAKEWORLD_BOARDS[number]
    changes = min(step, number % 25)
    # Each effect, and some together. Two of them hide the entity or let it shine through.
    effects = (0, 0, 32, 64, 128, 192, 33, 4, 8, 2, 12, 16)[number % 12] if step > number % 9 else 0
    return (2 + number % 5 // 4, changes % 3, number % 7 * 17, 0, effects,
            8 * x, changes % 5, 8 * y + changes, 3 * changes, 8 * z - changes, 2 * changes)


# The flag for each of these.
QUAKEWORLD_PARTS = 1 << 2, 1 << 13, 1 << 3, 1 << 4, 1 << 5, 1 << 9, 1 << 0, 1 << 10, 1 << 12, 1 << 11, 1 << 1
QUAKEWORLD_NOTHING = (0,) * len(QUAKEWORLD_PARTS)


def quakeworld_baseline(number):
    """What the client knows from the start. Only some entities have one."""
    if number not in range(40, 50) or not quakeworld_entity(number, 0):
        return QUAKEWORLD_NOTHING
    entity = quakeworld_entity(number, 0)
    return *entity[:4], 0, *entity[5:]


def quakeworld_update(number, new, old):
    """The message about an entity that wasn't like this before."""
    flags, data = 0, b""
    for part, (flag, x) in enumerate(zip(QUAKEWORLD_PARTS, new)):
        if x != old[part]:
            flags |= flag
            data += struct.pack("<h", x) if part in (5, 7, 9) else bytes([x & 255])
    if flags & 255:  # these are in a third byte
        return struct.pack("<HB", number | flags & 0xfe00 | 1 << 15, flags & 255) + data
    return struct.pack("<H", number | flags) + data


def quakeworld_players(step):
    """Our own player and three others, with most of what can be sent about them."""
    step = min(step, QUAKEWORLD_STEPS)
    final = step == QUAKEWORLD_STEPS
    # A weapon's frame, a velocity, and at last lower eyes.
    message = struct.pack("<BBH3hB", 42, 0, 1 << 2 | 1 << 8 | (1 << 10 if final else 0), 0, 0, 0, 0)
    message += struct.pack("<hB", 0 if final else 10 * step, step)
    for slot in (3, 5, 31):
        flags = 1 << 0 | 1 << 1 | 1 << 3 | 1 << 6 | 1 << 7 | (1 << 5 if slot == 5 else 0)
        message += struct.pack("<BBH3hB", 42, slot, flags, 8 * 150, 8 * (slot - 20) * 3, -500 + 4 * step, step % 2)
        message += struct.pack("<BB2HB", 5 * slot, 1 << 0 | 1 << 7, 900 * step, 300 * step * slot & 0xffff, 10)
        message += struct.pack("<h", 40 * slot) + (b"\2" if slot == 5 else b"") + bytes([0, (0, 64, 128)[slot % 3]])
    return message


class QuakeWorldServer(threading.Thread):
    """Answers each packet of one client with one that has the same number, as real servers do.
    What it says only depends on what the client has got, not on the time."""

    def __init__(self):
        super().__init__(daemon=True)
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.socket.bind(("127.0.0.1", 0))
        self.port = self.socket.getsockname()[1]
        self.step = -1
        self.sent = {}  # the entities in each packet that had some
        self.expected = None  # which of those the client should name in its next request
        self.is_running = False
        self.answers = b""  # what it still has to say while the client joins
        self.reliable_received = 0

    def run(self):
        try:
            while True:
                try:
                    data, client = self.socket.recvfrom(4096)
                except ConnectionResetError:
                    continue  # Windows says that an earlier packet didn't arrive
                if data.startswith(b"\xff\xff\xff\xffgetchallenge"):
                    self.socket.sendto(b"\xff\xff\xff\xffc1234", client)
                elif data.startswith(b"\xff\xff\xff\xffconnect"):
                    self.socket.sendto(b"\xff\xff\xff\xffj", client)
                elif not data.startswith(b"\xff\xff\xff\xff") and data[5:10] != b"QUAKE":  # for other servers
                    self.answer(data, client)
        except OSError:
            pass  # closed

    def answer(self, data, client):
        number, = struct.unpack("<I", data[:4])
        if number >> 31:
            number &= 0x7fffffff
            self.reliable_received ^= 1
            for command in re.findall(rb"\x04([^\x00]+)\x00", data[10:]):
                self.answers += self.command(command.split()[0].decode())
        if not number:
            return  # the client ignores an answer with this number
        message = answers = self.answers
        self.answers = b""
        if self.is_running:
            # The last two bytes ask for changes, if there are any.
            asked = data[-1] if data[-2] == 5 else None
            if asked == (None if self.expected is None else self.expected & 255):
                message += self.entities(number)
        header = struct.pack("<2I", number | bool(answers) << 31, number | self.reliable_received << 31)
        self.socket.sendto(header + (message or b"\1"), client)

    def command(self, name):
        """The answer to what the client says while it joins."""
        if name == "new":
            return struct.pack("<B2i4sB6s10f", 11, 28, 1, b"id1", 0, b"smoke", 800, 100, 320, 500, 10, 0.7, 10, 4, 4, 1)
        if name == "soundlist":
            return b"\x2e\0\0\0"
        if name == "modellist":
            return b"\x2d\0maps/smoke.bsp\0progs/board.mdl\0progs/sprite.spr\0progs/player.mdl\0\0\0"
        if name == "prespawn":
            # Some entities have a baseline. With some health, there is no list of players on the screen.
            baselines = b"".join(struct.pack("<BH4B" + "hb" * 3, 22, number, *entity[:4], *entity[5:])
                                 for number in range(40, 50) for entity in [quakeworld_baseline(number)])
            return baselines + b"\x03\0\x64" + b"\x09skins\n\0"
        if name == "begin":
            self.is_running = True
        return b""

    def entities(self, number):
        self.step += 1
        if self.step == QUAKEWORLD_STEPS + 60:
            self.is_running = False
            return b"\x09screenshot quakeworld.tga\nwait\necho QUAKEWORLD done\nquit\n\0"
        new = {i: entity for i in QUAKEWORLD_BOARDS if (entity := quakeworld_entity(i, self.step))}
        is_full = self.expected is None or self.step in QUAKEWORLD_FULL
        base = {} if is_full else self.sent[self.expected]
        message = b"\x2f" if is_full else bytes([48, self.expected & 255])
        for i in QUAKEWORLD_BOARDS:
            if i in new and new[i] != base.get(i):
                message += quakeworld_update(i, new[i], base.get(i, quakeworld_baseline(i)))
            elif i in base and i not in new:
                message += struct.pack("<H", i | 1 << 14)
        self.expected, self.sent[number] = number, new
        if self.step == QUAKEWORLD_FULL[1]:
            # Removes something that isn't there. The client doesn't ask for changes then.
            message += struct.pack("<H", 100 | 1 << 14)
            self.expected = None
        return quakeworld_players(self.step) + message + b"\0\0"


def run_quakeworld(binary, gamedir, data):
    """Joins the server above. Returns what the client printed, and a screenshot. Nothing is sent
    again if a packet gets lost or this script has to wait for long, so there is a second attempt."""
    for attempt in range(2):
        directory = gamedir.with_name(f"{gamedir.name}{attempt}")
        shutil.copytree(data, directory)
        shutil.copy(directory / "id1" / "progs" / "board.mdl", directory / "id1" / "progs" / "player.mdl")
        try:
            lines = run(binary, directory, "quakeworld")
            break
        except SystemExit as error:
            if attempt or "timed out" not in str(error):
                raise
            print(f"{binary}: the QuakeWorld server got stuck, trying again")
    gamedir = directory
    image = read_screenshot(gamedir, "quakeworld")
    for word in ("copy", "delta", "baseline", "remove", "ReadFields", "WARNING: U_REMOVE"):
        if not any(line.startswith(word) for line in lines):
            raise SystemExit(f"{binary}: no line starts with {word!r}, the last ones are:\n" + "\n".join(lines[-60:]))
    colours = len(set(image[2]))
    print(f"{binary}: {len(lines)} lines and {colours} colours with QuakeWorld")
    if colours < 50:
        raise SystemExit(f"{binary}: the screenshot is nearly blank")
    return {"QuakeWorld, messages": lines, "QuakeWorld, screenshot": image}


# --- running the engine ------------------------------------------------------

def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def new_lines(lines):
    """Leaves out what was already said since the last round."""
    known, new = set(), []
    for line in lines:
        if line.startswith("SMOKE round "):
            known.clear()
        if line not in known:
            known.add(line)
            new.append(line)
    return new


# More that is on the command line of an executable.
OPTIONS = {}


def executable(binary):
    return [str(Path(binary).resolve()), *OPTIONS.get(binary, [])]


def run(binary, gamedir, client, threads=0):
    port = free_port()
    log = gamedir / "smoke.log"
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", str(port),
               "+developer", "1", "+rcon_password", PASSWORD.decode(),
               # Monsters, and random textures and shapes, have to come out the same each time.
               "+sv_random_seed", "1"]
    if client in ("sound", "module"):
        # Usually mixes four channels, of which the video has the first two. Few and small
        # frames.
        command += ["-simsound", "-sndstereo" if client == "module" else "-sndquad", "-sndspeed", "32000", "+snd_mutewhenidle", "0",
                    "+vid_fullscreen", "0", "+vid_width", "320", "+vid_height", "240", "+viewsize", "120",
                    "+cl_startdemos", "0", "+cl_capturevideo_ogg", "0", "+cl_capturevideo_fps", "2",
                    "+cl_capturevideo_printfps", "0",
                    # Pictures of an odd size, in which nothing depends on the time.
                    "+cl_capturevideo_width", "161", "+cl_capturevideo_height", "121",
                    "+con_notify", "0", "+r_waterscroll", "0", "+r_waterwarp", "0",
                    "+_snd_mixahead", "0.5", "+developer_loading", "2"]
    elif client == "thread":
        command += ["+snd_mutewhenidle", "0", "+vid_fullscreen", "0", "+vid_width", "320", "+vid_height", "240",
                    "+cl_startdemos", "0", "+developer_loading", "2", "+exec", "thread.cfg"]
    elif client:
        # Nothing on screen but the world, at a size that renders quickly in software.
        command += ["-nosound", "+vid_fullscreen", "0", "+vid_width", "640", "+vid_height", "480",
                    "+r_glsl_skeletal", "0",  # animate models here, not in a shader
                    # Change the brightness of textures, and then of the whole picture.
                    "-texgamma", "1.2", "-texcontrast", "0.9", "-texbrightness", "0.05",
                    "+v_gamma", "1.1", "+v_contrastboost", "1.2",
                    "+con_notify", "0", "+viewsize", "120", "+cl_startdemos", "0",
                    "+r_cullentities_trace", "0", "+sv_cullentities_trace_prediction", "0",
                    "+r_shadow_culllights_trace", "0",
                    # An explosion whose shell stays as it is, and nothing else of it. One of its
                    # corners is in the middle, see number 6 in KNOWN_BUGS.md.
                    "+cl_particles_explosions_shell", "1", "+cl_particles", "0", "+cl_decals", "0", "+r_shadow_realtime_dlight", "0",
                    "+cl_explosions_lifetime", "1000", "+cl_explosions_alpha_start", "1", "+cl_explosions_alpha_end", "1",
                    "+cl_explosions_size_start", "150", "+cl_explosions_size_end", "150",
                    # Beams of lightning that don't move.
                    "+r_lightningbeam_scroll", "0", "+r_lightningbeam_thickness", "12", "+r_lightningbeam_color_red", "0.6",
                    # A graph of statistics that stay as they are. It only shows a short time, but frames from
                    # before that are a line on its left side. One of the statistics is the quality, which
                    # would depend on how fast this computer is. smoke.qc turns the graph off after two
                    # screenshots.
                    "+cl_minfps", "0",
                    "+r_speeds_graph", "1", "+r_speeds_graph_seconds", "0.1", "+r_speeds_graph_maxdefault", "200",
                    "+r_speeds_graph_x", "1000", "+r_speeds_graph_y", "8", "+r_speeds_graph_height", "100",
                    "+r_speeds_graph_filter_r", "quality", "+r_speeds_graph_filter_g", "world_surfaces",
                    "+r_speeds_graph_filter_b", "nothing", "+r_speeds_graph_filter_y", "entities",
                    "+r_speeds_graph_filter_c", "world_triangles", "+r_speeds_graph_filter_m", "lights",
                    "+r_speeds_graph_filter_w", "world_leafs", "+r_speeds_graph_filter_o", "renders",
                    # Light the world with shadows, and report how they were found.
                    # smoke.qc switches from the shadow volume tree to portals for the second screenshot.
                    "+r_shadow_realtime_world", "1", "+r_shadow_realtime_world_lightmaps", "1", "+developer_extra", "1",
                    "+mod_bsp_portalize", "1", "+r_shadow_realtime_world_compileportalculling", "0",
                    # Light that bounces off walls, traced again in each frame.
                    "+r_shadow_bouncegrid", "1", "+r_shadow_bouncegrid_static", "0", "+r_shadow_bouncegrid_threaded", "0", "+r_shadow_bouncegrid_dynamic_maxphotons", "2000"]
    else:
        command += ["+host_maxwait", "0"]
        # Dedicated servers built from the C files stop when they load such a file, see
        # KNOWN_BUGS.md. They don't draw anything, so they don't need it.
        (gamedir / "id1" / "smoke.wad").unlink()
    server = QuakeWorldServer() if client == "quakeworld" else None
    if server:
        server.start()
        # Only entities, without lights that flicker, and at their last places, however late it is.
        command += ["-nosound", "+vid_fullscreen", "0", "+vid_width", "640", "+vid_height", "480",
                    "+con_notify", "0", "+viewsize", "120", "+cl_startdemos", "0", "+r_drawworld", "0", "+r_novis", "1",
                    "+cl_nolerp", "1", "+cl_particles", "0", "+cl_decals", "0", "+r_dynamic", "0", "+r_cullentities_trace", "0",
                    "+r_speeds_graph", "0",  # shows how many frames there were
                    "+cl_minfps", "0",  # lowers the quality on a slow computer
                    "+developer_networkentities", "2", "+connect", f"127.0.0.1:{server.port}"]
    elif client != "thread":
        command += ["+map", "flooded" if client in ("sound", "module") else "smoke"]
    if client is True:
        # Makes the textures again, now that the random sequence is known.
        command += ["+r_restart", "+taskqueue_minthreads", str(threads)]
    # Only for "thread": the audio library calls the mixer and writes what it gets to a
    # file, faster than it would be played.
    environment = {**os.environ, "SDL_AUDIODRIVER": "disk", "SDL_DISKAUDIOFILE": DISK, "SDL_DISKAUDIODELAY": "2"}
    with log.open("wb") as out:
        engine = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT, cwd=gamedir,
                                  env=environment if client == "thread" else None)

        def fail(what):
            raise SystemExit(f"{binary}: {what}\n" + log.read_text(errors="replace")[-3000:])

        def wait_for(marker, what):
            deadline = time.monotonic() + TIMEOUT
            while marker not in log.read_bytes():
                if engine.poll() is not None:
                    fail(f"exited with {engine.returncode} before {what}")
                if time.monotonic() > deadline:
                    fail(f"timed out waiting for {what}")
                time.sleep(0.05)

        try:
            marker = {"sound": b"SOUND done", "module": b"SOUND done", "thread": b"SOUND done", "quakeworld": b"QUAKEWORLD done"}
            wait_for(marker.get(client, b"SMOKE done"), "the map to finish")
            if not client:  # smoke.qc makes a client take a screenshot and quit
                rcon(port, b"wrong-password", b"echo SMOKE-BADAUTH")
                rcon(port, PASSWORD, b"echo SMOKE-RCON; modellist")
                wait_for(b"SMOKE-RCON", "the signed rcon command")
                rcon(port, PASSWORD, b"quit")
            try:
                code = engine.wait(TIMEOUT)
            except subprocess.TimeoutExpired:
                fail("didn't quit")
        finally:
            if engine.poll() is None:
                engine.kill()
                engine.wait()
            if server:
                server.socket.close()
    text = log.read_text(errors="replace")
    if code != 0:
        fail(f"exit code {code}")
    # The rejected command text may be logged, but its output never on a line of its own.
    if any(line.strip() == "SMOKE-BADAUTH" for line in text.splitlines()):
        fail("accepted an rcon command signed with the wrong password")
    if server:
        # This message doesn't end its line.
        lines = [re.sub("\x1b\\[[0-9;]*m|^Connect: signon stage . of .", "", line).strip() for line in text.splitlines()]
        words = "copy ", "remove ", "delta ", "baseline ", "ReadFields ", "WARNING: U_REMOVE"
        return [line for line in lines if line.startswith(words)]
    if client in ("sound", "module", "thread"):
        lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
        lines = lines[lines.index("SOUND start"):lines.index("SOUND done")]
        # Also what the client wants from the audio library, and what it gets.
        words = "Decoding ", "Module ", "Channels ", "Missing ", "Microsoft ", "Total resident", "Wanted audio ", "Obtained audio ", "Format ", "Frequency ", "Samples "
        return [line for line in lines if "smoke/" in line or line.startswith(words)]
    lines = [line for line in text.splitlines()
             if line.startswith(("SMOKE ", "GetLightInfo: ", "occluders: ", "queries  : ", "server areagrid ", "DP8 ", "protocol: ",
                                 "Server protocol is ", "sent entity ", "client \"", "Game is ", "gamename for server ")) or "Collision_NewBrush" in line]
    # How many frames run before the engine quits varies, so stop at "done". The client
    # goes on with other protocols then, after a list of all of them.
    done = lines.index("SMOKE done") + 1
    later = next((i for i, line in enumerate(lines) if line.startswith("DP8 ")), len(lines))
    # They tell about each entity in each frame, so only keep what is new.
    lines = lines[:done] + new_lines(lines[later:])
    if client:
        lines = [line for line in lines if not line.startswith(("SMOKE ball", "SMOKE touch", "server areagrid "))]
    return lines


def run_sounds(binary, gamedir, data):
    """Runs a client three times for its sounds. Returns what it printed and the sounds."""
    outcomes = {}
    directory = gamedir / "module"
    shutil.copytree(data, directory)
    (directory / "id1" / "sound.cfg").write_text(MODULE_SCRIPT)
    outcomes["module, messages"] = run(binary, directory, "module")
    module = outcomes["module, samples"] = read_video(directory)[0]
    for kind, read in ("sound", read_video), ("thread", read_thread_sounds):
        for attempt in range(3):
            directory = gamedir / f"{kind}{attempt}"
            shutil.copytree(data, directory)
            outcomes[f"{kind}, messages"] = run(binary, directory, kind)
            samples = read(directory)
            if kind == "sound":
                samples, outcomes["pictures of the video"], outcomes["rest of the video"] = samples
                outcomes["Ogg video"], pages = read_ogg_video(directory)
            outcomes[f"{kind}, samples"] = samples
            if kind == "sound" or samples is None or len(samples) == 4:
                break
    video, thread = outcomes["sound, samples"], outcomes["thread, samples"]
    if len(video) - video.count(0) < 500_000:
        raise SystemExit(f"{binary}: the video is nearly silent")
    # The library for modules isn't on every machine.
    has_module = any("smoke/tune.mod\" will be streamed" in line for line in outcomes["module, messages"])
    if (len(module) - module.count(0) > 200_000) != has_module:
        raise SystemExit(f"{binary}: the music module " + ("can't be heard" if has_module else "shouldn't be heard"))
    if len(set(outcomes["pictures of the video"])) < 2:
        raise SystemExit(f"{binary}: the video has no pictures")
    print(f"{binary}: a video with {len(outcomes['pictures of the video'])} pictures and {len(video) // 4} samples of sound, "
          + (f"an Ogg video with {' and '.join(map(str, pages))} pages, " if pages else "no libraries for Ogg videos, ")
          + ("" if any('.ogg" will be streamed' in line for line in outcomes["sound, messages"]) else "no libvorbisfile, ")
          + ("" if has_module else "no libxmp, ")
          + ("no disk driver for the thread" if thread is None else f"{len(thread)} sounds from the thread"))
    if thread is not None and len(thread) != 4:
        raise SystemExit(f"{binary}: expected 4 sounds")
    return outcomes


def run_saved_games(binary, gamedir, data, client):
    """The games that the engine saves after loading others, and what it says. A client
    then plays the last one."""
    shutil.copytree(data, gamedir)
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", str(free_port()), "+developer", "1"]
    if client:
        command += ["-nosound", "+vid_fullscreen", "0", "+vid_width", "320", "+vid_height", "240", "+cl_startdemos", "0"]
    command += ["+exec", "saved.cfg"] + ([] if client else ["+defer", "1", "quit"])
    try:
        done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, cwd=gamedir, timeout=TIMEOUT)
    except subprocess.TimeoutExpired as error:
        raise SystemExit(f"{binary}: timed out with saved games\n" + (error.stdout or b"").decode(errors="replace")[-3000:])
    text = done.stdout.decode(errors="replace")
    if done.returncode:
        raise SystemExit(f"{binary}: exit code {done.returncode} with saved games\n" + text[-3000:])
    lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
    messages = saved_messages(lines)
    for expected in "Savegame is version 4, not 5", "Loading extended DarkPlaces savegame", *(["SMOKE loaded "] if client else []):
        if not any(line.startswith(expected) for line in messages):
            raise SystemExit(f"{binary}: no line starts with {expected!r}:\n" + "\n".join(messages))
    files = read_saved_games(gamedir)
    first, second = files.pop("again.sav"), files.pop("folder/third.dat")
    # Backslashes are doubled each time, because of a bug.
    if first != second.replace("\\\\\\\\", "\\\\") or "The Flooded\\nHall" not in first or "the last" not in first:
        raise SystemExit(f"{binary}: a loaded game isn't the same as before:\n{first}\n{second}")
    return {"messages about saved games": messages, "saved games": [first, second, *files.values()]}


def run_demos(binary, gamedir, data):
    """The demos that a client and its server record, and what the client says while it
    records and plays them."""
    shutil.copytree(data, gamedir)
    (gamedir / "id1" / "sound.cfg").write_text("")  # the map runs this
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-port", str(free_port()), "-nosound",
               "-difftest_clock", "0.05", "-difftest_recordinput", "+developer", "1", "+vid_fullscreen", "0",
               "+vid_width", "320", "+vid_height", "240", "+cl_startdemos", "1", "+exec", "demos.cfg"]
    try:
        done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, cwd=gamedir, timeout=TIMEOUT)
    except subprocess.TimeoutExpired as error:
        raise SystemExit(f"{binary}: timed out with demos\n" + (error.stdout or b"").decode(errors="replace")[-3000:])
    text = done.stdout.decode(errors="replace")
    if done.returncode:
        raise SystemExit(f"{binary}: exit code {done.returncode} with demos\n" + text[-3000:])
    lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
    messages = [line for line in lines if re.search("demo|recording|CD track|signon|changed name|frames |couldn't open|^Relative ", line, re.I)]
    folder = gamedir / "user" / "id1"
    for expected in ("Forcing CD track", "Demo unpaused", "Completed demo", "Stopped recording demo", "ERROR: couldn't open",
                     "Playing demo auto", "2 demo(s) in loop", "0 demo(s) in loop"):
        if not any(line.startswith(expected) for line in messages):
            raise SystemExit(f"{binary}: no line starts with {expected!r}:\n" + "\n".join(messages))
    if messages.count("Playing demo folder/whole.dem.") != 3:
        raise SystemExit(f"{binary}: didn't play the demo three times:\n" + "\n".join(messages))
    demos = {str(path.relative_to(folder)).replace("\\", "/"): path.read_bytes() for path in folder.rglob("*.dem")}
    if set(demos) != {"folder/whole.dem", "second.dem", "auto_flooded_1_local-2.dem"}:
        raise SystemExit(f"{binary}: not the expected demos: {sorted(demos)}")
    for name, demo in demos.items():
        # The server has sent its version.
        demos[name] = re.sub(rb"\nServer: [^\n]*", lambda match: b"x" * len(match[0]), demo)
        if not demo.endswith(b"\x02"):
            raise SystemExit(f"{binary}: {name} has no end")
    width, height, pixels = read_screenshot(gamedir, "turning")
    if len(set(pixels)) < 50:
        raise SystemExit(f"{binary}: the demo is nearly blank")
    log = (folder / "benchmark.log").read_text()
    messages.append(log[log.index("| run 1 |"):])
    return {"messages about demos": messages, "demos": [demos[name] for name in sorted(demos)],
            "pictures of a demo": pixels}


def run_images(binary, gamedir, data):
    """The client reads images of all kinds, and writes them without the holes."""
    shutil.copytree(data, gamedir)
    write_transparent_images(gamedir / "id1" / "holes")
    (gamedir / "id1" / "images.cfg").write_text("".join(
        f"fixtrans {name}\n" for name in ("holes/*.lmp", "holes/*.pcx", "holes/turned1.tga", "holes/turned3.tga", "holes/l*.tga",
                                                 "holes/p*.tga", "holes/solid*.tga", "holes/u*.tga", "holes/zero.tga", "holes/*.tga", "")) +
        "defer 1 quit\n")
    command = [*executable(binary), "-basedir", ".", "-userdir", "user", "-nosound", "+vid_fullscreen", "0", "+vid_width", "320",
               "+vid_height", "240", "+cl_startdemos", "0", "+exec", "images.cfg"]
    try:
        done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, cwd=gamedir, timeout=TIMEOUT)
    except subprocess.TimeoutExpired as error:
        raise SystemExit(f"{binary}: timed out with images\n" + (error.stdout or b"").decode(errors="replace")[-3000:])
    text = done.stdout.decode(errors="replace")
    if done.returncode:
        raise SystemExit(f"{binary}: exit code {done.returncode} with images\n" + text[-3000:])
    lines = [re.sub("\x1b\\[[0-9;]*m", "", line).strip() for line in text.splitlines()]
    messages = [line for line in lines if "holes/" in line or "fixtrans" in line]
    folder = gamedir / "user" / "id1" / "fixtrans"
    images = {path.name: path.read_bytes() for path in folder.rglob("*.tga")}
    if set(images) != {"lower.tga", "upper.tga", "packed.tga", "palette.tga", "palettepacked.tga", "status.tga"}:
        raise SystemExit(f"{binary}: not the expected images: {sorted(images)}\n" + "\n".join(messages))
    return {"messages about images": messages, "images": [images[name] for name in sorted(images)]}


def describe_sounds(a, b):
    """Where the sounds of two threads differ."""
    if len(a) != len(b):
        return f"{len(a)} and {len(b)} sounds"
    for number, (x, y) in enumerate(zip(a, b), 1):
        if x != y:
            place = next((i for i, (p, q) in enumerate(zip(x, y)) if p != q), min(len(x), len(y)))
            return f"sound {number} has {len(x)} and {len(y)} bytes, the first difference is at {place}"
    return "no difference"


def compare_threads(binaries, first, gamedir, data):
    """Compares what the audio threads of two clients mixed. They run at the same time as the
    rest of the client, so a busy machine can make a difference. An error in the mixer is there
    each time, so this only fails after three attempts."""
    sounds = first
    for attempt in range(3):
        if sounds[0] == sounds[1]:
            return
        print(f"the thread's sounds differ: {describe_sounds(*sounds)}")
        if None in sounds or attempt == 2:
            break
        sounds = []
        for index, binary in enumerate(binaries):
            directory = gamedir / f"again{attempt}{index}"
            shutil.copytree(data, directory)
            run(binary, directory, "thread")
            sounds.append(read_thread_sounds(directory))
    raise SystemExit("different sounds from the thread")


SCREENSHOTS = "smoke", "portals", "nonsense", "QUAKEDP", "NEHAHRAMOVIE", "NEHAHRABJP3"


def read_screenshot(gamedir, name):
    """Width, height and pixels of the uncompressed TGA that the client wrote."""
    files = list(gamedir.rglob(name + ".tga"))
    if len(files) != 1:
        raise SystemExit(f"expected one screenshot, found {files}")
    data = files[0].read_bytes()
    if data[2] != 2:
        raise SystemExit(f"{files[0]}: not an uncompressed TGA")
    width, height, depth = struct.unpack("<2HB", data[12:17])
    step, start = depth // 8, 18 + data[0]
    body = data[start:start + width * height * step]
    return width, height, [body[i:i + step] for i in range(0, len(body), step)]


EXPECTED = [  # published test vectors, so that two equally wrong builds don't pass
    "SMOKE crc 10673 ",  # CRC-16/CCITT-FALSE of "123456789" is 0x29b1
    "SMOKE md4 a448017aaf21d8525fc10ae87aa6729d",
    "SMOKE md4 31d6cfe0d16ae931b73c59d7e0c089c0",
    "SMOKE md4 e33b4ddc9c38f2199c3e7b164fcc0536",
]
EXPECTED_FROM_CLIENT = [  # what smoke.qc changes about the things it shares with client.qc
    "SMOKE shared 1 -439 5150",
    "SMOKE shared 20 -409 7050",
    "SMOKE shared 50 -430 10050",
    "SMOKE shared, removed 21",
]


# Runs in the client. The time for a frame is fixed, so all of this always does the same.
DEMO_SCRIPT = """
sv_autodemo_perclient 2
sv_autodemo_perclient_nameformat auto
sv_autodemo_perclient_discardable 1
record
record ../outside flooded
record folder/whole flooded 3
defer 1 "+forward; +left; name first"
defer 2 pausedemo
defer 2.5 pausedemo
defer 4 "record late; stop; stop; disconnect"
defer 4.5 "record second.dem nowhere; stop; playdemo missing; playdemo folder/whole"
defer 5.8 "screenshot turning.tga"
defer 6 pausedemo
defer 6.4 "pausedemo; -left"
defer 7 "stopdemo; stopdemo; timedemo folder/whole"
defer 12 "startdemos folder/whole auto_flooded_1_local-2"
defer 12.1 demos
defer 18 "stopdemo; startdemos; quit"
"""


def pack_files(game):
    """Moves some of the files into archives: compressed and stored ones into a PK3 file, others into a PAK file."""
    packed = [*sorted((game / "progs").glob("*.sp*")), *sorted((game / "sound" / "smoke").iterdir()),
              game / "maps" / "flooded.bsp", game / "progs" / "worm.iqm", game / "video" / "smoke.dpv"]
    with zipfile.ZipFile(game / "files.pk3", "w") as archive:
        for number, file in enumerate(packed):
            info = zipfile.ZipInfo(file.relative_to(game).as_posix())
            info.compress_type = zipfile.ZIP_STORED if number % 3 == 2 else zipfile.ZIP_DEFLATED
            info.extra = b"xx" + struct.pack("<H", number) + bytes(number)
            archive.writestr(info, file.read_bytes())
    data, names = b"", b""
    stored = [game / "gfx.wad", game / "maps" / "squares.bsp", game / "maps" / "smoke.rtlights"]
    for file in stored:
        contents = file.read_bytes()
        names += struct.pack("<56s2i", file.relative_to(game).as_posix().encode(), 12 + len(data), len(contents))
        data += contents
    (game / "pak0.pak").write_bytes(b"PACK" + struct.pack("<2i", 12 + len(data), len(names)) + data + names)
    for file in packed + stored:
        file.unlink()


def write_data(root):
    """The files the engine reads: a map, a server program and an empty config."""
    fteqcc = shutil.which("fteqcc") or shutil.which("fteqcc64")
    if not fteqcc:
        raise SystemExit("fteqcc not found (Debian/Ubuntu: apt install fteqcc)")
    game = root / "id1"
    (game / "maps").mkdir(parents=True)
    (game / "maps" / "smoke.bsp").write_bytes(build_map())
    (game / "maps" / "flooded.bsp").write_bytes(build_map(flooded=True))
    (game / "sound" / "smoke").mkdir(parents=True)
    for name, data in build_sounds().items():
        (game / "sound" / "smoke" / f"{name}.wav").write_bytes(data)
    (game / "sound" / "smoke" / "tune.mod").write_bytes(build_module())
    # Two compressed sounds, made with ffmpeg: a stereo one that is repeated, and one of 3.6
    # seconds, which is decompressed while it is played. Their tags change the volume.
    for file in sorted((HERE / "sounds").glob("*.ogg")):
        shutil.copy(file, game / "sound" / "smoke")
    # Found last, because it isn't in the folder for sounds.
    (game / "smoke").mkdir()
    (game / "smoke" / "outside.wav").write_bytes(build_wave(random.Random(8000), 8000, 1, 16, 8000))
    # Its sound is longer, but stops with the video.
    (game / "video").mkdir()
    (game / "video" / "smoke.dpv").write_bytes(build_video())
    (game / "video" / "smoke.wav").write_bytes(build_wave(random.Random(22050), 22050, 1, 16, 4 * 22050))
    (game / "sound.cfg").write_text(SOUND_SCRIPT)
    (game / "thread.cfg").write_text(THREAD_SCRIPT)
    (game / "demos.cfg").write_text(DEMO_SCRIPT)
    (game / "progs").mkdir()
    (game / "progs" / "worm.iqm").write_bytes(build_model())
    write_images(game)
    write_skies(game)
    write_saved_games(game)
    # Larger lights would need more nodes than the engine first allocates. It then
    # tries again without any occluders, because of a bug in gl_rsurf.c.
    # x y z radius red green blue style
    (game / "maps" / "smoke.rtlights").write_text("-420 -300 200 170 2 2 2 0\n300 100 0 130 2 1 0.4 0\n")
    # Bends the normals of the curved surface by noise that doesn't change over time,
    # and draws a reflection to show them.
    (game / "scripts").mkdir()
    (game / "scripts" / "smoke.shader").write_text(
        "textures/smoke/curve\n{\n\tdeformVertexes normal 0.8 0\n"
        "\t{\n\t\tmap textures/smoke/curve\n\t\ttcGen environment\n\t}\n}\n"
        "textures/smoke/sky\n{\n\tsurfaceparm sky\n\tskyparms dusk - -\n}\n")
    (game / "quake.rc").write_text("stuffcmds\n")
    for source, program in ("smoke.qc", "progs"), ("client.qc", "client"):
        shutil.copy(HERE / source, root / source)
        (root / f"{program}.src").write_text(f"id1/{program}.dat\n{source}\n")
        done = subprocess.run([fteqcc, "-srcfile", f"{program}.src"], cwd=root, capture_output=True, text=True)
        if done.returncode or not (game / f"{program}.dat").exists():
            raise SystemExit("fteqcc failed:\n" + done.stdout + done.stderr)
    pack_files(game)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--client", action="store_true", help="the executables are clients")
    parser.add_argument("--write-data", type=Path, metavar="DIR", help="only write the game data, to a new directory")
    parser.add_argument("--data", type=Path, metavar="DIR", help="use game data written earlier")
    parser.add_argument("--screenshots", type=Path, metavar="DIR", help="copy the screenshots here")
    parser.add_argument("--memory", choices=("strict", "guard"), help="what the last executable does to test its memory (needs DP_ALLOC_DIAG=1)")
    parser.add_argument("executables", nargs="*")
    args = parser.parse_args()
    assert md4(b"abc").hex() == "a448017aaf21d8525fc10ae87aa6729d"
    if args.write_data:
        write_data(args.write_data)
        return
    if len(args.executables) not in (1, 2):
        parser.error("give one or two executables")
    if args.memory:
        OPTIONS[args.executables[-1]] = ["-memdebug", args.memory] + ["-memguard", "*"] * (args.memory == "guard")

    results = []
    with tempfile.TemporaryDirectory(prefix="dp-smoke-") as tmp:
        data = args.data
        if not data:
            data = Path(tmp) / "data"
            write_data(data)
        for index, binary in enumerate(args.executables):
            root = Path(tmp) / str(index)
            shutil.copytree(data, root)
            if not args.client:
                # Shaded by random light, a pixel of a screenshot is sometimes rounded differently.
                (root / "id1" / "maps" / "smoke.bsp").write_bytes(build_map(lit=True))
            # The tasks for light that bounces are done by other threads in the second one, which
            # has to give the same results.
            lines = run(binary, root, args.client, threads=4 * index)
            for prefix in EXPECTED + (EXPECTED_FROM_CLIENT if args.client else []):
                if not any(line.startswith(prefix) for line in lines):
                    raise SystemExit(f"{binary}: no line starts with {prefix!r}, the last ones are:\n" + "\n".join(lines[-60:]))
            hits = {surface: sum(line.endswith("smoke/" + surface) for line in lines) for surface in ("wall", "curve")}
            print(f"{binary}: ok, {len(lines)} lines, traces hit {hits['wall']} brushes and {hits['curve']} curves")
            if not all(hits.values()):
                raise SystemExit(f"{binary}: the traces missed a kind of surface")
            images = [read_screenshot(root, name) for name in SCREENSHOTS] if args.client else []
            for name, image in zip(SCREENSHOTS, images):
                colours = len(set(image[2]))
                print(f"{binary}: rendered {image[0]}x{image[1]} pixels in {colours} colours")
                if colours < 50:
                    raise SystemExit(f"{binary}: the screenshot is nearly blank")
                if args.screenshots:
                    args.screenshots.mkdir(parents=True, exist_ok=True)
                    shutil.copy(next(root.rglob(name + ".tga")), args.screenshots / f"{name}-{index}.tga")
            sounds = run_sounds(binary, root / "sounds", data) if args.client else {}
            if args.client:
                sounds.update(run_quakeworld(binary, root / "quakeworld", data))
                sounds.update(run_demos(binary, root / "demos", data))
                sounds.update(run_images(binary, root / "images", data))
            sounds.update(run_saved_games(binary, root / "saved", data, args.client))
            sounds.update(run_settings(binary, root / "settings", data, args.client))
            sounds.update(run_programs(binary, root / "programs", data, args.client))
            if args.memory and binary == args.executables[-1]:
                check_memory(binary, root / "memory", data, args.memory)
            mistakes = list(root.rglob("memmistakes.txt"))
            if mistakes:
                raise SystemExit(f"{binary}: the memory system found a mistake:\n" + mistakes[0].read_text(errors="replace"))
            results.append((lines, images, sounds))
        if args.client and len(results) == 2:
            threads = [sounds.pop("thread, samples") for _, _, sounds in results]
            compare_threads(args.executables, threads, Path(tmp), data)

    if len(results) == 2:
        (a, images_a, sounds_a), (b, images_b, sounds_b) = results
        for x, y in zip(a, b):
            if x != y:
                raise SystemExit(f"first difference:\n  reference: {x}\n  candidate: {y}")
        if len(a) != len(b):
            raise SystemExit(f"different line counts: {len(a)} and {len(b)}")
        for name, image_a, image_b in zip(SCREENSHOTS, images_a, images_b):
            if image_a != image_b:
                different = sum(x != y for x, y in zip(image_a[2], image_b[2]))
                raise SystemExit(f"the screenshots {name}.tga differ in {different} pixels")
        for name in sounds_a:
            if sounds_a[name] != sounds_b[name]:
                first = next(((x, y) for x, y in zip(sounds_a[name], sounds_b[name]) if x != y), None)
                raise SystemExit(f"different {name}" + (f": {first}" if "messages" in name else ""))
        print(f"identical: {len(a)} lines, " + (f"{len(images_a)} screenshots, the sound and" if args.client else "and")
              + f" {len(sounds_a['saved games'])} saved games" + (f", {len(sounds_a['demos'])} demos" if args.client else ""))


if __name__ == "__main__":
    main()
