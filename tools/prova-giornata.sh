#!/usr/bin/env bash
# Le prove del life log sul PC: compila `Giornata.swift` con le sue prove e le fa girare. Serve Swift per Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
sed '/^await wakeTests()/,/^}$/d' ios/OnPhoneHarness/main.swift | sed '/^let journal/,/^}$/d' | sed '/^log("\\(passed/i await giornataTests()' > "$D/main.swift"
swiftc -swift-version 6 -O -o "$D/prova.exe" ios/Lens/OnPhone/Giornata.swift ios/OnPhoneHarness/OnPhoneGiornata.swift "$D/main.swift"
"$D/prova.exe"
