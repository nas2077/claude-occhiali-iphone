"""Mette dentro l'app la porta del Claude di Anas (indirizzo e chiave) e il nostro firmware, qui sul PC e subito prima della firma.
Uso: python prepara.py Occhiali.ipa  ->  Occhiali-pronta.ipa"""
import json, sys, zipfile
from pathlib import Path

qui = Path(__file__).resolve().parent
segreto = json.loads((qui.parent.parent / "claude-occhiali/pc/segreto.json").read_text("utf8"))
porta = {"indirizzo": "https://claude-cervello.bail.workers.dev/v1", "chiave": segreto["spare"],
         "accesso": "https://claude-cervello.bail.workers.dev/a/" + segreto["stanza"]}
if len(sys.argv) < 2:
    sys.exit(__doc__)
prima = Path(sys.argv[1]); dopo = prima.with_name(prima.stem + "-pronta.ipa")
firmware = sorted((qui / "firmware").glob("*"))
if len(firmware) != 4:
    sys.exit("Manca il firmware: python installatore/firmware.py")
nostri = {"porta.json": json.dumps(porta), **{f.name: f.read_bytes() for f in firmware}}
with zipfile.ZipFile(prima) as da, zipfile.ZipFile(dopo, "w", zipfile.ZIP_DEFLATED) as a:
    app = next(n.split("/")[1] for n in da.namelist() if n.startswith("Payload/") and ".app/" in n)
    for voce in da.infolist():
        if voce.filename not in {f"Payload/{app}/{nome}" for nome in nostri}:
            a.writestr(voce, da.read(voce))
    for nome, dati in nostri.items():
        a.writestr(f"Payload/{app}/{nome}", dati)
print(dopo)
