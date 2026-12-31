# Strada di sera sfocata: quello che si vede dietro la lente.
import random, math
from PIL import Image, ImageDraw, ImageFilter, ImageChops
random.seed(7)
W,H=1280,800
im=Image.new('RGB',(W,H))
d=ImageDraw.Draw(im)
for y in range(H):
    k=min(1,y/420)
    d.line([(0,y),(W,y)],fill=(int(30+88*k),int(38+52*k),int(72+30*k)))
vx,vy=660,430
def muro(x0,top0,x1,top1,c):
    d.polygon([(x0,top0),(x1,top1),(x1,vy+(x1-vx)*0*1+14),(x0,vy+ (abs(x0-vx))*.55)],fill=c)
for (x0,t0,x1,t1,c) in [(-20,-40,250,120,(34,30,44)),(250,90,430,220,(48,40,52)),(430,210,560,300,(66,54,62)),(1300,-90,1010,90,(28,27,42)),(1010,60,850,220,(44,38,52)),(850,230,750,320,(62,52,62))]:
    muro(x0,t0,x1,t1,c)
    for _ in range(34):
        u=random.random(); v=random.random()
        x=x0+(x1-x0)*u; t=t0+(t1-t0)*u; b=vy+abs(x-vx)*.4
        y=t+(b-t)*(.08+.8*v); s=6+abs(x-vx)*.028
        if random.random()<.45: d.rectangle([x-s*.6,y-s,x+s*.6,y+s],fill=random.choice([(226,170,96),(204,140,80),(150,150,150)]))
d.polygon([(vx-90,vy+12),(vx+90,vy+12),(W+260,H),(-260,H)],fill=(40,38,48))
d.polygon([(vx-8,vy+14),(vx+8,vy+14),(vx+80,H),(vx-60,H)],fill=(60,56,64))
im=im.filter(ImageFilter.GaussianBlur(9))
luci=Image.new('RGB',(W,H))
for _ in range(64):
    s=random.choice([-1,1]); r=random.random()**1.6
    x=vx+s*(50+620*r); y=vy-10-190*r*random.random()+60*r*random.random()
    q=7+30*r
    c=random.choice([(255,176,84),(255,206,140),(255,90,60),(240,240,220),(255,150,60)])
    l=Image.new('RGB',(W,H)); f=.20+.38*random.random()
    ImageDraw.Draw(l).ellipse([x-q,y-q,x+q,y+q],fill=tuple(int(a*f) for a in c))
    luci=ImageChops.screen(luci,l)
im=ImageChops.screen(im,luci.filter(ImageFilter.GaussianBlur(2.2)))
rif=luci.transpose(Image.FLIP_TOP_BOTTOM).resize((W,int(H*1.3))).crop((0,40,W,40+H)).filter(ImageFilter.GaussianBlur(16))
m=Image.new('L',(W,H)); ImageDraw.Draw(m).rectangle([0,vy+20,W,H],fill=120)
im=Image.composite(ImageChops.screen(im,rif),im,m.filter(ImageFilter.GaussianBlur(20)))
im=im.point(lambda p:int(p*.74))
im.save('scena.jpg',quality=84)
