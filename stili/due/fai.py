# La pagina del secondo giro nasce da quella del primo: cambiano caratteri, animazioni ed elenco.
import re,pathlib,shutil
q=pathlib.Path(__file__).parent; s=(q.parent/'index.html').read_text(encoding='utf-8')
s=s.replace('Otto stili per Occhiali','Altri otto stili per Occhiali').replace('Tavola di confronto con otto stili','Seconda tavola di confronto con altri otto stili')
s=re.sub(r'family=Anton.*?&display=block','family=Bangers&family=Comic+Neue:wght@700&family=Delius&family=Figtree:wght@500;800&family=Inter+Tight:wght@400;500;600&family=Jost:wght@400;500&family=Lexend:wght@400;700&family=Mulish:wght@200;300;400&family=Overpass:wght@400;700&family=Sora:wght@300;600&display=block',s)
a=s.index('.taglio .entra'); b=s.index('@keyframes colpo')
s=s[:a]+'''.fumetto .entra{animation-name:colpo;animation-duration:.26s}
.cubo .entra{animation-name:ruota;animation-duration:.6s}
.vento .entra{animation-name:passa;animation-duration:.9s}
.cronografo .entra{animation-name:gira;animation-duration:.5s}
.bestie .entra{animation:salta .55s cubic-bezier(.3,1.6,.5,1) both}
.quota .entra{animation-name:sorge;animation-duration:.6s}
.anse .entra{animation-name:arriva;animation-duration:.6s}
.filo .entra{animation-name:passa}
.penna{stroke-dasharray:1 2;animation:traccia .9s ease-in-out both;animation-delay:calc(var(--i)*.13s)}
@keyframes traccia{from{stroke-dashoffset:1}to{stroke-dashoffset:0}}
@keyframes ruota{from{transform:scaleX(.05);opacity:0}}
@keyframes passa{from{transform:translateX(-26px);opacity:0}}
@keyframes salta{from{transform:translateY(60px) scale(.9);opacity:0}}
@keyframes arriva{from{transform:translateX(-200px);opacity:0}}
'''+s[b:]
s=s.replace('<script src="stili.js"></script>','<script src="stili.js"></script>\n<script src="due.js"></script>').replace('STILI[','STILI2[').replace('STILI.','STILI2.')
s=re.sub(r"const car = \[.*?\];","const car = ['400 20px Bangers', '700 20px \"Comic Neue\"', '400 20px Delius', '800 20px Figtree', '500 20px Figtree', '500 20px \"Inter Tight\"', '500 20px Jost', '400 20px Jost', '700 20px Lexend', '400 20px Lexend', '200 20px Mulish', '300 20px Mulish', '700 20px Overpass', '400 20px Overpass', '600 20px Sora', '300 20px Sora'];",s)
(q/'index.html').write_text(s,encoding='utf-8')
for n in ('stili.js','scena.jpg'): shutil.copy(q.parent/n,q/n)
