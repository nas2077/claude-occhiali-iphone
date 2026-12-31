"""Le vie vere intorno a un punto, come le manda l'app (`Strade.swift`, `NavMap.swift`), per guardare la mappa disegnata dagli occhiali.

python strada_vera.py <file da scrivere>     Piazza del Duomo a Milano, con un percorso per via Torino.
"""
import json, math, sys, urllib.parse, urllib.request

LAT, LON = 45.4627, 9.1868
VIE = "motorway|trunk|primary|secondary|tertiary|unclassified|residential|living_street|pedestrian|cycleway"
TIPO = {"motorway": 0, "trunk": 0, "primary": 0, "secondary": 1, "tertiary": 1, "unclassified": 2, "residential": 2}
domanda = f'[out:json][timeout:12];way(around:700,{LAT:.3f},{LON:.3f})[highway~"^({VIE})(_link)?$"];out tags geom qt 600;'
corpo = urllib.parse.urlencode({"data": domanda}).encode()
for porta in ("https://overpass-api.de/api/interpreter", "https://overpass.private.coffee/api/interpreter"):
    try:
        dati = json.load(urllib.request.urlopen(urllib.request.Request(porta, corpo, {"User-Agent": "occhiali/1.0"}), timeout=25))
        break
    except OSError as guasto:
        print(porta, guasto)


def quadro(p):
    x = round((p["lon"] - LON) * 111320 * math.cos(math.radians(LAT)) / 5) + 128
    y = round((p["lat"] - LAT) * 111320 / 5) + 128
    return (x, y) if 0 <= x <= 255 and 0 <= y <= 255 else None


def esa(punti):
    return "".join(f"{x:02x}{y:02x}" for x, y in punti)


vie, torino = [], []
for pezzo in dati["elements"]:
    punti = [q for p in pezzo.get("geometry", []) if p and (q := quadro(p))]
    punti = [p for n, p in enumerate(punti) if n == 0 or p != punti[n - 1]][:32]
    if len(punti) < 2:
        continue
    lunga = sum(math.dist(a, b) for a, b in zip(punti, punti[1:]))
    vicina = min(math.dist(p, (128, 128)) for p in punti)
    tipo = TIPO.get(pezzo["tags"]["highway"].replace("_link", ""), 3)
    if lunga >= 5:
        vie.append((vicina * 5 + tipo * 60 - min(lunga * 5, 300) * 0.2, f"{tipo}{esa(punti)}"))
    if pezzo["tags"].get("name") == "Via Torino":
        torino += punti
# I tratti di una via non sono in fila: si va sempre avanti, un punto ogni dieci metri come fa l'app.
torino, fila = sorted(set(torino), key=lambda p: math.dist(p, (128, 128))), [(128, 128)]
for p in torino:
    if math.dist(p, fila[-1]) > 7 and math.dist(p, (128, 128)) > math.dist(fila[-1], (128, 128)):
        fila.append(p)
gira = math.atan2(fila[3][0] - 128, fila[3][1] - 128)
segno = lambda v: f"{round(v * 127) & 255:02x}"
righe = ["180 m|Svolta a destra in Via Palla|1.4 km - 6 min - arrivo 09:47|sinistra in Via San Maurilio|verso Colonne di San Lorenzo|right",
         "8080" + segno(math.cos(gira)) + segno(math.sin(gira)), esa(fila[:12] + [(fila[11][0] - 14, fila[11][1] + 9), (fila[11][0] - 30, fila[11][1] + 14)])]
righe += [v for _, v in sorted(vie)[:60]]
open(sys.argv[1], "w", encoding="utf-8").write("\n".join(righe))
print(len(vie), "vie,", len(fila), "punti di Via Torino")
