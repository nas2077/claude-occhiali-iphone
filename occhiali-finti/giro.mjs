// Tutte le pagine della lente, una foto per ognuna, coi casi difficili: parole lunghe, elenchi vuoti, numeri a due cifre.
import fs from 'node:fs'; import zlib from 'node:zlib'
const {instance:{exports:o}}=await WebAssembly.instantiate(fs.readFileSync(process.argv[2]),{}); const dove=process.argv[3]; fs.mkdirSync(dove,{recursive:true})
const crc=b=>{let c=~0;for(const x of b){c^=x;for(let i=0;i<8;i++)c=c>>>1^(c&1?0xedb88320:0)}return ~c>>>0}
const pezzo=(t,d)=>{const b=Buffer.concat([Buffer.from(t),d]),l=Buffer.alloc(4),c=Buffer.alloc(4);l.writeUInt32BE(d.length);c.writeUInt32BE(crc(b));return Buffer.concat([l,b,c])}
const foto=n=>{const p=new Uint8Array(o.memory.buffer,o.punti(),540*220),r=Buffer.alloc(221*540*0+220*541);for(let y=0;y<220;y++)for(let x=0;x<540;x++)r[y*541+1+x]=p[y*540+x];const h=Buffer.alloc(13);h.writeUInt32BE(540,0);h.writeUInt32BE(220,4);h[8]=8;fs.writeFileSync(`${dove}/${n}.png`,Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),pezzo('IHDR',h),pezzo('IDAT',zlib.deflateSync(r)),pezzo('IEND',Buffer.alloc(0))]))}
const campo=(q,t,i=0,n=0,g=0)=>{const b=Buffer.from(t);new Uint8Array(o.memory.buffer).set(b,o.parole());o.campo(q,i,n,g,b.length)}
const vai=(s)=>{let d=0;for(let i=0;i<s*60;i++)d+=o.passo(1/60)===1;return d}
const gira=(n)=>{for(let i=0;i<Math.abs(n);i++){o.tasto(0,Math.sign(n));vai(.6)}}
const azioni=()=>{const l=[];for(let a;a=o.azione();)l.push([a&255,a>>8&255,a>>16]);return l}
const N=String.fromCharCode(31),casa=()=>{o.tasto(3,0);vai(1.2);o.tasto(4,0);vai(1.5)}
o.orologio(2026,12,30,3,20,48,0)
vai(1);foto('00-vuota')
campo(2,'7°C Partly Cloudy · H 9° L 2°');campo(33,'Milano');campo(32,'1005');campo(30,'1297 1330 - Dentista\n1380 1410 - Telefonata con la banca')
const cose=l=>l.forEach((r,i)=>campo(11,r,i,l.length,1))
cose(['Chiamare la banca'+N+'overdue 2h','Prenotare il treno per Bologna e avvisare tutti'+N+'Fri','Comprare il pane'+N])
vai(2);foto('01-home')
gira(1);foto('02-home-cose');gira(1);foto('03-home-cosa-lunga');gira(-1);vai(1);o.tasto(1,0);vai(.7);foto('04-fatto');vai(5);foto('05-dopo-fatto')
o.tasto(1,0);vai(1);foto('06-menu');for(let i=1;i<8;i++){gira(1);foto('06-menu-'+i)}
gira(-6);o.tasto(1,0);vai(1);foto('07-da-fare');gira(1);foto('07-da-fare-2');casa()
o.tasto(1,0);vai(1);gira(3);o.tasto(1,0);vai(1);foto('08-giornata');casa()
o.tasto(2,0);vai(1);foto('09-ia-vuota');azioni()
campo(18,'listening');vai(.6);foto('10-ascolto');campo(18,'thinking');vai(.6);foto('11-penso');campo(18,'idle')
campo(8,'Che impegni ho stasera?');campo(9,'Alle 21:37 hai il dentista: parti entro le 21:10.');vai(1);foto('12-risposta')
campo(8,'Perché il cielo è blu?');campo(9,'L’aria sparpaglia la luce blu molto più di quella rossa, quindi il blu ci arriva da tutte le parti del cielo. Al tramonto la luce attraversa più aria, il blu si perde per strada e resta il rosso. Per questo le montagne lontane sono azzurre.');vai(1);foto('13-risposta-lunga')
campo(9,'Sì.');vai(1);foto('14-risposta-corta');casa()
campo(18,'translating');campo(22,'Dov’è il binario per Torino?');campo(23,'Where is the platform for Turin?')
o.tasto(1,0);vai(1);gira(7);o.tasto(1,0);vai(1);for(let i=1;i<14;i++){foto('15-impostazioni-'+i);gira(1)}gira(-13);casa()
o.tasto(1,0);vai(1);gira(7);o.tasto(1,0);vai(1);o.tasto(1,0);vai(.6);foto('15-luce');gira(2);foto('15-luce-su');o.tasto(1,0);vai(.6);gira(3);o.tasto(1,0);vai(.6);foto('15-numeri');casa()
campo(18,'idle');campo(25,'450 m'+N+'Via Carducci'+N+'2,1 km - 9 min - arrivo 20:57'+N+N+'via del Carroccio'+N+'right');campo(26,'80807f00');campo(27,'80808088808e888e908e988e');vai(1);foto('16-strada')
campo(25,'1,2 km'+N+'Corso Magenta'+N+'2,1 km - 9 min - arrivo 20:57'+N+N+'via del Carroccio'+N+'left');vai(1);foto('17-strada-lontana')
campo(25,'30 m'+N+'Sei arrivato'+N+'20:57'+N+N+'via del Carroccio'+N+'arrive');vai(1);foto('18-arrivo');campo(25,'');vai(1)
notifica('WhatsApp','Mamma','Passi a cena stasera?');vai(.9);foto('19-messaggio');vai(6);foto('20-home-nuove')
notifica('Gmail','Trenitalia Assistenza Clienti','Il tuo treno Frecciarossa 9614 delle 9:00 per Bologna Centrale parte dal binario 14 con venti minuti di ritardo.');vai(.9);foto('21-messaggio-lungo');vai(6)
function notifica(a,b,c){const e=[a,b,c].map(t=>Buffer.from(t));new Uint8Array(o.memory.buffer).set(Buffer.concat(e),o.parole());o.notifica(...e.map(x=>x.length))}
const L='Buonasera a tutti. Oggi vi racconto come è nato questo progetto, e perché è durato tre anni.\nTutto comincia da una domanda semplice: si può leggere un discorso senza abbassare mai gli occhi? La risposta è sì, se le parole stanno dove guardi.\n«Allora proviamo», ha detto Lucia. E così abbiamo fatto: 12 prove, 340 pagine, un sacco di caffè.'
const leggi=(c)=>{const a=Buffer.from('Discorso'),b=Buffer.from(L);new Uint8Array(o.memory.buffer).set(Buffer.concat([a,b]),o.parole());o.leggio(a.length,b.length,140,c)}
for(const c of [16,18,22,26]){leggi(c);vai(9);foto('22-leggio-'+c)}
vai(5);foto('23-leggio-dopo');o.tasto(1,0);vai(.6);foto('24-leggio-fermo');o.tasto(1,0);vai(40);foto('25-leggio-fine');o.tasto(1,0);vai(1)
o.tasto(1,0);vai(1);gira(6);o.tasto(1,0);vai(1);foto('26-app');o.tasto(3,0);vai(.6);foto('27-tieni');o.tasto(4,0);vai(.3);foto('27-tieni-lasciato');vai(1);casa()
for(const c of [1,2,0]){o.cifre(c);vai(1);foto('28-cifre-'+c)}
// Le pagine che si aprono dalla Home girando oltre le cose da fare, e quello che succede attorno.
gira(3);foto('29-altro');o.tasto(1,0);vai(1);foto('29-notifiche');gira(1);foto('29-notifiche-2');casa()
campo(12,'mar 15:00'+N+'Riunione sul preventivo del secondo piano'+N+'Il preventivo passa a 12.400 euro. Consegna a fine gennaio, il cantiere apre il 7. Giulia sente il fornitore per le finestre e manda i disegni nuovi.',0,1,1);campo(13,'Mandare i disegni a Giulia. Chiamare il fornitore.',0,1,1)
o.tasto(1,0);vai(1);gira(3);o.tasto(1,0);vai(1);gira(1);foto('30-riunione');o.tasto(1,0);vai(.6);foto('30-riunione-cose');casa()
const ora=20*3600+52*60;for(const [n,t] of ['Allora, per la cena di sabato siamo in otto.','Io porto il vino, tu pensa al dolce.','Va bene, passo in pasticceria venerdì pomeriggio appena esco dal lavoro.'].entries()){campo(34,n+N+'h'+N+(ora+n*20)+N+t);vai(.4)}
o.tasto(1,0);vai(1);gira(2);o.tasto(1,0);vai(1);foto('31-dal-vivo');gira(-2);foto('31-dal-vivo-indietro');casa()
campo(37,ora+N+(ora+95)+' pasta');vai(1);foto('32-timer-home');o.tasto(1,0);vai(1);gira(3);o.tasto(1,0);vai(1);foto('32-timer-giornata');casa()
campo(35,String(20*60+75));vai(1);foto('33-pausa-home');campo(35,'');campo(37,'')
campo(17,'Calendario aggiornato');vai(.5);o.tasto(1,0);vai(1);gira(3);o.tasto(1,0);vai(1);foto('34-avviso-giornata');casa();campo(17,'')
o.pannello(1);o.tasto(2,0);vai(1);foto('35-pannello');gira(1);foto('35-pannello-2');gira(3);foto('35-pannello-5');casa();o.pannello(0)
