"""Gli stessi tre caratteri, ridotti a quello che l'app mostra delle lenti e col nome cambiato, come vuole la loro licenza.

    python -I per-app.py sofia.ttf inter.ttf nunito.ttf cartella"""
import os, sys
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

TESTO = [*range(0x20, 0x7F), *range(0xA1, 0x100), *map(ord, "€‘’“”–—…•ŒœŠšŽž")]
CIFRE = [ord(c) for c in "0123456789:-%.,"]
for file, nome, quali in zip(sys.argv[1:4], ("LenteAlte", "LentePiene", "LenteTonde"), (TESTO, CIFRE, CIFRE)):
    f = TTFont(file)
    o = Options(); o.layout_features = ["kern", "mark", "ccmp"]; o.name_IDs = [0, 1, 2, 4, 6, 13, 14]; o.hinting = False; o.notdef_outline = True
    s = Subsetter(o); s.populate(unicodes=quali); s.subset(f)
    for r in f["name"].names:
        if r.nameID in (1, 4, 6): r.string = nome
        if r.nameID == 2: r.string = "Regular"
    f.save(os.path.join(sys.argv[4], nome + ".ttf"))
    print(nome, f["hhea"].ascent, f["hhea"].descent, f["head"].unitsPerEm, f["OS/2"].sCapHeight)
