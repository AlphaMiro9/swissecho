import json,sys,math
src,out=sys.argv[1:3]
def rings(g):
    return [p[0] for p in (g['coordinates'] if g['type']=='MultiPolygon' else [g['coordinates']])]
def simplify(p,eps):
    # Douglas-Peucker, iterativ
    keep={0,len(p)-1}; st=[(0,len(p)-1)]
    while st:
        a,b=st.pop()
        (x1,y1),(x2,y2)=p[a],p[b]; dx,dy=(x2-x1)*.68,y2-y1; L=math.hypot(dx,dy); m=0;k=None
        for i in range(a+1,b):
            px,py=(p[i][0]-x1)*.68,p[i][1]-y1
            d=abs(px*dy-py*dx)/L if L>1e-9 else math.hypot(px,py)
            if d>m: m,k=d,i
        if m>eps: keep.add(k); st+=[(a,k),(k,b)]
    return [p[i] for i in sorted(keep)]
def line(r): return ' '.join('%.4f,%.4f'%(x,y) for x,y in r)
adm=json.load(open(src+'/ne_10m_admin_1_states_provinces.geojson'))
ch=[f for f in adm['features'] if f['properties'].get('iso_a2')=='CH' or f['properties'].get('adm0_a3')=='CHE']
rows=[]; edges={}
for f in ch:
    code=f['properties']['iso_3166_2'].split('-')[-1]
    for r in rings(f['geometry']):
        r=[(round(x,5),round(y,5)) for x,y,*_ in r]
        for a,b in zip(r,r[1:]): edges[(a,b)]=edges.get((a,b),0)+1
# Aussengrenze: Kanten, die nur ein Kanton hat
outer={}
for (a,b) in edges:
    if (b,a) not in edges: outer.setdefault(a,[]).append(b)
loops=[]
while outer:
    s=next(iter(outer)); r=[s]; c=s
    while c in outer:
        n=outer[c].pop()
        if not outer[c]: del outer[c]
        r.append(n); c=n
        if c==s: break
    loops.append((r[0]==r[-1],len(r),r))
loops.sort(key=lambda l:-l[1])
# Kantonsgrenzen im Landesinnern: jede Linie nur einmal, in Stücken zwischen den Knoten
near={}
for (a,b) in edges:
    if (b,a) in edges and a<b: near.setdefault(a,set()).add(b); near.setdefault(b,set()).add(a)
def walk(a,b):
    r=[a,b]; near[a].discard(b); near[b].discard(a)
    while len(near[r[-1]])==1 and r[-1] not in ends:
        n=near[r[-1]].pop(); near[n].discard(r[-1]); r.append(n)
    return r
ends={p for p,n in near.items() if len(n)!=2}
for p in list(ends)+list(near):
    while near[p]: rows.append(('C','-',simplify(walk(p,next(iter(near[p]))),.0015)))
print('Kantone',len(ch),'Schleifen',[(c,n) for c,n,_ in loops[:8]])
for c,n,r in loops:
    if c and n>30: rows.insert(0,('B','CH',simplify(r,.001)))
seen=set()
for n in ('ne_10m_lakes','ne_10m_lakes_europe'):
    for f in json.load(open(f'{src}/{n}.geojson'))['features']:
        if not f['geometry']: continue
        for r in rings(f['geometry']):
            xs=[p[0] for p in r]; ys=[p[1] for p in r]; cx=sum(xs)/len(xs); cy=sum(ys)/len(ys)
            if 5.95<cx<10.5 and 45.8<cy<47.85 and (f['properties'].get('name'),round(cx,1),round(cy,1)) not in seen:
                seen.add((f['properties'].get('name'),round(cx,1),round(cy,1))); rows.append(('L','-',simplify([(p[0],p[1]) for p in r],.001)))
open(out,'w').write('# Grenzen und Seen: Natural Earth (gemeinfrei)\n'+''.join(f'{k} {c} {line(r)}\n' for k,c,r in rows))
print(len(rows),'Formen',sum(len(r[2]) for r in rows),'Punkte'); print(sorted(str(s[0]) for s in seen))
