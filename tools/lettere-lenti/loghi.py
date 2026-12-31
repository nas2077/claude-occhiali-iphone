"""I loghi di Claude (U+E000) e ChatGPT (U+E001) in fondo alle lettere alte di `lettere.bin`, disegnati come lettere.

    python -I loghi.py claude.svg chatgpt.svg lettere.bin

Rifatto, sostituisce quelli di prima. Il formato è quello di `lettere.py`; un logo è alto quanto una maiuscola."""
import re, struct, sys
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.svgLib.path import parse_path

CAPO, LATO, TOLLERA = 400, 24, 1.6

def varint(n):
    out = bytearray()
    while n > 127: out.append(n & 127 | 128); n >>= 7
    return bytes(out + bytes([n]))
def zz(n): return n * 2 if n >= 0 else -n * 2 - 1

class Ingrandita:
    """Dalla griglia di 24 alle unità delle lettere: zero sulla base."""
    def __init__(self, pen): self.pen = pen
    def p(self, q): return (q[0] * CAPO / LATO, q[1] * CAPO / LATO - CAPO)
    def moveTo(self, a): self.pen.moveTo(self.p(a))
    def lineTo(self, a): self.pen.lineTo(self.p(a))
    def curveTo(self, *a): self.pen.curveTo(*map(self.p, a))
    def qCurveTo(self, *a): self.pen.qCurveTo(*map(self.p, a))
    def closePath(self): self.pen.closePath()
    def endPath(self): self.pen.closePath()

def disegno(svg):
    pen = DecomposingRecordingPen({})
    parse_path(re.search(r' d="([^"]+)"', open(svg, encoding="utf-8").read()).group(1), Ingrandita(Cu2QuPen(pen, TOLLERA)))
    contorni, qui, parole = [], [], 0
    for op, a in pen.value:
        if op == "moveTo": qui = [(a[0], 1)]
        elif op == "lineTo": qui.append((a[0], 1))
        elif op == "qCurveTo": qui += [(p, 0) for p in a[:-1]] + [(a[-1], 1)]
        elif op == "closePath":
            c = []
            for (x, y), su in qui:
                q = (round(x), round(y), su)
                if not c or q[:2] != c[-1][:2]: c.append(q)
            if len(c) > 1 and c[0][:2] == c[-1][:2]: c.pop()
            contorni.append(c)
    d = bytearray([len(contorni)])
    for c in contorni:
        assert len(c) < 256 and c[0][2]
        d.append(len(c)); x = y = 0
        for nx, ny, su in c:
            d += varint(zz(nx - x) * 2 + su) + varint(zz(ny - y)); x, y = nx, ny
            parole += 3 if su else 5
    print(svg, len(contorni), "contorni", sum(map(len, contorni)), "punti", len(d), "byte, circa", parole, "parole")
    return bytes(d)

claude, chatgpt, file = sys.argv[1:]
b = open(file, "rb").read(); inizi = struct.unpack_from("<HHH", b)
pezzi = [b[a:z] for a, z in zip(inizi, (*inizi[1:], len(b)))]
quante, coppie = struct.unpack_from("<HH", pezzi[0]); tab = 4 + coppie * 3
righe = [struct.unpack_from("<HHH", pezzi[0], tab + i * 6) for i in range(quante)]; dati = pezzi[0][tab + quante * 6:]
vecchi = [r for r in righe if r[0] >= 0xE000]
if vecchi: dati = dati[:min(r[2] for r in vecchi)]
righe = [r for r in righe if r[0] < 0xE000]
for codice, svg in ((0xE000, claude), (0xE001, chatgpt)):
    righe.append((codice, CAPO, len(dati))); dati += disegno(svg)
primo = struct.pack("<HH", len(righe), coppie) + pezzi[0][4:tab] + b"".join(struct.pack("<HHH", *r) for r in righe) + dati
testa = struct.pack("<HHH", 6, 6 + len(primo), 6 + len(primo) + len(pezzi[1]))
open(file, "wb").write(testa + primo + pezzi[1] + pezzi[2]); print("prima", len(b), "adesso", len(testa + primo + pezzi[1] + pezzi[2]))
