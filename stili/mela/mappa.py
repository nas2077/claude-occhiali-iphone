# Mappa vera del centro di Milano (dati OpenStreetMap, ODbL) e percorso calcolato. python mappa.py cache.json mappa.js
import sys,json,math,heapq,urllib.request,urllib.parse,os
cache,out=sys.argv[1:3]
B=(45.4540,9.1640,45.4690,9.1930)
if not os.path.exists(cache):
    q=f'[out:json][timeout:40][bbox:{",".join(map(str,B))}];(way[highway~"^(primary|secondary|tertiary|residential|unclassified|living_street|pedestrian|trunk|primary_link|secondary_link|tertiary_link)$"];way[leisure~"^(park|garden)$"];way[natural=water];way[waterway~"^(canal|river)$"];way[building~"^(church|cathedral|castle|museum|university)$"];);out body geom;'
    for u in ('https://overpass-api.de/api/interpreter','https://overpass.kumi.systems/api/interpreter'):
        try:
            r=urllib.request.Request(u,data=urllib.parse.urlencode({'data':q}).encode(),headers={'User-Agent':'map-sketch/1.0'})
            b=urllib.request.urlopen(r,timeout=50).read(); open(cache,'wb').write(b); break
        except Exception as e: print(u,e)
W=json.load(open(cache,encoding='utf-8'))['elements']
k=math.cos(math.radians(45.4615)); SC=60000
def xy(p): return (round((p['lon']-B[1])*k*SC,1),round((B[2]-p['lat'])*SC,1))
def path(g): return 'M'+'L'.join(f'{x:g} {y:g}' for x,y in map(xy,g))
L={'verde':[],'acqua':[],'canale':[],'mon':[],'s':[],'m':[],'l':[]}; G={}; pos={}; nomi={}
for w in W:
    t=w.get('tags',{}); g=[p for p in w.get('geometry',[]) if p]
    if len(g)<2: continue
    h=t.get('highway')
    if h:
        c='l' if h.startswith(('primary','secondary','trunk')) else 'm' if h.startswith('tertiary') else 's'
        L[c].append(path(g)); n=t.get('name','')
        for i in range(len(g)-1):
            a,b=w['nodes'][i],w['nodes'][i+1]; pa,pb=xy(g[i]),xy(g[i+1]); pos[a]=pa; pos[b]=pb
            d=math.dist(pa,pb)*(111320/SC); pen=d*(1 if h!='pedestrian' else 1.5)
            G.setdefault(a,[]).append((b,pen,d,n))
            if t.get('oneway')!='yes' : G.setdefault(b,[]).append((a,pen,d,n))
        if n: nomi.setdefault(n,[]).append(g)
    elif t.get('leisure'): L['verde'].append(path(g))
    elif t.get('waterway'): L['canale'].append(path(g))
    elif t.get('natural'): L['acqua'].append(path(g))
    else: L['mon'].append(path(g))
def nodi(n): return [a for a in G for e in G[a] if e[3]==n]
print(len(W),'vie', 'Via Carroccio' in nomi,'Via Torino' in nomi)
to=nodi('Via Torino'); ca=nodi('Via Carroccio')
start=max(to,key=lambda a:pos[a][0]); mc=sorted(ca,key=lambda a:pos[a][1]); end=mc[len(mc)//2]
D={start:0}; P={}; q=[(0,start)]
while q:
    d,a=heapq.heappop(q)
    if a==end: break
    if d>D[a]: continue
    for b,pen,l,n in G.get(a,[]):
        nd=d+pen
        if nd<D.get(b,9e9): D[b]=nd; P[b]=(a,l,n); heapq.heappush(q,(nd,b))
r=[];a=end
while a!=start: p,l,n=P[a]; r.append((a,l,n)); a=p
r.reverse(); pts=[pos[start]]+[pos[x[0]] for x in r]
passi=[];tot=0
for i,(b,l,n) in enumerate(r):
    if i and n and n!=(passi[-1]['via'] if passi else r[0][2]):
        a0=math.atan2(pts[i][1]-pts[i-1][1],pts[i][0]-pts[i-1][0]); a1=math.atan2(pts[i+1][1]-pts[i][1],pts[i+1][0]-pts[i][0])
        g=(math.degrees(a1-a0)+180)%360-180; passi.append({'a':round(tot),'via':n,'g':round(g)})
    tot+=l
print(round(tot),'m');[print(p) for p in passi]
et=[]
for n,gs in nomi.items():
    g=max(gs,key=lambda g:sum(math.dist(xy(g[i]),xy(g[i+1])) for i in range(len(g)-1))); L0=sum(math.dist(xy(g[i]),xy(g[i+1])) for i in range(len(g)-1))
    if L0>len(n)*7.5:
        g=[xy(p) for p in g]; g=g if g[0][0]<=g[-1][0] else g[::-1]; et.append([n,'M'+'L'.join(f'{x:g} {y:g}' for x,y in g)])
json.dump(None,open(os.devnull,'w'))
open(out,'w',encoding='utf-8').write('window.MAPPA='+json.dumps({'w':round((B[3]-B[1])*k*SC),'h':round((B[2]-B[0])*SC),'l':{c:''.join(v) for c,v in L.items()},'giro':pts,'metri':round(tot),'da':r[0][2],'passi':passi,'nomi':et},ensure_ascii=False,separators=(',',':'))+';')
print(os.path.getsize(out)//1024,'KB',len(et),'nomi')
