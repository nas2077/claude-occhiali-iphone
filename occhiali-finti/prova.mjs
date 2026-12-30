// Apre gli occhiali finti senza pagina, fa il giro delle schermate e salva una foto PNG per ognuna.
import fs from 'node:fs'; import zlib from 'node:zlib'
const {instance:{exports:o}}=await WebAssembly.instantiate(fs.readFileSync(process.argv[2]),{}); const dove=process.argv[3]; fs.mkdirSync(dove,{recursive:true})
const crc=b=>{let c=~0;for(const x of b){c^=x;for(let i=0;i<8;i++)c=c>>>1^(c&1?0xedb88320:0)}return ~c>>>0}
const pezzo=(t,d)=>{const b=Buffer.concat([Buffer.from(t),d]),l=Buffer.alloc(4),c=Buffer.alloc(4);l.writeUInt32BE(d.length);c.writeUInt32BE(crc(b));return Buffer.concat([l,b,c])}
const foto=n=>{const p=new Uint8Array(o.memory.buffer,o.punti(),540*220),r=Buffer.alloc(221*540*0+220*541);for(let y=0;y<220;y++)for(let x=0;x<540;x++)r[y*541+1+x]=p[y*540+x];const h=Buffer.alloc(13);h.writeUInt32BE(540,0);h.writeUInt32BE(220,4);h[8]=8;fs.writeFileSync(`${dove}/${n}.png`,Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),pezzo('IHDR',h),pezzo('IDAT',zlib.deflateSync(r)),pezzo('IEND',Buffer.alloc(0))]))}
const campo=(q,t,i=0,n=0,g=0)=>{const b=Buffer.from(t);new Uint8Array(o.memory.buffer).set(b,o.parole());o.campo(q,i,n,g,b.length)}
const vai=(s)=>{let d=0;for(let i=0;i<s*60;i++)d+=o.passo(1/60)===1;return d}
const gira=(n)=>{for(let i=0;i<Math.abs(n);i++){o.tasto(0,Math.sign(n));vai(.6)}}
const azioni=()=>{const l=[];for(let a;a=o.azione();)l.push([a&255,a>>8&255,a>>16]);return l}
o.orologio(2026,12,30,3,9,41,0)
campo(2,'7°C Partly Cloudy · H 9° L 2°');campo(33,'Milano');campo(32,'1005');campo(30,'630 660 - Dentista\n1140 1200 1115 Cena da Marco')
;['Chiamare la banca\x1ftoday','Prenotare il treno\x1fFri 9:00 AM','Comprare il pane\x1f'].forEach((r,i,l)=>campo(11,r,i,l.length,1))
vai(2);foto('1-home');console.log('home',azioni())
o.tasto(1,0);vai(1);foto('2-menu');gira(2);foto('3-menu-gira');o.tasto(2,0);vai(1);foto('4-claude');console.log('doppio clic',azioni())
campo(18,'listening');vai(.6);foto('5-ascolto');campo(18,'idle');campo(8,'Che impegni ho stasera?');campo(9,'Alle 19 hai la cena da Marco: parti entro le 18:35.');vai(1);foto('6-risposta')
o.tasto(3,0);vai(1.2);o.tasto(4,0);vai(1.5);foto('7-casa')
campo(25,'450 m\x1fGira a destra in via Carducci\x1f2,1 km · 9 min · 9:50\x1fpoi a sinistra in corso Magenta\x1fvia del Carroccio\x1fright');campo(26,'80807f00');campo(27,'80808088808e888e908e988e');['1808080888090809880a0','2708e808e908e988ea08e','388808888889088a0'].forEach((r,i,l)=>campo(28,r,i,l.length,1));vai(1.5);foto('8-strada')
const t=performance.now();for(let i=0;i<300;i++){if(i%20==0)o.tasto(0,1);o.passo(1/60)}console.log('ms per passo',((performance.now()-t)/300).toFixed(2))
