// Tutte le pagine della lente, una foto per ognuna, coi casi difficili: parole lunghe, elenchi vuoti, numeri a due cifre.
import fs from 'node:fs'; import zlib from 'node:zlib'
const {instance:{exports:o}}=await WebAssembly.instantiate(fs.readFileSync(process.argv[2]),{}); const dove=process.argv[3]; fs.mkdirSync(dove,{recursive:true})
const crc=b=>{let c=~0;for(const x of b){c^=x;for(let i=0;i<8;i++)c=c>>>1^(c&1?0xedb88320:0)}return ~c>>>0}
const pezzo=(t,d)=>{const b=Buffer.concat([Buffer.from(t),d]),l=Buffer.alloc(4),c=Buffer.alloc(4);l.writeUInt32BE(d.length);c.writeUInt32BE(crc(b));return Buffer.concat([l,b,c])}
const foto=n=>{const p=new Uint8Array(o.memory.buffer,o.punti(),540*220),r=Buffer.alloc(221*540*0+220*541);for(let y=0;y<220;y++)for(let x=0;x<540;x++)r[y*541+1+x]=p[y*540+x];const h=Buffer.alloc(13);h.writeUInt32BE(540,0);h.writeUInt32BE(220,4);h[8]=8;fs.writeFileSync(`${dove}/${n}.png`,Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]),pezzo('IHDR',h),pezzo('IDAT',zlib.deflateSync(r)),pezzo('IEND',Buffer.alloc(0))]))}
const campo=(q,t,i=0,n=0,g=0)=>{const b=Buffer.from(t);new Uint8Array(o.memory.buffer).set(b,o.parole());o.campo(q,i,n,g,b.length)}
const vai=(s)=>{let d=0;for(let i=0;i<s*60;i++)d+=o.passo(1/60)===1;return d}
const gira=(n)=>{for(let i=0;i<Math.abs(n);i++){o.tasto(0,Math.sign(n));vai(.6)}}
const N=String.fromCharCode(31),spenta=()=>!new Uint8Array(o.memory.buffer,o.punti(),540*220).some(v=>v),casa=()=>{o.tasto(3,0);vai(1.2);o.tasto(4,0);vai(1.5);if(spenta()){o.tasto(1,0);vai(1.5)}}
const clic=()=>{o.tasto(1,0);vai(1)}
// La fila delle app: 0 Teleprompter, 1 Navigatore, 2 Life Log, 3 Calendario, 4 Da fare, 5 Notifiche, 6 Traduci, 7 Le mie app, 8 Impostazioni.
const apri=n=>{casa();o.tasto(1,0);vai(1);gira(-9);gira(n);clic()}
const elenco=(q,l,g)=>l.forEach((r,i)=>campo(q,r,i,l.length,g))
function notifica(a,b,c){const e=[a,b,c].map(t=>Buffer.from(t));new Uint8Array(o.memory.buffer).set(Buffer.concat(e),o.parole());o.notifica(...e.map(x=>x.length))}
const leggi=(testo,c,modo)=>{const a=Buffer.from('Discorso di apertura'),b=Buffer.from(testo);new Uint8Array(o.memory.buffer).set(Buffer.concat([a,b]),o.parole());o.leggio(a.length,b.length,140,c,modo)}
const ora=20*3600+52*60

o.orologio(2026,12,30,3,20,48,0);vai(1);foto('00-home-vuota')
campo(2,'7°C Partly Cloudy · H 9° L 2°');campo(33,'Milano');campo(30,'540 570 - Riunione\n690 750 - Pranzo con Sara\n1140 1200 - Palestra\n1297 1330 - Dentista\n1380 1410 - Telefonata con la banca')
elenco(11,['Chiamare la banca'+N+'overdue 2h','Prenotare il treno per Bologna e avvisare tutti'+N+'Fri','Comprare il pane'+N,'Ritirare il pacco'+N+'today'],1)
vai(2);foto('01-home');gira(5);foto('01-home-dopo-aver-girato')
notifica('WhatsApp','Mamma','Passi a cena stasera?');vai(.9);foto('02-avviso');vai(7);foto('02-home-con-notifica')
campo(37,ora+N+(ora+95)+' pasta');campo(35,String(20*60+75));vai(1);foto('02-home-timer-pausa');campo(35,'');campo(37,'')
o.tasto(1,0);vai(1);gira(-9);for(let i=0;i<9;i++){foto('03-menu-'+i);gira(1)}

apri(0);foto('10-testi-senza-telefono-che-risponde')
campo(41,'auto'+N+'Discorso di apertura, 3 min'+N+'Presentazione del progetto ai colleghi di Milano, 42%'+N+'Ricetta, 1 min');vai(1);foto('11-testi-elenco');gira(1);foto('11-testi-elenco-2');gira(5);foto('11-testi-modo')
const L='Buonasera a tutti. Oggi vi racconto come è nato questo progetto, e perché è durato tre anni.\nTutto comincia da una domanda semplice: si può leggere un discorso senza abbassare mai gli occhi? La risposta è sì, se le parole stanno dove guardi.\n«Allora proviamo», ha detto Lucia. E così abbiamo fatto: 12 prove, 340 pagine, un sacco di caffè.'
for(const [n,c] of [16,18,22,26].entries()){leggi(L,c,0);vai(1.2);if(!n)foto('12-testi-parte');vai(8);foto('12-testi-'+c)}
leggi(L,18,1);vai(2);gira(2);foto('13-testi-a-mano');leggi(L,18,2);vai(5);o.voce(120);vai(1);foto('13-testi-con-la-voce')
leggi(L,18,0);vai(9);clic();foto('14-testi-fermo');clic();vai(32);foto('15-testi-fine')

apri(1);foto('20-strada-vuota')
const via=(k,n,s)=>k+Array.from({length:8},(_,i)=>(96+i*9).toString(16).padStart(2,'0')+(100+n*9+(s?i*2:0)).toString(16).padStart(2,'0')).join('')
elenco(28,[via('0',2,1),via('1',4,0),via('2',0,1),via('3',6,0),'2'+'7060'+'7290'+'74c0','3'+'9060'+'9290'+'94c0'],1);campo(26,'80807f00');vai(1);foto('21-strada-mappa-ferma')
campo(39,N+'Casa, 1,2 km'+N+'Lavoro, 4,8 km'+N+'Via Padova 120, 350 m');campo(40,'bici');vai(.2);clic();foto('22-strada-dove');gira(2);foto('22-strada-dove-2');gira(5);foto('22-strada-mezzo');gira(-9);clic();campo(18,'listening');vai(.5);foto('23-strada-cerca');campo(8,'');campo(16,'una farmacia aperta adesso');vai(.5);foto('23-strada-cerca-parole');campo(18,'');campo(16,'');campo(39,'farmacia'+N+'Farmacia Centrale, 350 m'+N+'Farmacia Loreto, 1,1 km');vai(1);foto('24-strada-trovati')
apri(1);campo(27,'80808088808e888e908e988e');campo(25,'450 m'+N+'Via Carducci'+N+'2,1 km - 9 min - arrivo 20:57'+N+'a sinistra in Corso Magenta'+N+'via del Carroccio'+N+'right');vai(1);foto('25-strada');gira(1);foto('25-strada-larga');gira(1);foto('25-strada-larghissima');gira(-3);foto('25-strada-vicina')
campo(25,'1,2 km'+N+'Prosegui dritto su Viale Monza fino alla rotonda'+N+'12,1 km - 1 h 19 min - arrivo 22:57'+N+'alla rotonda, terza uscita'+N+'via del Carroccio'+N+'straight');vai(1);foto('26-strada-lunga')
campo(25,'30 m'+N+'Sei arrivato'+N+'arrivo 20:57'+N+N+'via del Carroccio'+N+'arrive');vai(1);foto('27-strada-arrivo');clic();foto('27-strada-fine');campo(25,'')

apri(2);foto('30-diario')
elenco(12,['mar 15:00'+N+'Riunione sul preventivo del secondo piano'+N+'Il preventivo passa a 12.400 euro. Consegna a fine gennaio, il cantiere apre il 7. Giulia sente il fornitore per le finestre e manda i disegni nuovi.','mar 18:30'+N+'Telefonata con Marco'+N+'Ci si vede sabato alle otto.'],1);campo(13,'Mandare i disegni a Giulia. Chiamare il fornitore.',0,2,1);vai(1);foto('31-diario-momenti');gira(1);foto('31-diario-momenti-2');clic();foto('32-diario-momento');gira(3);foto('32-diario-momento-giu')
apri(2);clic();foto('33-diretta-spenta');campo(21,'LISTENING 2h');vai(.5);foto('33-diretta-vuota')
for(const [n,t] of ['Allora, per la cena di sabato siamo in otto.','Io porto il vino, tu pensa al dolce.','Va bene, passo in pasticceria venerdì pomeriggio appena esco dal lavoro.'].entries()){campo(34,n+N+'h'+N+(ora+n*20)+N+t);vai(.4)}
campo(34,'3'+N+'c'+N+(ora+70)+N+'La pasticceria di via Padova chiude alle 19:30.');vai(1);foto('34-diretta');gira(-1);foto('34-diretta-indietro');gira(-2);foto('34-diretta-piu-indietro')

apri(3);foto('40-calendario');gira(-3);foto('40-calendario-su');campo(30,'');campo(1,'Next: Dentista · Wed 9:00 AM');apri(3);foto('41-calendario-vuoto')
apri(4);foto('50-da-fare');gira(1);foto('50-da-fare-2');clic();foto('51-da-fare-fatto');elenco(11,[],2);campo(11,'',0,0,3);vai(4);foto('52-da-fare-vuoto')
apri(5);foto('60-notifiche');notifica('Gmail','Trenitalia Assistenza Clienti','Il tuo treno Frecciarossa 9614 delle 9:00 per Bologna Centrale parte dal binario 14 con venti minuti di ritardo.');vai(.9);foto('60-avviso-lungo');vai(7);apri(5);foto('61-notifiche-lunga');gira(1);foto('61-notifiche-2')
apri(6);foto('70-traduci-attimo');campo(18,'translating');vai(1);foto('70-traduci');campo(19,'Dov’è il binario per Torino?');campo(5,'Where is the platform for Turin?');vai(.5);foto('71-traduci-parole');campo(18,'');vai(1);foto('72-traduci-pausa')
apri(7);foto('75-app');casa()
apri(8);for(let i=0;i<13;i++){foto('80-impostazioni-'+String(i).padStart(2,'0'));gira(1)}
apri(8);clic();foto('81-luce-aperta');gira(-2);foto('81-luce-aperta-giu');clic();gira(2);clic();foto('81-orologio');gira(1);foto('81-orologio-2');clic();gira(1);clic();foto('82-accanto');gira(1);clic();casa();foto('82-home-impegni')
apri(8);gira(3);clic();gira(1);clic();casa();foto('82-home-sola');apri(8);gira(3);clic();gira(-2);clic();casa()
for(const c of [1,2,0]){o.cifre(c);vai(1);foto('83-cifre-'+c)}
o.tasto(3,0);vai(.4);foto('84-tieni');o.tasto(4,0);vai(2)

// Claude: due clic, e poi fa tutto da sé.
const claude=(nome)=>{o.tasto(2,0);vai(.7);foto(nome+'-1-attimo');campo(18,'listening');vai(.6);foto(nome+'-2-ascolta');campo(16,'Qual è il numero');vai(.4);foto(nome+'-3-parole');campo(16,'Qual è il numero atomico dell’ossigeno?');vai(.5);foto(nome+'-4-parole');campo(18,'');campo(16,'');campo(17,'Ci penso...');vai(1);foto(nome+'-5-pensa');campo(9,'Otto. L’ossigeno ha otto protoni nel nucleo.');campo(17,'');vai(1.5);foto(nome+'-6-risponde');vai(12);foto(nome+'-7-dopo')}
casa();claude('90-claude-home')
campo(27,'80808088808e888e908e988e');campo(26,'80807f00');campo(25,'450 m'+N+'Via Carducci'+N+'2,1 km - 9 min - arrivo 20:57'+N+N+'via del Carroccio'+N+'right');apri(1);claude('91-claude-strada')
o.tasto(2,0);vai(.7);campo(18,'listening');vai(.5);campo(16,'Perché il cielo è blu?');vai(.5);campo(18,'');campo(16,'');campo(17,'Ci penso...');vai(.8);campo(9,'L’aria sparpaglia la luce blu molto più di quella rossa, quindi il blu ci arriva da tutte le parti del cielo. Al tramonto la luce attraversa più aria e resta il rosso.');campo(17,'');vai(3);foto('92-claude-lunga');gira(1);foto('92-claude-lunga-giu')
