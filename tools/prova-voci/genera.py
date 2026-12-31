"""Voci finte che parlano agli occhiali: 30 parlatori, 12 modi di parlare, e un elenco di quello che hanno detto davvero.

`python genera.py <cartella>`: scrive un WAV a 16 kHz per ogni prova, ai livelli misurati al microfono degli occhiali (prima del
guadagno: chi li porta 200-470 su 32768, il silenzio fra le parole 5-9), e `elenco.tsv`: file, voce, modo, sveglia, parole.
Le voci sono quelle di Microsoft (`pip install edge-tts numpy`, serve ffmpeg o afconvert). Le frasi sono inventate."""
import asyncio, hashlib, pathlib, random, shutil, subprocess, sys, wave
import edge_tts, numpy as np

DOVE = pathlib.Path(sys.argv[1]); DOVE.mkdir(parents=True, exist_ok=True)
VOCI = """it-IT-DiegoNeural it-IT-IsabellaNeural en-US-AndrewMultilingualNeural en-US-AvaMultilingualNeural en-US-BrianMultilingualNeural
en-US-EmmaMultilingualNeural en-AU-WilliamMultilingualNeural ko-KR-HyunsuMultilingualNeural ar-EG-SalmaNeural ar-EG-ShakirNeural ar-MA-JamalNeural
ar-MA-MounaNeural es-ES-AlvaroNeural es-ES-ElviraNeural es-AR-ElenaNeural es-AR-TomasNeural fr-FR-YvesNeural fr-FR-YvetteNeural de-DE-ChristophNeural
de-DE-TanjaNeural pt-BR-AntonioNeural pt-BR-FranciscaNeural ro-RO-AlinaNeural ro-RO-EmilNeural tr-TR-AhmetNeural tr-TR-EmelNeural sq-AL-AnilaNeural
sq-AL-IlirNeural uk-UA-OstapNeural uk-UA-PolinaNeural""".split()
FRASI = """che ore sono
quanto manca al prossimo distributore
portami alla stazione centrale
che tempo fa domani a Milano
ricordami di comprare il pane alle sei
quanto fa diciassette per ventitré
chi ha vinto la partita ieri sera
traduci in inglese dov'è il bagno
metti un timer di dieci minuti per la pasta
come si chiama la capitale del Portogallo
cosa vedere a Torino in un pomeriggio
aggiungi alla lista latte uova e caffè
spiegami perché il cielo è blu
a che ora parte il treno per Bologna
quanto costa un biglietto della metro
dimmi una ricetta veloce con le zucchine""".split("\n")
ALTRE = """ciao Claudio come stai
ho salvato tutto sul cloud ieri sera
hai chiuso la porta di casa
è la clausola numero quattro del contratto
ehi raga andiamo a mangiare qualcosa
secondo me domani piove di nuovo
Claudia ha detto che arriva più tardi
ehi ciao da quanto tempo""".split("\n")
# modo: (forza della voce, rumore di gente, rumore di strada, velocità)
MODI = {"normale": (220, 0, 0, "+0%"), "piano": (60, 0, 0, "+0%"), "pianissimo": (28, 0, 0, "+0%"), "forte": (600, 0, 0, "+0%"), "urlato": (1500, 0, 0, "+0%"),
        "bar": (220, 45, 0, "+0%"), "bar pieno": (260, 110, 0, "+0%"), "strada": (220, 0, 120, "+0%"), "veloce": (220, 0, 0, "+45%"), "lento": (220, 0, 0, "-30%"),
        "eco": (150, 0, 0, "+0%"), "mozzata": (220, 0, 0, "+0%")}
R = 16_000
caso = random.Random(7); numeri = np.random.default_rng(7)

async def voce(testo, chi, passo, cancello):
    f = DOVE / "voci" / (hashlib.md5(f"{testo}|{chi}|{passo}".encode()).hexdigest() + ".wav"); f.parent.mkdir(exist_ok=True)
    async with cancello:
        for prova in range(5):
            if f.exists(): break
            try:
                m = f.with_suffix(".mp3"); await edge_tts.Communicate(testo, chi, rate=passo).save(str(m))
                if shutil.which("ffmpeg"): subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", m, "-ar", str(R), "-ac", "1", "-c:a", "pcm_s16le", f], check=True)
                else: subprocess.run(["afconvert", "-f", "WAVE", "-d", f"LEI16@{R}", "-c", "1", m, f], check=True)
                m.unlink()
            except Exception as male:
                if prova == 4: print("manca", chi, testo, male); return None
                await asyncio.sleep(2 * prova + 1)
    b = f.read_bytes(); x = np.frombuffer(b[b.index(b"data") + 8:][: (len(b) - b.index(b"data") - 8) // 2 * 2], np.int16).astype(float)
    forte = np.flatnonzero(np.abs(x) > 300)
    return x[max(forte[0] - 400, 0): forte[-1] + 1600] if len(forte) else None

def forza(x):
    """La forza dei pezzi in cui si parla davvero, come è stata misurata sugli occhiali."""
    p = np.sqrt((x[: len(x) // 320 * 320].reshape(-1, 320) ** 2).mean(1)); return np.median(p[p > p.max() * 0.15])

async def tutto():
    cancello = asyncio.Semaphore(8); prove = []
    for n, chi in enumerate(VOCI):
        for k, modo in enumerate(MODI):
            frase = FRASI[(n * 5 + k) % len(FRASI)]
            # Metà dice il nome all'inglese, metà come è scritto.
            nome = ("Ehi Clod" if chi.startswith("it") else "Hey Claude") if (n + k) % 2 else "Hey Claude"
            prove.append((chi, modo, 1, frase, f"{nome}, {frase}?" if "?" not in frase else frase))
        for k in range(2): prove.append((chi, "normale", 0, ALTRE[(n * 2 + k) % len(ALTRE)], ALTRE[(n * 2 + k) % len(ALTRE)]))
    suoni = await asyncio.gather(*(voce(p[4], p[0], MODI[p[1]][3], cancello) for p in prove))
    gente = np.zeros(R * 60)
    for x in [x for x in suoni if x is not None][::3]:
        da = caso.randrange(len(gente) - len(x)); gente[da: da + len(x)] += x / forza(x)
    gente /= np.sqrt((gente ** 2).mean())
    strada = np.fft.irfft(np.fft.rfft(numeri.standard_normal(R * 60)) / np.maximum(np.fft.rfftfreq(R * 60, 1 / R), 60)); strada /= np.sqrt((strada ** 2).mean())
    with open(DOVE / "elenco.tsv", "w", encoding="utf-8", newline="\n") as elenco:
        for n, ((chi, modo, sveglia, frase, _), x) in enumerate(zip(prove, suoni)):
            if x is None: continue
            f, bar, via, _ = MODI[modo]; x = x / forza(x) * f
            if modo == "mozzata": x = x[int(0.12 * R): -int(0.25 * R)]
            if modo == "eco":
                coda = numeri.standard_normal(int(0.45 * R)) * np.exp(-np.arange(int(0.45 * R)) / (0.09 * R)); coda[0] = 6; x = np.convolve(x, coda / 6); x = x / forza(x) * f
            y = np.concatenate([np.zeros(R * 2), x, np.zeros(R * 5 // 2)]); da = caso.randrange(R * 40)
            y += numeri.standard_normal(len(y)) * 6 + bar * np.resize(gente[da:], len(y)) + via * np.resize(strada[da:], len(y))
            nome = f"{n:03d}.wav"
            with wave.open(str(DOVE / nome), "wb") as w: w.setnchannels(1); w.setsampwidth(2); w.setframerate(R); w.writeframes(np.clip(y, -32768, 32767).astype(np.int16).tobytes())
            print(nome, chi, modo, sveglia, frase, sep="\t", file=elenco)
asyncio.run(tutto())
