#!/usr/bin/env bash
# Le prove dell'teleprompter dietro alla voce e dei posti, sul PC. Serve Swift per Windows.
set -euo pipefail
cd "$(dirname "$0")/.."
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT
sed '/^await wakeTests()/,/^}$/d' ios/OnPhoneHarness/main.swift | sed '/^let journal/,/^}$/d' | sed '/^log("\\(passed/i await seguiTests()' > "$D/main.swift"
swiftc -swift-version 6 -O -o "$D/prova.exe" ios/Lens/OnPhone/{ScriptAligner,Seguito,Posti,Segnalibro}.swift ios/OnPhoneHarness/OnPhoneSegui.swift "$D/main.swift"
"$D/prova.exe"
