"""Prepara il nostro firmware da mettere dentro l'app: i quattro file finiscono in installatore/firmware/ (mai su GitHub).
Prima: STOCK_ZIP=... io-local/build-candidate.sh. Poi: python installatore/firmware.py
Usa make_release.py, che ricostruisce il pacchetto come lo farà il telefono e rifà tutti i controlli."""
import shutil, stat, sys, time, types
from pathlib import Path
qui = Path(__file__).resolve().parent
sys.path.insert(0, str(qui.parent / "io-local/tools"))
import make_release as m
m.private_names = lambda: {}          # non si pubblica: resta su questo PC e nel telefono di Anas
prima = Path.stat
Path.stat = lambda self, **k: types.SimpleNamespace(st_mode=prima(self, **k).st_mode & ~0o077) if self.name == "firma.pem" else prima(self, **k)  # su Windows i permessi li tiene icacls
m.ROOT = qui.parent / "io-local"      # la cartella d'uscita sta nel progetto, ignorata da git
fuori = qui / "firmware"
costruito = qui.parent / "io-local/firmware/target/dual-10822/io-local-payload.json"
if time.time() - costruito.stat().st_mtime > 1800:
    sys.exit("Il firmware costruito ha più di mezz'ora: prima build-candidate.sh, e guarda che finisca bene.")
shutil.rmtree(fuori, ignore_errors=True)
sys.argv = ["", "--stock-zip", str(qui.parent.parent / "rayneo-io-archivio/firmware/originali/Strix-OS-1.0.8.22-original.zip"),
            "--key", str(Path.home() / ".config/occhiali/firma.pem"), "--min-lens", "1", "--notes", (qui / "novita.txt").read_text(encoding="utf-8").strip(), "--out", str(fuori)]
m.main()
