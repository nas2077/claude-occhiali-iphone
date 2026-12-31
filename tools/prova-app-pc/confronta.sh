# confronta gli errori dell'app originale (o di BASE=<commit>) con quelli della nostra: contano solo quelli nuovi
export BASE=${BASE:-a8f6dfe}
cd "$(dirname "$0")"; mkdir -p mod
# la base non cambia mai: si controlla una volta e si tiene in mod/
for q in base nostro; do mkdir -p $q; rm -rf $q/*; mkdir -p $q/src $q/mod; cp mod/*.swiftmodule $q/mod/; cp leggi.py tipi.ps1 $q/; cp src/Ombre.swift $q/src/; done
python -X utf8 - "$@" <<'P'
import subprocess,re,sys
R=subprocess.run(["git","rev-parse","--show-toplevel"],capture_output=True,text=True).stdout.strip()
def run(*a): return subprocess.run(['git','-C',R,*a],capture_output=True).stdout
for q,c in (('base',__import__('os').environ['BASE']),('nostro',None)):
    nomi=run(*(['ls-tree','-r','--name-only',c,'ios/Lens'] if c else ['ls-files','-co','--exclude-standard','ios/Lens'])).decode().split('\n'); out=[]
    for f in nomi:
        if not c and not __import__('os').path.exists(R+'/'+f): continue
        if not f.endswith('.swift') or not re.search(sys.argv[1],f): continue
        t=(run('show',c+':'+f).decode('utf8') if c else open(R+'/'+f,encoding='utf8').read()).replace('\r\n','\n')
        t=re.sub(r'^import Foundation$','import Foundation; import FoundationNetworking; import Observation',t,count=1,flags=re.M)
        t=t.replace('canImport(Translation)','false')
        n='src/'+f[9:].replace('/','_'); open(q+'/'+n,'w',encoding='utf8',newline='\n').write(t); out.append(n)
    open(q+'/elenco.txt','w').write('\n'.join(out+['src/Ombre.swift']))
P
S=mod/base-$(printf %s "$BASE $1" | md5sum | cut -c1-8).txt; [ -s $S ] && cp $S base/err.txt
for q in base nostro; do [ -s $q/err.txt ] && continue; (powershell -NoProfile -ExecutionPolicy Bypass -File $q/tipi.ps1 >/dev/null 2>&1; cd $q; python -X utf8 leggi.py 9999 > err.txt) & done; wait; [ -s base/err.txt ] && cp base/err.txt $S
head -1 base/err.txt; head -1 nostro/err.txt
python -X utf8 - <<'P'
import re,collections
def l(q):
    c=collections.Counter()
    for x in open(q+'/err.txt',encoding='utf8').read().split('\n')[2:]:
        m=re.match(r'(\S+?\.swift):(\d+):\d+: error: (.*)',x)
        if m: c[(m[1],re.sub(r'\d+','N',m[3])[:110])]+=1
    return c
a,b=l('base'),l('nostro'); d=b-a; O=('in scope','cannot infer','without a contextual type','could not be inferred','WindowsPowerShell'); print('errori veri originale/nostri',sum(a.values()),sum(b.values())); print(sum(d.values()),'errori nuovi rispetto all\'originale')
n=open('nostro/err.txt',encoding='utf8').read().split('\n')
for (f,m),k in [z for z in d.items() if not any(o in z[0][1] for o in O)][:90]: print(k,f,m, [x.split(':')[1] for x in n if x.startswith(f) and re.sub(r'\d+','N',x.split('error: ',1)[-1])[:110]==m][-k:])
P
