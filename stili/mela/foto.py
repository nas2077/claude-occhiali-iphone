# Dai PNG di Blender ai webp della pagina. python foto.py cartella-png milano.png
import sys,os,math
from PIL import Image
s,mil=sys.argv[1:3]; d=os.path.join(os.path.dirname(os.path.abspath(__file__)),'foto'); os.makedirs(d,exist_ok=True); tot=0
def salva(im,n,q=84):
    global tot
    p=os.path.join(d,n); im.save(p,quality=q,method=4); tot+=os.path.getsize(p)
box=None
for pre in 'gs':
    fs=[os.path.join(s,f'{pre}{i:02d}.png') for i in range(37)]
    if not all(map(os.path.exists,fs)): print('manca',pre); continue
    ims=[Image.open(f) for f in fs]
    if box is None:
        bb=[a.getchannel('A').getbbox() for a in ims]; c=max(b[2]-b[0] for b in bb)/2+6; box=(min(b[1] for b in bb)-6,max(b[3] for b in bb)+6)
    for i,a in enumerate(ims):
        b=a.getchannel('A').getbbox(); m=(b[0]+b[2])/2; a=a.crop((round(m-c),box[0],round(m-c)+round(2*c),box[1])); salva(a.resize((900,round(900*a.height/a.width)),3),f'{pre}{i:02d}.webp',80)
    print(pre,a.size)
salva(Image.open(os.path.join(s,'eroechiaro.png')),'eroe-chiaro.webp',88); salva(Image.open(os.path.join(s,'eroescuro.png')).convert('RGB'),'eroe-scuro.webp',90)
l=Image.open(os.path.join(s,'lente.png')); salva(l,'lente.webp',88)
m=Image.open(mil).convert('RGB'); salva(m,'milano.webp',84)
al=l.getchannel('A').load(); W,H=l.size; cx,cy=895,620; pts=[]
for k in range(0,360,4):
    a=math.radians(k); r=0
    while True:
        x,y=int(cx+r*math.cos(a)),int(cy+r*math.sin(a))
        if not(0<=x<W and 0<=y<H) or al[x,y]>140: break
        r+=1
    r+=8; pts.append(f'{(cx+r*math.cos(a))/W*100:.2f}% {(cy+r*math.sin(a))/H*100:.2f}%')
open(os.path.join(os.path.dirname(d),'foro.css'),'w').write('.nitida{clip-path:polygon('+','.join(pts)+')}\n'); print(tot//1024,'KB')
