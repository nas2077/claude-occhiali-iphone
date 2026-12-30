import re,collections
b=open('esito.txt','rb').read(); t=(b.decode('utf-16') if b[:2]==b'\xff\xfe' else b.decode('utf-8-sig','replace')).replace('\r\n','').replace('\n\n','\n')
t2=b.decode('utf-16') if b[:2]==b'\xff\xfe' else b.decode('utf-8-sig','replace')
t2=re.sub(r'\r','',t2); righe=[l for l in t2.split('\n')]
e=[]
for i,l in enumerate(righe):
    if re.search(r'swift:\d+:\d+: error:',l):
        s=l; j=i+1
        while j<len(righe) and righe[j].strip() and not re.match(r'^ *\d+ \|',righe[j]) and len(s)<400: s+=righe[j]; j+=1
        e.append(re.sub(r'^.*?src\\','',s))
e=sorted(set(e)); print(len(e),'errori'); print(collections.Counter(x.split(':')[0] for x in e).most_common(40))
import sys
n=int(sys.argv[1]) if len(sys.argv)>1 else 60
for x in e[:n]: print(x[:230])
