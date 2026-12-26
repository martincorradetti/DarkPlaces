import json,collections,re,subprocess,csv,sys
o=json.load(open('out/agg.json')); g=json.load(open('out/cg.json'))
sc=['demo','dm','ctf','cts']; C=collections.Counter
def ratio(s,lib,sym):   # share of a library function's time spent inside Mesa, from the call-stack run
    a=sum(v for l,f,v in g['allx'].get(s+'_g',[]) if l==lib and f==sym); m=sum(v for l,f,v in g['viaM'].get(s+'_g',[]) if l==lib and f==sym)
    return m/a if a else 0
res={}
for s in sc:
  for r in (s+'_1',s+'_2'):
    d=o[r];T=d['total'];K=C();S=C();F=C();mesa=0
    # function table: physical symbol; libs handled with the ratio
    lib=C()
    for a,b,f,fl,v in d['L']:
        if a=='External':
            if b=='Mesa OpenGL': mesa+=v; continue
            q=ratio(s,b,f) if b in('libc','libm','kernel') else 0
            mesa+=v*q; v*=1-q; lib[f+' @'+b]+=v
        if a=='?': a='C';b='other'
        K[a]+=v;S[(a,b)]+=v
    for f,v in d['F'].items():
        if ' @' in f:
            if f in lib: F[f]=lib[f]
        else: F[f]+=v
    N=T-mesa
    res[r]=dict(mesa=100*mesa/T,K={k:100*v/N for k,v in K.items()},Kall={k:100*v/T for k,v in K.items()},S={k:100*v/N for k,v in S.items()},F={k:100*v/N for k,v in F.items()},FK=d['FK'],N=N,T=T)
def avg(fn,rs): return sum(fn(res[r]) for r in rs)/len(rs)
runs=[s+i for s in sc for i in('_1','_2')]
print('run  mesa%  | without mesa: logic ffi C ext | of all')
for r in runs+['~']+sc+['ALL']:
    if r=='~': continue
    rs=[r] if r in res else runs if r=='ALL' else [r+'_1',r+'_2']
    print(r,'%.1f'%avg(lambda x:x['mesa'],rs),' '.join('%.2f'%avg(lambda x:x['K'].get(k,0),rs) for k in('Rust logic','Rust FFI','C','External')),'|',' '.join('%.2f'%avg(lambda x:x['Kall'].get(k,0),rs) for k in('Rust logic','Rust FFI','C','External')))
subs=sorted({k[1] for x in res.values() for k in x['S'] if k[0]!='External'}); rows=[]
for b in subs: rows.append((b,*[avg(lambda x:x['S'].get((k,b),0),runs) for k in('Rust logic','Rust FFI','C')]))
rows.sort(key=lambda r:-sum(r[1:]))
print(); w=csv.writer(open('out/subsystems.csv','w')); w.writerow(['subsystem','rust_logic','rust_ffi','c']+[f'total_{s}' for s in sc])
for r in rows:
    per=[avg(lambda x:sum(x['S'].get((k,r[0]),0) for k in('Rust logic','Rust FFI','C')),[s+'_1',s+'_2']) for s in sc]
    w.writerow([r[0]]+['%.3f'%x for x in (*r[1:],*per)]); print('| %s | %.2f | %.2f | %.2f | %.2f | '%(r[0],*r[1:],sum(r[1:])),'%d%%'%(100*(r[1]+r[2])/max(sum(r[1:]),1e-9)),' '.join('%.1f'%x for x in per))
ext=sorted({k[1] for x in res.values() for k in x['S'] if k[0]=='External'},key=lambda b:-avg(lambda x:x['S'].get(('External',b),0),runs))
print({b:round(avg(lambda x:x['S'].get(('External',b),0),runs),2) for b in ext})
F=C(); kind=collections.defaultdict(C)
for r in runs:
    for f,v in res[r]['F'].items(): F[f]+=v/len(runs)
    for f,k,v in res[r]['FK']: kind[f][k]+=v/res[r]['N']*100/len(runs)
dem=lambda f: subprocess.run(['c++filt',f],capture_output=True,text=True).stdout.strip()
w=csv.writer(open('out/functions.csv','w')); w.writerow(['rank','function','symbol','percent','rust_logic','rust_ffi','c','external']+sc)
print()
rk=0;rust=0
for i,(f,v) in enumerate(F.most_common(400)):
    n=f.split(' @')[0]; k=kind[f]; per=[avg(lambda x:x['F'].get(f,0),[s+'_1',s+'_2']) for s in sc]
    dn=dem(n) if n.startswith('_R') else n
    w.writerow([i+1,dn,f,'%.3f'%v]+['%.3f'%k.get(q,0) for q in('Rust logic','Rust FFI','C','External')]+['%.3f'%x for x in per])
    isr=k['Rust logic']+k['Rust FFI']>0.5*v and '@' not in f
    if i<32 or (isr and rust<14): rust+=isr; print(i+1,'%.2f'%v,dn[:120],('@'+f.split(' @')[1]) if ' @' in f else '',{a:round(b,2) for a,b in k.items()},' '.join('%.2f'%x for x in per))
