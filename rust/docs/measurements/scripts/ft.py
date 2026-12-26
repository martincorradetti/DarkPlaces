import os,array,glob,re,statistics as st
O=os.environ['X']+'/out/'
R={}
for d in glob.glob(O+'ft-*'):
    m=re.match(r'ft-(\w+)_(rust|c)_(\d)$',d[len(O):])
    try:
        t0=float(open(d+'/t0').read());t1=float(open(d+'/t1').read())
        r=re.search(r'frames (\d+) in ([\d.]+) s; cpu ticks (\d+)',open(d+'/rate').read())
        mem=re.search(r'VmHWM:\s+(\d+)',open(d+'/mem').read())
        a=[x for x in array.array('Q',open(d+'/frames.t','rb').read()) if x]
    except (OSError,ValueError) as e: print('skip',d[len(O):],e); continue
    ready=int(re.search(r'after (\d+)',open(d+'/ready').read())[1])
    if m[1]=='demo':
        q=re.findall(rb'(\d+) frames ([0-9.]+) seconds',open(d+'/log','rb').read())
        if not q: print('no demo result',d); continue
        a=a[-int(q[-1][0])-1:]; cpu=0
    else:
        # the measured time: the last frames counted before the end
        n=int(r[1]); e=len(a)
        a=a[max(0,e-n-1):]; cpu=int(r[3])*10/n
    f=sorted((y-x)/1e6 for x,y in zip(a,a[1:])); p=lambda q:f[int(q*(len(f)-1))]
    R.setdefault(m[1],{}).setdefault(m[2],[]).append((sum(f)/len(f),p(.5),p(.99),p(.999),f[-1],cpu,int(mem[1])/1024 if mem else 0,ready/1000,len(f)))
H='average median 99% 99.9% max cpu/frame memMB load_s frames'.split()
for s in ('demo','dm','cts','ctf'):
    print(s,H)
    for v in ('c','rust'):
        x=R.get(s,{}).get(v)
        if x: print('  %-7s n=%d '%(v,len(x)),' '.join('%.3f[%.2f-%.2f]'%(st.median(c),min(c),max(c)) for c in zip(*x)))
