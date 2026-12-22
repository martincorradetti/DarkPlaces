#!/usr/bin/env python3
"""Static inventory of a DarkPlaces source tree and its compiled objects.

usage: analyze.py SRC_DIR SDL_OBJ_DIR SV_OBJ_DIR OUT_DIR
Regenerates every table under analysis/data. Reads the C tree, never executes it.
"""
import collections, csv, json, os, re, subprocess, sys
src, sdl, sv, out = sys.argv[1:5]

SUB = {
 'math': 'mathlib matrixlib curves polygon convex fractalnoise bih com_list qtypes',
 'base': 'common com_crc16 com_infostring com_msg com_game utf8lib filematch zone builddate darkplaces quakedef qdefs mdfour hmac '
         'cmd cvar console host',
 'platform': 'sys_null sys_sdl sys_shared sys_wasm sys thread thread_null thread_pthread thread_sdl thread_win taskqueue timing '
         'vid vid_null vid_sdl vid_shared resource cd_shared cdaudio',
 'filesystem': 'fs wad vpk',
 'image': 'image image_png jpeg palette',
 'model': 'model_alias model_brush model_shared model_sprite model_dpmodel model_hlmdl model_iqm model_psk model_q1bsp model_q2bsp '
          'model_q3bsp model_vbsp model_zymotic modelgen spritegn bspfile mod_skeletal_animatevertices_generic '
          'mod_skeletal_animatevertices_sse portals',
 'collision-physics': 'collision world phys sv_phys sv_move cl_collision pmove',
 'render': 'gl_backend gl_draw gl_rmain gl_rsurf gl_textures glquake r_explosion r_lightning r_modules r_qshader r_shadow r_sky '
           'r_sprites r_stats r_textures render shader_glsl meshqueue svbsp draw ft2 ft2_defs ft2_fontdefs lhfont',
 'audio': 'snd_main snd_mem snd_mix snd_null snd_ogg snd_sdl snd_wav snd_xmp sound',
 'script-vm': 'prvm_cmds prvm_edict prvm_exec prvm_execprogram prvm_offsets progsvm pr_comp progs progdefs clprogdefs mprogdefs '
              'svvm_cmds clvm_cmds mvm_cmds csprogs',
 'network': 'netconn lhnet protocol crypto crypto-keygen-standalone libcurl com_ents com_ents4',
 'server': 'server sv_ccmds sv_demo sv_ents sv_ents4 sv_ents5 sv_ents_csqc sv_ents_nq sv_main sv_save sv_send sv_user',
 'client': 'client cl_cmd cl_demo cl_ents cl_ents4 cl_ents5 cl_ents_nq cl_ents_qw cl_input cl_main cl_parse cl_particles cl_screen '
           'screen view input keys menu sbar qstats',
 'video-capture': 'cl_video cl_video_jamdecode cl_video_libavw av_backend_libav dpvsimpledecode cap cap_avi cap_ogg',
}
owner = {f: s for s, fs in SUB.items() for f in fs.split()}
files = sorted(f for f in os.listdir(src) if f.endswith(('.c', '.h')))
missing = [f for f in files if f[:-2] not in owner]
assert not missing, missing
read = lambda f: open(os.path.join(src, f), encoding='utf-8', errors='replace').read()
text = {f: read(f) for f in files}

def strip(t):
    pat = r'//[^\n]*|/\*.*?\*/|("(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\')'
    return re.sub(pat, lambda m: m.group(1) or '\n' * m.group(0).count('\n') or ' ', t, flags=re.S)
code = {f: strip(t) for f, t in text.items()}

def table(name, header, rows):
    with open(os.path.join(out, name), 'w', newline='') as fh:
        w = csv.writer(fh, lineterminator='\n'); w.writerow(header); w.writerows(rows)

tags = collections.Counter()
p = subprocess.run(['ctags', '--languages=C', '--langmap=C:.c.h', '--kinds-C=f', '-x', *files], cwd=src, capture_output=True, text=True, check=True)
for l in p.stdout.splitlines():
    m = re.match(r'.*?\s(?:function)\s+\d+\s+(\S+)', l); tags[m.group(1)] += 1
table('files.csv', ['file', 'subsystem', 'lines', 'code_lines', 'functions'],
      [(f, owner[f[:-2]], text[f].count('\n'), sum(1 for l in code[f].split('\n') if l.strip()), tags[f]) for f in files])

# ---- linker-level dependency graph -------------------------------------------------
def graph(d):
    defs, und = {}, {}
    for o in sorted(x for x in os.listdir(d) if x.endswith('.o')):
        und[o[:-2]] = set()
        for l in subprocess.run(['nm', os.path.join(d, o)], capture_output=True, text=True, check=True).stdout.splitlines():
            t, n = l.split()[-2:]
            if t == 'U': und[o[:-2]].add(n)
            elif t in 'TDBRVWC': defs.setdefault(n, o[:-2])
    e = collections.defaultdict(set)
    for o, us in und.items():
        for u in us:
            if u in defs and defs[u] != o: e[o, defs[u]].add(u)
    return sorted(und), e
def sccs(nodes, edges):
    adj = collections.defaultdict(list)
    for a, b in edges: adj[a].append(b)
    idx, low, st, on, res = {}, {}, [], set(), []
    sys.setrecursionlimit(10000)
    def go(v):
        idx[v] = low[v] = len(idx); st.append(v); on.add(v)
        for w in adj[v]:
            if w not in idx: go(w); low[v] = min(low[v], low[w])
            elif w in on: low[v] = min(low[v], idx[w])
        if low[v] == idx[v]:
            c = []
            while True:
                w = st.pop(); on.discard(w); c.append(w)
                if w == v: break
            res.append(sorted(c))
    for v in nodes:
        if v not in idx: go(v)
    return sorted(res, key=len, reverse=True)
summary = {}
for label, d in (('sdl', sdl), ('dedicated', sv)):
    nodes, e = graph(d); cs = sccs(nodes, e)
    summary[label] = {'objects': len(nodes), 'edges': len(e), 'cyclic_components': [c for c in cs if len(c) > 1],
                      'acyclic_objects': sorted(c[0] for c in cs if len(c) == 1)}
    table(f'object_deps_{label}.csv', ['from', 'to', 'symbols', 'names'], [(a, b, len(s), ' '.join(sorted(s))) for (a, b), s in sorted(e.items())])
    if label == 'sdl':
        se = collections.defaultdict(set)
        for (a, b), s in e.items():
            if owner[a] != owner[b]: se[owner[a], owner[b]] |= s
        table('subsystem_deps.csv', ['from', 'to', 'symbols', 'names'], [(a, b, len(s), ' '.join(sorted(s))) for (a, b), s in sorted(se.items())])
        summary['fan_in'] = sorted(collections.Counter(b for a, b in e).items(), key=lambda x: (-x[1], x[0]))

# ---- compatibility surface ----------------------------------------------------------
S = r'"(?:\\.|[^"\\])*"'
cv = []
for f in files:
    for m in re.finditer(r'cvar_t\s+(\w+)\s*(\[[^\]]*\])?\s*=\s*\{', code[f]):
        dep, i, instr = 1, m.end(), False
        while dep:
            ch = code[f][i]
            if instr: 
                if ch == '\\': i += 1
                elif ch == '"': instr = False
            elif ch == '"': instr = True
            elif ch in '{}': dep += 1 if ch == '{' else -1
            i += 1
        body = code[f][m.end():i - 1]
        items = re.findall(r'([A-Z][A-Z0-9_ |]*?)\s*,\s*(' + S + r')\s*,\s*(' + S + r'|\w+)', body)
        for fl, n, v in items: cv.append((n.strip('"'), v.strip('"'), fl.replace(' ', ''), f))
        if not items: print('unparsed cvar', f, m.group(1), body[:80].replace('\n', ' '), file=sys.stderr)
table('cvars.csv', ['name', 'default', 'flags', 'file'], sorted(cv))
cm = sorted({(m.group(2), re.sub(r'\s', '', m.group(1)), f) for f in files
             for m in re.finditer(r'Cmd_AddCommand\s*\(\s*([^,]+),\s*"([^"]+)"', code[f])})
table('commands.csv', ['name', 'flags', 'file'], cm)
bi = []
for vm, f in (('server', 'svvm_cmds.c'), ('client', 'clvm_cmds.c'), ('menu', 'mvm_cmds.c')):
    b = re.search(r'prvm_builtin_t vm_\w+_builtins\[\]\s*=\s*\{(.*?)\n\};', code[f], re.S).group(1)
    b = re.sub(r'^\s*#.*$', '', b, flags=re.M)
    for n, name in enumerate(x.strip() for x in b.split(',') if x.strip()):
        if name != 'NULL': bi.append((vm, n, name))
    summary[f'{vm}_builtin_slots'] = n + 1
table('builtins.csv', ['vm', 'number', 'c_function'], bi)
ops = [(int(v), n) for n, v in re.findall(r'\b(OP_\w+)\s*=\s*(\d+)', re.search(r'enum opcode_e\s*\{(.*?)\n\}', code['pr_comp.h'], re.S).group(1)) if n != 'OP_NUMREALOPS']
table('opcodes.csv', ['number', 'name'], ops)
exts = sorted(set(re.findall(r'"([A-Z0-9]+_[A-Z0-9_a-z]+) ?"', re.search(r'vm_sv_extensions\[\]\s*=\s*\{(.*?)\n\};', code['svvm_cmds.c'], re.S).group(1))))
table('extensions.csv', ['name'], [(e,) for e in exts])
summary.update(cvars=len({c[0] for c in cv}), commands=len({c[0] for c in cm}), opcodes=len(ops), extensions=len(exts),
    builtins=dict(collections.Counter(b[0] for b in bi)), distinct_builtin_functions=len({b[2] for b in bi}),
    files=len(files), lines=sum(t.count('\n') for t in text.values()), functions=sum(tags.values()))
json.dump(summary, open(os.path.join(out, 'summary.json'), 'w'), indent=1)
