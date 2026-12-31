"""`python voti.py elenco.tsv capito.tsv`: parole sbagliate su cento e «Hey Claude» sentiti, per modo di parlare e per modello."""
import collections, re, sys, unicodedata
sys.stdout.reconfigure(encoding="utf-8")
NUMERI = {"17": "diciassette", "23": "ventitre", "10": "dieci", "6": "sei", "4": "quattro", "6:00": "sei", "18:00": "sei", "x": "per", "×": "per"}
SVEGLIA = re.compile(r"^\W*(?:hey|hay|hi|ok|okay|ehi|ei|hei|ehy|e|he|eh)?[\s,.!]*(?:claude|claud|clawd|i?cloud|clod|clode|clodd|cloude|claudio|klaud|klod|klode|claudia|claudi|cloth|clot|glod|cloe)\b", re.I)
def parole(t):
    t = unicodedata.normalize("NFKD", t.lower().replace("’", "'")); t = "".join(c for c in t if not unicodedata.combining(c))
    return [NUMERI.get(p, p) for p in re.findall(r"[a-z0-9:×]+", t)]
def sbagli(a, b):
    r = list(range(len(b) + 1))
    for i, x in enumerate(a):
        n = [i + 1]
        for j, y in enumerate(b): n.append(min(n[j] + 1, r[j + 1] + 1, r[j] + (x != y)))
        r = n
    return r[-1]
# Le voci arabe e ucraine leggono le lettere latine a caso: non le capirebbe nessuno, non sono un accento. Non si contano.
def gruppo(chi): return "italiano" if chi.startswith("it") or "Multilingual" in chi else "" if chi[:2] in ("ar", "uk") else "accento forte"
vero = {r[0]: r for r in (l.rstrip("\n").split("\t") for l in open(sys.argv[1], encoding="utf-8"))}
conti = collections.defaultdict(lambda: [0, 0, 0, 0, 0]); false = collections.Counter(); male = collections.defaultdict(list); voci = collections.defaultdict(lambda: [0, 0])
for l in open(sys.argv[2], encoding="utf-8"):
    nome, modello, clic, voce, tutto, tempo = l.rstrip("\n").split("\t"); _, chi, modo, sveglia, frase = vero[nome]
    if sveglia == "0":
        false[modello] += bool(voce); male[modello + " svegliato per sbaglio"] += [tutto] if voce else []; continue
    p = parole(frase); e = min(sbagli(parole(SVEGLIA.sub("", clic)), p), sbagli(parole(clic), p), len(p))
    g = gruppo(chi)
    if not g: continue
    for k in ((f"{modello} {g}", modo), (f"{modello} {g}", "TUTTI")):
        c = conti[k]; c[0] += len(p); c[1] += e; c[2] += 1; c[3] += bool(voce); c[4] += float(tempo)
    voci[modello, chi][0] += len(p); voci[modello, chi][1] += e
    if not voce: male[f"{modello} {g} non svegliato"].append(f"[{modo}] {tutto}")
for (modello, modo), (n, e, q, s, t) in sorted(conti.items()): print(f"{modello:28} {modo:11} giuste {100 - 100 * e / n:5.1f}%   Hey Claude {s:3}/{q:<3}  {t / q:.2f} s")
for (modello, chi), (n, e) in sorted(voci.items()):
    if chi.startswith("it"): print(f"{modello:14} {chi:22} giuste {100 - 100 * e / n:5.1f}%")
print("svegliato per sbaglio:", dict(false), "su", sum(r[3] == "0" for r in vero.values()))
for k, v in male.items(): print("\n" + k, len(v)); print("\n".join("   " + x for x in v[:25]))
