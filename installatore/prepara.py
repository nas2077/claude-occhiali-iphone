"""Mette dentro l'app la porta del Claude di Anas (indirizzo e chiave), qui sul PC e subito prima della firma.
Uso: python prepara.py Occhiali.ipa  ->  Occhiali-pronta.ipa"""
import json, sys, zipfile
from pathlib import Path

qui = Path(__file__).resolve().parent
segreto = json.loads((qui.parent.parent / "claude-occhiali/pc/segreto.json").read_text("utf8"))
porta = {"indirizzo": "https://claude-cervello.bail.workers.dev/v1", "chiave": segreto["spare"]}
if len(sys.argv) < 2:
    sys.exit(__doc__)
prima = Path(sys.argv[1]); dopo = prima.with_name(prima.stem + "-pronta.ipa")
with zipfile.ZipFile(prima) as da, zipfile.ZipFile(dopo, "w", zipfile.ZIP_DEFLATED) as a:
    app = next(n.split("/")[1] for n in da.namelist() if n.startswith("Payload/") and ".app/" in n)
    for voce in da.infolist():
        if voce.filename != f"Payload/{app}/porta.json":
            a.writestr(voce, da.read(voce))
    a.writestr(f"Payload/{app}/porta.json", json.dumps(porta))
print(dopo)
