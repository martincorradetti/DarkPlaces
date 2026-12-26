import re,sys,collections
t=re.sub(r'\x1b\[[0-9;]*m','',open(sys.argv[1],errors='replace').read())
U=dict(B=1,KB=1024,MB=2**20,GB=2**30,TB=2**40)
def snap(x):
    d={}
    for m in re.finditer(r'^\s+([\d.]+) (B|KB|MB|GB)\s+(\d+)\s+[\d.]+ (?:B|KB|MB|GB)\s+(\d+)\s+([\d.]+) (B|KB|MB|GB|TB)\s+(\S+(?: s| ms| min| h)?)\s+(\S+(?: s| ms| min| h)?)\s+(\S+\.(?:c|rs|h):\d+)',x,re.M):
        d[m[9]]=(float(m[1])*U[m[2]],int(m[3]),int(m[4]),float(m[5])*U[m[6]],m[7],m[8])
    return d
S={}
parts=re.split(r'^MARK (\w+) *$',t,flags=re.M)
for n,x in zip(parts[1::2],parts[2::2]): S[n]=snap(x)
print({k:len(v) for k,v in S.items()})
f=lambda p:p.split(':')[0]
last=S[list(S)[-1]]; 
# per file: size at its highest of all marks, blocks and bytes ever, blocks and bytes in play per second
play=[('dm0','dm1',60),('ctf0','ctf1',40),('cts0','cts1',30)]
R=collections.defaultdict(lambda:[0,0,0,0,0,0])
for n,s in S.items():
    c=collections.Counter()
    for p,v in s.items(): c[f(p)]+=v[0]
    for k,v in c.items(): R[k][0]=max(R[k][0],v)
for p,v in last.items(): R[f(p)][1]+=v[2]; R[f(p)][2]+=v[3]
for a,b,sec in play:
    if a in S and b in S:
        for p,v in S[b].items():
            o=S[a].get(p,(0,0,0,0)); R[f(p)][3]+=v[2]-o[2]; R[f(p)][4]+=v[3]-o[3]
tot=sum(s for a,b,s in play if b in S)
for key,name in ((0,'highest size'),(2,'bytes ever'),(1,'blocks ever'),(3,'blocks in play')):
    print('---',name)
    for k,v in sorted(R.items(),key=lambda x:-x[1][key])[:18]:
        print('%-26s size %8.1f MB  ever %8d blocks %9.1f MB  in play %8.1f blocks/s %9.1f KB/s'%(k,v[0]/2**20,v[1],v[2]/2**20,v[3]/tot,v[4]/1024/tot))
