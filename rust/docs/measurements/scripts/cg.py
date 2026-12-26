# callers of library code and inclusive phases, from the call-stack runs
import sys,re,collections,subprocess,json,os
import an
import bisect
PH=[('Server',['SV_Frame']),('Sound',['S_Update','S_Update_']),('Client: interface and script drawing',['DrawQ_','CL_VM_UpdateView_x']),('Client',['CL_Frame','CL_UpdateScreen'])]
viaM=collections.defaultdict(collections.Counter);allx=collections.defaultdict(collections.Counter)
tot=collections.Counter();who=collections.Counter();ph=collections.Counter();incl=collections.Counter()
for run in sys.argv[1:]:
    p=subprocess.Popen([an.P,'script','-i',f'out/{run}/perf.data','--no-inline','-F','comm,ip,sym,dso'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,errors='replace')
    base=None;stack=[];res=[]
    q=subprocess.run([an.P,'script','-i',f'out/{run}/perf.data','--show-mmap-events','--no-inline','-F','comm,ip'],capture_output=True,text=True,errors='replace').stdout
    for m in re.finditer(r'\[(0x[0-9a-f]+)\(0x[0-9a-f]+\) @ (0x[0-9a-f]+|0) .*r-xp (\S+)',q):
        if m[3]==an.EX: base=int(m[1],16)-int(m[2],16); break
    for l in p.stdout:
        l=l.rstrip('\n')
        if not l:
            if stack: res.append(stack)
            stack=[];continue
        m=re.match(r'\s+([0-9a-f]+) (.*) \((.*?)\)$',l)
        if m: stack.append((int(m[1],16),re.sub(r'\+0x.*','',m[2]),m[3]))
    if stack: res.append(stack)
    ad={}
    for s in res:
        for i,f in enumerate(s):
            if f[2]==an.EX: ad[id(s)]=(f[0]-base-(1 if i else 0),i); break
    an.symbolize({a for a,_ in ad.values()})
    n=len(res)
    for s in res:
        names={f[1] for f in s if f[2]==an.EX}
        w0=100/n; w=w0/len(sys.argv[1:])
        for x in names: incl[x]+=w
        incl['~root ok' if 'main' in names or 'Host_Main' in names else '~truncated']+=w
        if s[0][2]!=an.EX:
            e=an.ext(s[0][2],s[0][1])
            if e in('libc','libm','kernel'):
                for f in s[1:]:
                    if f[2]==an.EX: break
                    if an.ext(f[2],f[1])=='Mesa OpenGL': viaM[run][(e,s[0][1])]+=w0; e+=' inside Mesa'; break
                else: pass
            allx[run][(e.split(' ')[0],s[0][1])]+=w0
            if id(s) in ad:
                k,sub,f,fl=an.cls(ad[id(s)][0]); who[(e,k,sub,f[:70])]+=w; tot[(e,k)]+=w
            else: tot[(e,'no engine frame')]+=w
json.dump(dict(who=[[*k,v] for k,v in who.items()],tot=[[*k,v] for k,v in tot.items()],incl=dict(incl),viaM={r:[[*k,v] for k,v in c.items()] for r,c in viaM.items()},allx={r:[[*k,v] for k,v in c.items()] for r,c in allx.items()}),open('out/cg.json','w'))
for k,v in sorted(tot.items(),key=lambda x:-x[1])[:25]: print('%.2f'%v,k)
print()
for k,v in who.most_common(32): print('%.2f'%v,k)
print()
for k,v in incl.most_common(75): print('%.2f'%v,k)
