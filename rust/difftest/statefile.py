"""Reads and compares the files that -difftest_state writes, see difftest.c.

Two equal files mean two equal runs. If they differ, compare() replays the
changes of both side by side, to say what differed first, and by how much.
"""

import array
import math
import struct

MAGIC, END = b"DPDIFF1\n", b"END\n\0\0\0\0"
STRING, LAYOUT, FRAME, BLOCK, TRACE, RESET = range(1, 7)
EDICT, GLOBALS, ENTITY, LIGHT, SCENE, TRACES = range(6)
CLIENT = 16
CLASSES = {EDICT: "entity", GLOBALS: "global", SCENE: "server",
           CLIENT + EDICT: "client QuakeC entity", CLIENT + GLOBALS: "client QuakeC global",
           CLIENT + ENTITY: "displayed entity", CLIENT + LIGHT: "light", CLIENT + SCENE: "client"}
SIDES = ("server", "client")


class BadFile(Exception):
    pass


def records(data):
    """Yields (kind, words) for each record."""
    if not data.startswith(MAGIC):
        raise BadFile("not a state file")
    if not data.endswith(END):
        raise BadFile("the state file is incomplete, so the engine didn't exit normally")
    view = memoryview(data)[len(MAGIC):-len(END)].cast("I")
    position = 0
    while position < len(view):
        kind, count = view[position], view[position + 1]
        yield kind, view[position + 2:position + 2 + count]
        position += 2 + count


def summary(data):
    """How much one file covers."""
    counts = {"server frames": 0, "client frames": 0, "traces": 0, "traces that hit": 0, "entity updates": 0}
    layout = {}
    for kind, words in records(data):
        if kind == FRAME:
            counts[SIDES[words[0]] + " frames"] += 1
        elif kind == TRACE:
            counts["traces"] += 1
            counts["traces that hit"] += words[layout["fraction"] + 1] != 0x3FF00000  # upper half of 1.0
        elif kind == BLOCK and words[0] in (EDICT, CLIENT + ENTITY):
            counts["entity updates"] += 1
        elif kind == LAYOUT and words[0] == TRACES:
            layout = {name: word for word, (kind, name) in parse_layout(words).items() if kind != "D"}
    return counts


def text_of(words):
    return bytes(words[2:].cast("B"))[:words[1]].decode("utf-8", "replace")


def parse_layout(words):
    layout = {}
    for line in text_of(words).splitlines():
        word, kind, name = line.split(" ", 2)
        layout.setdefault(int(word), (kind, name))
        if kind == "d":  # the upper half shares the name; it is read together with the lower one
            layout.setdefault(int(word) + 1, ("D", name))
    return layout


class Run:
    """One file, read frame by frame."""

    def __init__(self, data):
        self.records = records(data)
        self.strings = {0: ""}
        self.layouts = {}
        self.blocks = {}

    def next_frame(self):
        """Applies the changes up to the end of a frame.

        Returns (side, time, changed words by block, traces, was reset), or None at the end.
        A frame record comes before its blocks but after the traces that led to it,
        so a frame ends where the next trace or frame starts.
        """
        traces, changed, frame, reset = getattr(self, "early", []), {}, None, False
        self.early = []
        for kind, words in self.records:
            if kind == STRING:
                self.strings[words[0]] = text_of(words)
            elif kind == LAYOUT:
                self.layouts[words[0]] = parse_layout(words)
            elif kind == RESET:
                first = CLIENT if words[0] else 0
                self.blocks = {key: value for key, value in self.blocks.items() if (key[0] >= CLIENT) != bool(first)}
                reset = True
            elif kind == FRAME:
                side, *halves = words
                stamp = (side, struct.unpack("<d", struct.pack("<2I", *halves))[0])
                if frame:
                    self.pending = stamp
                    return (*frame, changed, traces, reset)
                frame = stamp
            elif kind == BLOCK:
                key = (words[0], words[1])
                block = self.blocks.setdefault(key, {})
                changes = dict(zip(words[2::2], words[3::2]))
                block.update(changes)
                changed.setdefault(key, set()).update(changes)
            elif kind == TRACE:
                (self.early if frame else traces).append(bytes(words))
        return (*frame, changed, traces, reset) if frame else None


class Frames(Run):
    """Like Run, but remembers the frame record that ended the previous frame."""

    def __iter__(self):
        self.pending = None
        original = self.records

        def with_pending():
            while True:
                if self.pending:
                    (side, time), self.pending = self.pending, None
                    yield FRAME, (side, *struct.unpack("<2I", struct.pack("<d", time)))
                try:
                    yield next(original)
                except StopIteration:
                    return

        self.records = with_pending()
        while (frame := self.next_frame()) is not None:
            yield frame


def value(kind, words, word, strings):
    raw = words[word]
    if kind == "f":
        return struct.unpack("<f", struct.pack("<I", raw))[0]
    if kind == "d":
        return struct.unpack("<d", struct.pack("<2I", raw, words[word + 1]))[0]
    if kind == "s":
        return strings.get(raw, "?")
    return struct.unpack("<i", struct.pack("<I", raw))[0]


def ulps(kind, a, b):
    """The number of representable values between two floats."""
    size, code = (4, "i") if kind == "f" else (8, "q")
    def order(x):
        bits = struct.unpack("<" + code, struct.pack("<" + kind, x))[0]
        return bits if bits >= 0 else -(bits & ((1 << (size * 8 - 1)) - 1))
    return abs(order(a) - order(b))


def base_name(name):
    return name.split("[")[0]


class Deviation:
    """Everything that is known about one field that differed."""

    def __init__(self, where, kind, first):
        self.where, self.kind, self.first = where, kind, first
        self.count = 0
        self.largest = 0.0
        self.ulps = 0

    def add(self, a, b):
        self.count += 1
        if self.kind in "fd":
            difference = abs(a - b) if math.isfinite(a) and math.isfinite(b) else math.inf
            self.largest = max(self.largest, difference)
            self.ulps = max(self.ulps, ulps(self.kind, a, b))


class Result:
    def __init__(self):
        self.identical = True
        self.deviations = {}   # (class, field) -> Deviation, in order of appearance
        self.tolerated = {}
        self.traces = {}       # field -> Deviation, for traces that were asked the same
        self.first_trace = None
        self.other_traces = 0  # were asked something else, so they are a consequence
        self.stopped = None
        self.frames = self.different_frames = 0


def within(tolerance, kind, a, b, name):
    limit = tolerance.get(base_name(name))
    return limit is not None and kind in "fd" and abs(a - b) <= limit


def compare(data_a, data_b, tolerance=None):
    """Compares the state files of the reference (a) and the candidate (b)."""
    tolerance = tolerance or {}
    result = Result()
    if data_a == data_b:
        return result
    a, b = Frames(data_a), Frames(data_b)
    iterator_a, iterator_b = iter(a), iter(b)
    differing = {}  # block -> words that differ right now
    while True:
        frame_a, frame_b = next(iterator_a, None), next(iterator_b, None)
        if frame_a is None or frame_b is None:
            if frame_a is not frame_b:
                result.stopped = f"the {'reference' if frame_a is None else 'candidate'} ended first, after {result.frames} frames"
                result.identical = False
            break
        side, time, changed_a, traces_a, reset_a = frame_a
        if (side, time) != frame_b[:2]:
            result.stopped = (f"frame {result.frames} is a {SIDES[side]} frame at {time:.6f} in the reference, "
                              f"but a {SIDES[frame_b[0]]} frame at {frame_b[1]:.6f} in the candidate")
            result.identical = False
            break
        _, _, changed_b, traces_b, reset_b = frame_b
        if reset_a or reset_b:
            differing = {key: words for key, words in differing.items() if (key[0] >= CLIENT) != bool(side)}
        moment = f"{SIDES[side]} time {time:.4f}"
        result.frames += 1
        clean = compare_traces(a, b, traces_a, traces_b, moment, tolerance, result)

        for key in changed_a.keys() | changed_b.keys():
            words = changed_a.get(key, set()) | changed_b.get(key, set())
            block_a, block_b = a.blocks.get(key, {}), b.blocks.get(key, {})
            current = differing.setdefault(key, set())
            for word in words:
                if block_a.get(word, 0) != block_b.get(word, 0):
                    current.add(word)
                else:
                    current.discard(word)
            if not current:
                del differing[key]
        for key in sorted(differing):
            layout = a.layouts.get(key[0], {})
            block_a, block_b = Zeroed(a.blocks.get(key, {})), Zeroed(b.blocks.get(key, {}))
            for word in sorted(differing[key]):
                kind, name = layout.get(word, ("i", f"(unnamed word {word})"))
                if kind == "D":
                    kind, word = "d", word - 1
                    if word in differing[key]:
                        continue
                value_a, value_b = value(kind, block_a, word, a.strings), value(kind, block_b, word, b.strings)
                if kind == "s" and value_a == value_b:
                    continue
                accepted = within(tolerance, kind, value_a, value_b, name)
                group = result.tolerated if accepted else result.deviations
                field = (key[0], base_name(name))
                if field not in group:
                    where = CLASSES.get(key[0], "?") + ("" if key[0] % CLIENT in (GLOBALS, SCENE) else f" {key[1]}")
                    group[field] = Deviation(where, kind, (moment, name, value_a, value_b))
                group[field].add(value_a, value_b)
                if not accepted:
                    clean = False
        if not clean:
            result.different_frames += 1
            result.identical = False
    return result


class Zeroed(dict):
    """Words that were never written are zero."""

    def __missing__(self, key):
        return 0


def compare_traces(a, b, traces_a, traces_b, moment, tolerance, result):
    clean = True
    layout = a.layouts.get(TRACES, {})
    if traces_a == traces_b:
        return True
    questions = 4 * (1 + next((word for word, (_, name) in layout.items() if name == "extend"), 0))
    for index, (raw_a, raw_b) in enumerate(zip(traces_a, traces_b)):
        if raw_a == raw_b:
            continue
        if raw_a[:questions] != raw_b[:questions]:
            result.other_traces += 1
            clean = False
            continue
        words_a, words_b = array.array("I", raw_a), array.array("I", raw_b)
        seen = False
        for word, (kind, name) in layout.items():
            if kind == "D" or 4 * word < questions:
                continue
            width = 2 if kind == "d" else 1
            if words_a[word:word + width] == words_b[word:word + width]:
                continue
            value_a, value_b = value(kind, words_a, word, a.strings), value(kind, words_b, word, b.strings)
            if kind == "s" and value_a == value_b:
                continue
            if within(tolerance, kind, value_a, value_b, name):
                field = (TRACES, base_name(name))
                result.tolerated.setdefault(field, Deviation("trace", kind, (moment, name, value_a, value_b)))
                result.tolerated[field].add(value_a, value_b)
                continue
            seen = True
            field = base_name(name)
            if field not in result.traces:
                result.traces[field] = Deviation("trace", kind, (moment, name, value_a, value_b))
            result.traces[field].add(value_a, value_b)
        if seen:
            clean = False
            if not result.first_trace:
                asked = {name: value(kind, words_a, word, a.strings) for word, (kind, name) in layout.items()
                         if kind != "D" and 4 * word < questions}
                result.first_trace = (moment, index, asked)
    if len(traces_a) != len(traces_b):
        result.other_traces += abs(len(traces_a) - len(traces_b))
        clean = False
    return clean


def describe(result, limit=12):
    """Lines of text for a person."""
    if result.identical and not result.tolerated:
        return ["identical"]
    lines = []

    def show(deviations):
        for deviation in list(deviations.values())[:limit]:
            moment, name, a, b = deviation.first
            line = f"  {deviation.where} {name}: {a!r} became {b!r} at {moment}"
            if deviation.kind in "fd":
                line += f"; largest difference {deviation.largest:.6g}"
                if deviation.ulps < 1 << 20:  # says something about rounding only when small
                    line += f", {deviation.ulps} representable values"
            lines.append(line + f"; {deviation.count} times")
        if len(deviations) > limit:
            lines.append(f"  and {len(deviations) - limit} more fields")

    if result.stopped:
        lines.append(f"stopped comparing: {result.stopped}")
    if not result.identical:
        lines.append(f"{result.different_frames} of {result.frames} frames differ")
    if result.traces:
        moment, index, asked = result.first_trace
        lines.append(f"the same trace gave another answer, first at {moment}, trace {index}:")
        vector = lambda name: "(" + " ".join(f"{asked[f'{name}[{i}]']:.9g}" for i in range(3)) + ")"
        lines.append(f"  from {vector('start')} to {vector('end')}, box {vector('mins')} {vector('maxs')}, "
                     f"type {asked['movetype']}, ignoring entity {asked['passedict']}")
        show(result.traces)
    if result.other_traces:
        lines.append(f"{result.other_traces} traces had no counterpart, a consequence of earlier differences")
    if result.deviations:
        lines.append("state, in the order in which it started to differ:")
        show(result.deviations)
    if result.tolerated:
        lines.append("differences within the given tolerance:")
        show(result.tolerated)
    return lines
