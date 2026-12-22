#!/usr/bin/env python3
"""Cross-check the static cvar/command inventory against a console log of `cvarlist` + `cmdlist`.
usage: runtime_diff.py DATA_DIR LOG..."""
import csv, re, sys
d = sys.argv[1]
st = lambda f: {r['name'] for r in csv.DictReader(open(f'{d}/{f}'))}
cv, cm = st('cvars.csv'), st('commands.csv')
allcv, allcm = set(), set()
for p in sys.argv[2:]:
    a, c, al, seen, n = set(), set(), set(), False, None
    for l in open(p, errors='replace'):
        if m := re.match(r'(\d+) cvar\(s\)', l): seen, n = True, int(m[1]); continue
        if not seen:
            if m := re.match(r'(\S+)( \(alias of \S+\))? is "', l): (al if m[2] else a).add(m[1])
        elif m := re.match(r'(\S+) : ', l): c.add(m[1])
    print(f'{p}: engine reports {n}; parsed {len(a)} cvars + {len(al)} aliases, {len(c)} commands')
    print('  runtime cvars missing from static table:', sorted(a - cv)); print('  runtime commands missing:', sorted(c - cm))
    allcv |= a; allcm |= c
print('static cvars never seen at runtime:', len(cv - allcv), sorted(cv - allcv))
print('static commands never seen at runtime:', len(cm - allcm), sorted(cm - allcm))
