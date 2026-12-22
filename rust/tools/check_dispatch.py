#!/usr/bin/env python3
"""Compare opcode_e (pr_comp.h) with the computed-goto table (prvm_execprogram.h/prvm_exec.c).
usage: check_dispatch.py SRC_DIR"""
import re, sys
s = sys.argv[1]
strip = lambda t: re.sub(r'//[^\n]*|/\*.*?\*/', '', t, flags=re.S)
en = strip(re.search(r'enum opcode_e\s*\{(.*?)\n\}', open(f'{s}/pr_comp.h').read(), re.S)[1])
enum = {n: int(v) for n, v in re.findall(r'(OP_\w+)\s*=\s*(\d+)', en) if n != 'OP_NUMREALOPS'}
for f in ('prvm_exec.c', 'prvm_execprogram.h'):
    m = re.search(r'dispatchtable\[\]\s*=\s*\{(.*?)\};', open(f'{s}/{f}').read(), re.S)
    if m: break
tab = [x.strip() for x in strip(m[1]).split(',') if x.strip()]
pos = {x[len('&&handle_'):]: i for i, x in enumerate(tab) if x != 'NULL'}
print(f'table in {f}: {len(tab)} slots, {len(pos)} handlers; enum: {len(enum)} opcodes, max {max(enum.values())}')
print('handlers without enum:', sorted(set(pos) - set(enum)), 'enum without handler:', sorted(set(enum) - set(pos)))
bad = [(n, v, pos.get(n), tab[v] if v < len(tab) else 'PAST END') for n, v in enum.items() if pos.get(n) != v]
print(len(bad), 'opcodes dispatch to the wrong slot')
for n, v, p, t in bad: print(f'  {n} = {v}: handler at {p}; slot {v} holds {t}')
