# Mettere l'app sull'iPhone gratis

Il programma è [AltKeeper](https://github.com/lgg/altkeeper) (MIT), commit `250f27cdf2fb9f04845cf08a60045746f676ccc5`, letto e compilato qui da sorgente.
La password dell'Apple ID va solo a `gsa.apple.com`. Un servizio esterno (`ani.stikstore.app`) fornisce l'identità di un finto Mac che Apple pretende e non riceve la password.

1. Compilare: `git clone`, `git checkout` del commit, `cargo build --release --locked`, copiare `altkeeper.exe` qui.
2. `installa.ps1 Occhiali.ipa`: abbina l'iPhone col cavo, chiede l'Apple ID, firma, installa e programma il rinnovo serale.

`account.json` contiene la password leggibile solo dall'utente Windows: conviene un Apple ID gratuito fatto apposta.
Un Apple ID gratuito tiene al massimo 3 app. L'iPhone deve avere la modalità sviluppatore attiva e stare la sera sul Wi-Fi di casa.
La chiave di Claude entra nell'app qui sul PC (`prepara.py`), mai su GitHub.

`altkeeper.exe` è lgg/altkeeper 250f27c più `altkeeper-nostro.patch`: dal dicembre 2026 Apple risponde 503 a chi si presenta con `macOS;` o `com.apple.dt.Xcode`; la correzione è quella di isideload 1.0.2. Prova del 30/12/2026 con un account inventato: programma vecchio 503, nuovo 200.
La stessa correzione fa passare la copia dell app dal cavo classico (`install-usb`): il tunnel si piantava a 0%. App installata sull iPhone vero il 30/12/2026.
