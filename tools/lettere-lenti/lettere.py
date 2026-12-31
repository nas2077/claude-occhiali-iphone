"""Le lettere grandi delle lenti, dai caratteri liberi (OFL) al formato minimo che il firmware disegna da sé.

    python -I lettere.py sofia.ttf inter.ttf nunito.ttf uscita.bin

Unità: CAPO per l'altezza di una maiuscola (o di una cifra), y in giù, zero sulla base.
File: per ogni serie, u16 quante lettere, u16 quante coppie; le coppie (u8 prima, u8 seconda, i8 quanto); poi per ogni lettera u16 codice, u16 larghezza, u16 dove; poi i disegni.
Disegno: u8 contorni; per ognuno u8 punti, poi i punti: varint(zigzag(dx) * 2 + sulla_curva), varint(zigzag(dy)).
Due punti fuori curva di seguito hanno in mezzo un punto sulla curva, come nei TrueType."""
import struct, sys
from fontTools.ttLib import TTFont
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.boundsPen import BoundsPen

CAPO = 400
TESTO = [chr(c) for c in range(0x20, 0x7F)] + [chr(c) for c in range(0xA1, 0x100) if c not in (0xAD, 0xD7, 0xF7, 0xA6, 0xA8, 0xAC, 0xAF, 0xB4, 0xB8)] + list("€‘’“”–—…•ŒœŠšŽž")
CIFRE = list("0123456789:-%.,")

def varint(n):
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128); n >>= 7
    return bytes(out + bytes([n]))
def zz(n): return n * 2 if n >= 0 else -n * 2 - 1

VICINE = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,'’-:?!àèéìòùÈ"

def coppie(f, cmap, k, tab):
    """Le coppie che il carattere avvicina o allontana di almeno 14 unità: numero della prima, della seconda, quanto (i8 x 1)."""
    g = f["GPOS"].table; quali = {i for r in g.FeatureList.FeatureRecord if r.FeatureTag == "kern" for i in r.Feature.LookupListIndex}
    subs = [st.ExtSubTable if st.LookupType == 9 else st for i in sorted(quali) for st in g.LookupList.Lookup[i].SubTable]
    def kern(a, c):
        for st in subs:
            if st.LookupType != 2 or a not in st.Coverage.glyphs: continue
            if st.Format == 1:
                for r in st.PairSet[st.Coverage.glyphs.index(a)].PairValueRecord:
                    if r.SecondGlyph == c: return getattr(r.Value1, "XAdvance", 0) or 0
            else: return getattr(st.Class1Record[st.ClassDef1.classDefs.get(a, 0)].Class2Record[st.ClassDef2.classDefs.get(c, 0)].Value1, "XAdvance", 0) or 0
        return 0
    n = {chr(t[0]): i for i, t in enumerate(tab)}; out = []
    for a in VICINE:
        for c in VICINE:
            v = round(kern(cmap[ord(a)], cmap[ord(c)]) * k)
            if abs(v) >= 14: out.append((n[a], n[c], max(-127, min(127, v))))
    return b"".join(struct.pack("<BBb", *x) for x in sorted(out))

def serie(file, lettere, vicine=False):
    f = TTFont(file); gs = f.getGlyphSet(); cmap = f.getBestCmap()
    b = BoundsPen(gs); gs[cmap[ord("H")]].draw(b); k = CAPO / b.bounds[3]
    tab, dati = [], bytearray(); viste = {}
    for ch in lettere:
        if ord(ch) not in cmap: print("manca", ch, file=sys.stderr); continue
        nome = cmap[ord(ch)]; pen = DecomposingRecordingPen(gs); gs[nome].draw(pen)
        contorni, qui = [], []
        for op, a in pen.value:
            if op == "moveTo": qui = [(a[0], 1)]
            elif op == "lineTo": qui.append((a[0], 1))
            elif op == "qCurveTo":
                if a[-1] is None: qui = [(p, 0) for p in a[:-1]]
                else: qui += [(p, 0) for p in a[:-1]] + [(a[-1], 1)]
            elif op in ("closePath", "endPath"):
                if len(qui) > 1 and qui[0] == qui[-1]: qui.pop()
                if len(qui) > 1: contorni.append(qui)
            else: raise SystemExit("curva non prevista " + op)
        d = bytearray([len(contorni)])
        for c in contorni:
            assert len(c) < 256
            while not c[0][1] and any(p[1] for p in c): c = c[1:] + c[:1]
            assert c[0][1], ch
            d.append(len(c)); x = y = 0
            for (px, py), su in c:
                nx, ny = round(px * k), round(-py * k)
                d += varint(zz(nx - x) * 2 + su) + varint(zz(ny - y)); x, y = nx, ny
        d = bytes(d)
        if d not in viste: viste[d] = len(dati); dati += d
        tab.append((ord(ch), round(f["hmtx"][nome][0] * k), viste[d]))
    tab.sort()
    kern = coppie(f, cmap, k, tab) if vicine else b""
    return struct.pack("<HH", len(tab), len(kern) // 3) + kern + b"".join(struct.pack("<HHH", *t) for t in tab) + bytes(dati)

sofia, inter, nunito, uscita = sys.argv[1:]
pezzi = [serie(sofia, TESTO, True), serie(inter, CIFRE), serie(nunito, CIFRE)]
testa = struct.pack("<HHH", 6, 6 + len(pezzi[0]), 6 + len(pezzi[0]) + len(pezzi[1]))
open(uscita, "wb").write(testa + b"".join(pezzi)); print([len(p) for p in pezzi])
