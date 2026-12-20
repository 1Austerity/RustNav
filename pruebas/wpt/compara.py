"""compara.py ANTES DESPUES — cambios de resultado, prueba a prueba."""
import json,sys
L=lambda f:{(d:=json.loads(l))['u']:d for l in open(f,encoding='utf8')}
a,b=L(sys.argv[1]),L(sys.argv[2])
ok=lambda r:r['s'].startswith('OK') and r['t'] and all(x[1]=='PASS' for x in r['t'])
n=lambda r:sum(x[1]=='PASS' for x in r['t'])
print(len(a),len(b),'pasan',sum(map(ok,a.values())),'->',sum(map(ok,b.values())),'| casos',sum(map(n,a.values())),'->',sum(map(n,b.values())))
for e in('CAIDA','COLGADO','LIMITE'): print(e,*(sum(r['s']==e for r in x.values()) for x in(a,b)))
for u in a:
    if u in b and (ok(a[u])!=ok(b[u]) or n(a[u])!=n(b[u]) or {a[u]['s'],b[u]['s']}&{'CAIDA','COLGADO'}): print('PEOR ' if n(b[u])<n(a[u]) or ok(a[u])>ok(b[u]) else 'MEJOR' if n(b[u])>n(a[u]) else 'IGUAL',u,a[u]['s'][:20],n(a[u]),'->',b[u]['s'][:20],n(b[u]),'/',len(b[u]['t']))
