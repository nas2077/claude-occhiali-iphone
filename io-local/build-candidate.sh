#!/usr/bin/env bash
# Build the dual-payload OTA candidate for stock 1.0.8.22 from this tree and audit it offline.
# Needs the original stock OTA zip (not in the repo: it is RayNeo's firmware).
# Writes only under firmware/target/ unless OUT is set. Never talks to the glasses.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
STOCK_ZIP="${STOCK_ZIP:-$HOME/.hermes/work/rayneo-io-re/firmware/Strix-OS-1.0.8.22-original.zip}"
OUT="${OUT:-$here/firmware/target/candidate/io-local-dual-1.0.8.22.zip}"
work="$here/firmware/target/dual-10822"
mkdir -p "$work" "$(dirname "$OUT")"

python3 -I - "$STOCK_ZIP" "$work" <<'EOF'
import sys, zipfile
source, work = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(source) as stock:
    open(f"{work}/stock_nuttx_ap.bin", "wb").write(stock.read("nuttx_ap.bin"))
    open(f"{work}/bt_radio.bin", "wb").write(stock.read("nand_d7d52b8942f46328550b0da95c9b9ce8.bin"))
EOF

cd "$here/firmware"
cargo build --offline --locked --release -p io-local-mux
# Each build names itself, so Lens can tell whether the glasses already run this one.
version="io-local $(date -u +%y%m%d.%H%M)"
IO_LOCAL_OS_VERSION="$version" IO_LOCAL_LINKER_SCRIPT=link-mux-10822.ld IO_LOCAL_BT_RADIO_EXTERNAL=1 \
  cargo build --offline --locked --release -p io-local-firmware --target thumbv8m.main-none-eabihf

release=target/thumbv8m.main-none-eabihf/release
python3 tools/pack_dual_10822.py --stock-ap "$work/stock_nuttx_ap.bin" --bt-radio "$work/bt_radio.bin" \
  --mux-elf "$release/io-local-mux" --io-local-elf "$release/io-local-firmware" --out-dir "$work"
python3 "$here/tools/make_candidate.py" --stock-zip "$STOCK_ZIP" --dual-ap "$work/nuttx_ap.bin" --out "$OUT"
# What Lens sends to glasses already running io-local: the io-local part alone, with its name.
python3 - "$work/io-local-payload.json" "$version" <<'EOF2'
import json, sys
info = json.load(open(sys.argv[1]))
info["version"] = sys.argv[2]
json.dump(info, open(sys.argv[1], "w"), indent=2)
EOF2
