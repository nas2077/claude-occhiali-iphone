#!/usr/bin/env bash
# Le prove dell'ascolto di una domanda, sul PC. Serve Swift per Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
sed '/^await wakeTests()/,/^}$/d' ios/OnPhoneHarness/main.swift | sed '/^let journal/,/^}$/d' | sed '/^log("\\(passed/i await domandaTests()' > "$D/main.swift"
swiftc -swift-version 6 -O -o "$D/prova.exe" ios/Lens/OnPhone/Domanda.swift ios/Lens/OnPhone/SpeechEngine.swift ios/OnPhoneHarness/OnPhoneDomanda.swift "$D/main.swift"
"$D/prova.exe"
