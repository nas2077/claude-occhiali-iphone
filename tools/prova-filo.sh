#!/usr/bin/env bash
# Il codice vero del telefono parla col firmware vero, sul PC e senza radio. Serve Swift per Windows.
# prova-filo.sh [pezzo del nome delle prove]: ognuna coi suoi occhiali, otto insieme.
set -euo pipefail
cd "$(dirname "$0")/.."
T=${FILO:-${TMPDIR:-/tmp}/filo}; mkdir -p "$T/src"; rm -f "$T"/src/*.swift
export PATH="$HOME/.cargo/bin:$PATH" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$T/target}" IO_LOCAL_TEST_FONT="$PWD/occhiali-finti/src/occhiali.ttf"
(cd io-local/firmware && cargo build -q --target x86_64-pc-windows-msvc -p io-local-desktop-sim --bin rnlink_stdio > "$T/rust.log" 2>&1) &
RUST=$!
for f in RNLink GlassesSession GlassesWire GlassesBridge NavMap NotifyApps LinkJournal RelayCall Gesti GlassesBackup CompassSetup CompassKeep ExtraMemory GlassesAudio MirrorWire OwnSettings PieceQueue RelayAddress BrainMode DashboardWire HostedWire; do [ -f ios/Lens/Link/$f.swift ] && sed 's/^import CryptoKit.*//; s/^import Foundation$/import Foundation; import FoundationNetworking/' ios/Lens/Link/$f.swift > "$T/src/$f.swift"; done
sed -i "/waitsForConnectivity =/d" "$T/src/GlassesBackup.swift"
# Delle schermate fatte qui serve solo il messaggio, non chi le porta.
sed -i '/^\/\/\/ One connection.s dashboards/,$d; s/HostedZip.crc32(\[UInt8\](layout))/UInt32(0)/' "$T/src/DashboardWire.swift"
for f in Model/Testi OnPhone/Segnalibro OnPhone/Seguito OnPhone/ScriptAligner OnPhone/Posti; do sed 's/^import Foundation$/import Foundation; import FoundationNetworking/' ios/Lens/$f.swift > "$T/src/$(basename $f).swift"; done
cp tools/prova-app-pc/finti/IoLocalCelt.swift ios/Lens/OnPhone/Install/InvioAPezzi.swift ios/Lens/OnPhone/Install/StockFile.swift tools/prova-filo/*.swift "$T/src/"; sed -i '/^import CryptoKit/d; /^\/\/\/ RayNeo.s own update file/,$d' "$T/src/StockFile.swift"
E1=0; swiftc -swift-version 6 -Onone -o "$T/filo.exe" "$T"/src/*.swift > "$T/swift.log" 2>&1 || E1=1
# Mai le prove col firmware di prima.
wait $RUST || { grep -E "^error" -A8 "$T/rust.log"; exit 1; }
[ $E1 = 0 ] || { grep "error:" "$T/swift.log" | sort -u | head -40; exit 1; }
R="$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/debug/rnlink_stdio.exe"
"$T/filo.exe" "$R" --elenco | tr -d '\r' | { grep -F -- "${1:-}" || true; } > "$T/elenco.txt"
xargs -d '\n' -P 8 -I{} "$T/filo.exe" "$R" {} < "$T/elenco.txt" | grep -v "passate" | tee "$T/esito.txt" || true
echo "$(grep -c '^ok' "$T/esito.txt" || true) su $(wc -l < "$T/elenco.txt")"
[ "$(grep -c '^ok' "$T/esito.txt")" = "$(wc -l < "$T/elenco.txt")" ]
