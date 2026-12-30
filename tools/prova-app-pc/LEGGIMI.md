# Compilare l'app iPhone sul PC, senza Mac

`finti/` imita i pezzi di Apple (SwiftUI, UIKit, MapKit...) quanto basta al compilatore Swift di Windows per controllare i tipi. Non produce un'app.

1. Una volta: `moduli.ps1` coi nomi dei file in `finti/`, in quest'ordine: CoreGraphics UniformTypeIdentifiers UIKit CoreLocation SwiftUI, poi gli altri.
2. `bash confronta.sh '.'`: compila l'app originale (commit `a8f6dfe`) e la nostra e mostra solo gli errori nuovi. Il filtro restringe i file, per esempio `'Lens/Views/'`.

Il 30/12/2026: nessun errore nuovo.
Non vede: scorciatoie Siri (`Intents.swift`), Bluetooth, voce di Apple e WebKit.
