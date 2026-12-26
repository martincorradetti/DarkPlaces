# an.py RUN... : classify samples; writes out/agg.json
import glob,subprocess,sys,re,collections,json,csv,pickle,os
P=os.environ.get('PERF') or sorted(glob.glob('/usr/lib/linux-tools-*/perf'))[-1]; EX=os.environ['EX']
SUB={r['file']:r['subsystem'] for r in csv.DictReader(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'../../analysis/data/files.csv')))}
CR={'dp_math':'math','dp_geometry':'math','dp_collision':'collision-physics','dp_physics':'collision-physics','dp_audio':'audio','dp_render':'render','dp_model':'model','dp_net':'network','dp_text':'base','dp_tasks':'base','dp_hash':'base','dp_image':'image','dp_file':'filesystem','dp_memory':SUB['zone.c'],'dp_script':'script-vm'}
HELP={'lanes.rs':'model','mod_skeletal.rs':'model','model.rs':'model','program.rs':'script-vm','client.rs':'client','server.rs':'server','message.rs':'network','database.rs':'network','database4.rs':'network','sound.rs':'audio','demo.rs':'client','file.rs':'filesystem'}
def OWN(p):
    # subsystem of a file of dp-ffi: the C file whose name it starts with, also for parts such as model_brush_bsp.rs
    p=p.split('/')[0].removesuffix('.rs')
    while p:
        if p+'.c' in SUB: return SUB[p+'.c']
        p=p.rpartition('_')[0]
HELP.update({'builtin.rs':'script-vm','drawn.rs':'model','skins.rs':'model','poses.rs':'model','loading.rs':'model','bih.rs':'collision-physics','polygon.rs':'math','portals.rs':'model','phys.rs':'collision-physics','pool.rs':SUB['zone.c'],'text_list.rs':'base','library.rs':'base','waiting.rs':'base','recording.rs':'client','vorbis.rs':'audio','protocol.rs':'network'})
def BR(f): return 'server' if 'SV' in f or 'Server' in f else 'audio' if 'Snd' in f or 'SDL' in f else 'client' if 'CL' in f or 'Client' in f else 'base'
def load(run):
    base=None; c=collections.Counter()
    p=subprocess.Popen([P,'script','-i',f'out/{run}/perf.data','--show-mmap-events','-F','comm,ip,sym,dso'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,errors='replace')
    for l in p.stdout:
        if 'PERF_RECORD_MMAP' in l:
            m=re.search(r'\[(0x[0-9a-f]+)\(0x[0-9a-f]+\) @ (0x[0-9a-f]+|0) .*r-xp (\S+)',l)
            if m and m[3]==EX: base=int(m[1],16)-int(m[2],16)
            continue
        m=re.match(r'\s*(.*?)\s+([0-9a-f]+) (.*) \((.*?)\)$',l)
        if not m: continue
        com,ip,sym,dso=m.groups()
        if dso==EX: c[(com,'E',int(ip,16)-base)]+=1
        else: c[(com,dso,re.sub(r'\+0x.*','',sym))]+=1
    return c
CACHE="out/symbols.pkl"; sy=pickle.load(open(CACHE,"rb")) if os.path.exists(CACHE) else {}
def symbolize(addrs):
    need=[a for a in addrs if a not in sy]
    if not need: return
    r=subprocess.run(['llvm-symbolizer','-e',EX,'--output-style=JSON','-i','-f=linkage'],input='\n'.join(hex(a) for a in need),capture_output=True,text=True)
    for a,l in zip(need,r.stdout.splitlines()):
        sy[a]=[(f['FunctionName'],f['FileName'],f['Line']) for f in json.loads(l)['Symbol']]
    pickle.dump(sy,open(CACHE,'wb'))
nm=[]
for l in subprocess.run(['nm','-n','-S',EX],capture_output=True,text=True).stdout.splitlines():
    q=l.split()
    if len(q)==4 and q[2] in 'tTwW': nm.append((int(q[0],16),int(q[1],16),q[3]))
import bisect; st=[n[0] for n in nm]
def phys(a):
    i=bisect.bisect_right(st,a)-1
    return nm[i][2] if i>=0 and a<nm[i][0]+nm[i][1] else '?'
def cls(a):
    """(kind, subsystem, leaf function, file) of the innermost frame that is not Rust's standard library"""
    fr=sy.get(a) or []
    for f,file,line in fr:
        m=re.search(r'rust/crates/([^/]+)/src/(.*)$',file)
        if m:
            cr=m[1].replace('-','_')
            if cr=='dp_ffi':
                s=OWN(m[2]) if m[2] not in HELP else None
                if not s:   # shared helper: use the entry point it is inlined in, else what it wraps
                    for g,fl,_ in fr:
                        k=re.search(r'dp-ffi/src/(.*)$',fl)
                        if k and k[1] not in HELP and OWN(k[1]): s=OWN(k[1]); break
                return 'Rust FFI',s or HELP.get(m[2],'base'),f,m[1]+'/'+m[2]
            s=CR[cr]
            for g,fl,_ in fr:   # refine by the entry point it is inlined in
                k=re.search(r'dp-ffi/src/(\w+)\.rs',fl)
                if k and cr=='dp_net' and k[1]+'.c' in SUB: s=SUB[k[1]+'.c']
            return 'Rust logic',s,f,m[1]+'/'+m[2]
        if re.search(r'rust/bridge\w*\.c',file): return 'Rust FFI',BR(f),f,os.path.basename(file)
        if '/rustc/' in file or 'rustlib' in file or 'library/' in file or '.cargo' in file: continue
        b=os.path.basename(file)
        if b in SUB: return 'C',SUB[b],f,b
        if b.endswith(('.c','.h')) and os.path.dirname(file) in ('',os.environ.get('SRC','')): return 'C','other',f,b
    n=phys(a)
    if fr and any('rustc' in x[1] or 'library/' in x[1] for x in fr): return 'Rust logic','rust-std',fr[0][0],'rust std'
    return '?', '?',n,'?'
def ext(d,s):
    b=os.path.basename(d)
    if 'kernel' in d or d.startswith('[') and 'vdso' not in d and 'unknown' not in d: return 'kernel'
    if re.match(r'lib(gallium|GL|LLVM|EGL|glapi|drm)',b): return 'Mesa OpenGL'
    if b.startswith('libc.'): return 'libc'
    if b.startswith('libm.'): return 'libm'
    if b.startswith('libSDL'): return 'SDL'
    if re.match(r'lib(X|xcb)',b): return 'X11'
    if re.match(r'lib(vorbis|ogg|theora)',b): return 'Ogg/Vorbis'
    if 'freetype' in b: return 'FreeType'
    if 'perf-' in d or 'unknown' in d or d.startswith('//anon') or 'anon' in d or 'memfd' in d: return 'JIT/unknown'
    return b
if __name__=='__main__':
    out={}
    for run in sys.argv[1:]:
        c=load(run); symbolize([k[2] for k in c if k[1]=='E'])
        t=sum(c.values()); K=collections.Counter();S=collections.Counter();F=collections.Counter();L=collections.Counter();FK=collections.Counter()
        for (com,d,x),n in c.items():
            if d=='E':
                k,s,f,fl=cls(x); ph=phys(x)
            else: k,s,f,fl='External',ext(d,x),x,os.path.basename(d); ph=x if x!='[unknown]' else '['+s+']'
            K[k]+=n;S[(k,s)]+=n;L[(k,s,f,fl)]+=n;F[ph if d=='E' else ph+' @'+s]+=n;FK[(ph if d=='E' else ph+' @'+s,k)]+=n
        out[run]=dict(total=t,K=dict(K),S=[[*k,v] for k,v in S.items()],F=dict(F),L=[[*k,v] for k,v in L.items()],FK=[[*k,v] for k,v in FK.items()])
        print(run,t,{k:round(100*v/t,2) for k,v in K.most_common()})
    json.dump(out,open(__import__('os').environ.get('AGG','out/agg.json'),'w'))
