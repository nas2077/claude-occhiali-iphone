#!/usr/bin/env python3
"""Pack a fail-safe Dual-Payload Strix OS 1.0.8.22 + io-local boot mux + io-local + BTRD image,
or pack a standalone ~160 KiB `io-local-payload.bin` for 5-second BLE Fast Rust OTA!

8 KiB sector-isolated layout inside 1.0.8.22 `/dev/ap` (`0x30190000 .. 0x30D50000`, 12,032 KiB):
  0x000000 .. 0x908A40 (0x10190000): Stock 1.0.8.22 nuttx_ap.bin (3 tiny 4B hooks; NEVER touched by Fast OTA)
  0x908A40 .. 0x90A000             : 0xFF padding
  0x90A000 .. 0x90C000 (0x10A9A000): io-local boot mux (8 KiB sector; verifies ORNG CRC-32; NEVER touched by Fast OTA)
  0x90C000 .. 0x9CA000 (0x10A9C000): io-local Rust OS (760 KiB Fast-OTA slot, 8 KiB aligned, head='ORNG')
  0x9CA000 .. 0xA6A000 (0x30B5A000): BTRD Static BT Radio partition (640 KiB, 16B hdr + 613,996 B bt_radio.bin)
  0xA6A000 .. 0xA6C000 (0x30BFA000): 8 KiB One-Shot Trial Latch + Flight Recorder sector (re-armed by Fast OTA)
  0xA6C000 .. 0xA6E000 (0x30BFC000): 8 KiB isolated BES v5 Footer sector (footer @ 0xA6DFF8; NEVER touched!)
"""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import zlib

STOCK_AP_EXPECTED_LEN = 9_472_576
STOCK_AP_EXPECTED_MD5 = "7c9fc6a9b2778f34b20da3e0e1c17b53"
STOCK_ENTRY_LITERAL_OFF = 0x64
STOCK_ORIGINAL_ENTRY = 0x1019_0015

# Stock 1.0.8.22 `ota_validation_confirm()` end syslog call:
#   0x10823CCA (file 0x693CCA): `f48c fc9f` (`bl 0x104B060C`)
STOCK_CONFIRM_BL_OFF = 0x693_CCA
STOCK_CONFIRM_BL_VMA = 0x1019_0000 + STOCK_CONFIRM_BL_OFF
STOCK_CONFIRM_BL_ORIG = bytes.fromhex("8cf49ffc")

# Stock 1.0.8.22 `sendGlassOsVersionReplyInternal` OsVersion cJSON_AddStringToObject call:
#   0x108168F0 (file 0x6868F0): `f6d6 f9e6` (`bl 0x106ECCC0`)
STOCK_OSVER_BL_OFF = 0x686_8F0
STOCK_OSVER_BL_VMA = 0x1019_0000 + STOCK_OSVER_BL_OFF
STOCK_OSVER_BL_ORIG = bytes.fromhex("d6f6e6f9")

MUX_FILE_OFF = 0x90A_000
MUX_XIP_ADDR = 0x10A9_A000
MUX_THUMB_ENTRY = MUX_XIP_ADDR | 1
MUX_POST_CONFIRM_ADDR = MUX_XIP_ADDR + 0x100
MUX_DIAG_OSVER_ADDR = MUX_XIP_ADDR + 0x200
MUX_MAX_SIZE = 0x1000

IO_LOCAL_FILE_OFF = 0x90C_000
IO_LOCAL_XIP_ADDR = 0x10A9_C000
IO_LOCAL_EXPECTED_TRAMPOLINE = IO_LOCAL_XIP_ADDR + 0x15
IO_LOCAL_MAX_SIZE = 0x000B_E000  # 760 KiB (`0x90C000..0x9CA000`)
IO_LOCAL_MAGIC = 0x4F52_4E47     # "ORNG"

BTRD_FILE_OFF = 0x9CA_000      # 0x30B5_A000
BTRD_MAX_SIZE = 0x000A_0000    # 640 KiB (`0x9CA000..0xA6A000`)
BTRD_MAGIC = 0x4452_5442       # "BTRD"
BTRD_SUPPORTED_LENS = (613_996, 625_364)

LATCH_FILE_OFF = 0xA6A_000     # 0x30BF_A000 (dedicated 8 KiB sector)
FOOTER_FILE_OFF = 0xA6C_000    # 0x30BF_C000 (dedicated 8 KiB sector)
TOTAL_IMAGE_SIZE = 0xA6E_000   # 10,936,320 B (< 0xBC0000 = 12,320,768 B)

BES_FOOTER_MAGIC = 0xBE57_341D
BES_AP_UNCACHED = 0x3019_0000


def find_objcopy() -> str:
    for cand in (
        r"Y:\Program Files\LLVM\bin\llvm-objcopy.exe",
        shutil.which("llvm-objcopy"),
        shutil.which("rust-objcopy"),
    ):
        if cand and Path(cand).exists():
            return str(cand)
    # Fallback to rustup's bundled llvm-objcopy (Windows .exe or Linux/macOS binary)
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    for name in ("llvm-objcopy.exe", "llvm-objcopy"):
        for p in Path(sysroot).rglob(name):
            if p.is_file():
                return str(p)
    raise FileNotFoundError("llvm-objcopy not found")


def encode_thumb2_bl(site_vma: int, target_vma: int) -> bytes:
    """Encode 32-bit Thumb-2 BL from `site_vma` to `target_vma`."""
    diff = target_vma - (site_vma + 4)
    if (diff & 1) != 0 or not (-16_777_216 <= diff <= 16_777_214):
        raise ValueError(f"BL target out of range: {site_vma:#x} -> {target_vma:#x} (diff={diff:#x})")
    s = (diff >> 24) & 1
    i1 = (diff >> 23) & 1
    i2 = (diff >> 22) & 1
    j1 = (~(i1 ^ s)) & 1
    j2 = (~(i2 ^ s)) & 1
    imm10 = (diff >> 12) & 0x3FF
    imm11 = (diff >> 1) & 0x7FF
    hw1 = 0xF000 | (s << 10) | imm10
    hw2 = 0xD000 | (j1 << 13) | (j2 << 11) | imm11
    return struct.pack("<HH", hw1, hw2)


def elf_to_bin(objcopy: str, elf: Path, out_bin: Path) -> bytes:
    subprocess.run([objcopy, "-O", "binary", str(elf), str(out_bin)], check=True)
    return out_bin.read_bytes()


def compute_io_local_payload_crc32(buf: bytes | bytearray) -> int:
    """IEEE 802.3 CRC-32 over `[0x00..0x20] + [0x24..len]` matching `io-local boot mux`."""
    c = zlib.crc32(buf[0:0x20], 0)
    c = zlib.crc32(buf[0x24:], c)
    return c & 0xFFFF_FFFF


def prepare_io_local_payload(objcopy: str, io_local_elf: Path, out_dir: Path) -> tuple[bytes, int, str]:
    raw = bytearray(elf_to_bin(objcopy, io_local_elf, out_dir / "io-local-payload.raw"))
    (out_dir / "io-local-payload.raw").unlink(missing_ok=True)
    # Pad to 4-byte multiple so 32-bit CRC-32 loop in io-local boot mux reads cleanly.
    while len(raw) % 4 != 0:
        raw.append(0xFF)
    if not (4096 <= len(raw) <= IO_LOCAL_MAX_SIZE):
        raise ValueError(f"io-local payload size {len(raw)} out of range (4096..{IO_LOCAL_MAX_SIZE})")
    io_local_tramp = struct.unpack_from("<I", raw, 0x64)[0]
    if io_local_tramp != IO_LOCAL_EXPECTED_TRAMPOLINE:
        raise ValueError(
            f"io-local ELF was NOT linked with link-mux-10822.ld! "
            f"+0x64={io_local_tramp:#x} (expected {IO_LOCAL_EXPECTED_TRAMPOLINE:#x})"
        )
    # Stamp ORNG header: +0x00 = 'ORNG', +0x08 = payload_len, +0x20 = payload_crc32
    struct.pack_into("<I", raw, 0x00, IO_LOCAL_MAGIC)
    struct.pack_into("<I", raw, 0x08, len(raw))
    crc = compute_io_local_payload_crc32(raw)
    struct.pack_into("<I", raw, 0x20, crc)
    payload = bytes(raw)
    sha256_hex = hashlib.sha256(payload).hexdigest()

    (out_dir / "io-local-payload.bin").write_bytes(payload)
    meta = {
        "name": "io-local-payload.bin",
        "size": len(payload),
        "crc32": crc,
        "crc32Hex": f"{crc:08x}",
        "sha256": sha256_hex,
        "loadAddr": f"0x{IO_LOCAL_XIP_ADDR:08x}",
        "trampoline": f"0x{io_local_tramp:08x}",
    }
    (out_dir / "io-local-payload.json").write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")
    return payload, crc, sha256_hex


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--stock-ap", type=Path, help="Official stock 1.0.8.22 nuttx_ap.bin")
    p.add_argument("--mux-elf", type=Path, help="Compiled io-local-mux ELF (linked at 0x10A9A000)")
    p.add_argument("--io-local-elf", type=Path, required=True, help="Compiled io-local-firmware ELF (linked at 0x10A9C000)")
    p.add_argument("--bt-radio", type=Path, help="Stock 1.0.8.22 bt_radio.bin (613,996 B) for static BTRD partition")
    p.add_argument("--fast-only", action="store_true", help="Only build ~160 KiB io-local-payload.bin + io-local-payload.json")
    p.add_argument("--out-dir", type=Path, required=True, help="Output directory")
    args = p.parse_args()

    args.out_dir.mkdir(parents=True, exist_ok=True)
    objcopy = find_objcopy()

    io_local_payload, io_local_crc, io_local_sha = prepare_io_local_payload(objcopy, args.io_local_elf, args.out_dir)
    print(f"Packed Fast Rust OTA payload: {args.out_dir / 'io-local-payload.bin'}")
    print(f"  Payload size : {len(io_local_payload)} B ({len(io_local_payload)/1024:.1f} KiB / max {IO_LOCAL_MAX_SIZE//1024} KiB)")
    print(f"  ORNG CRC-32  : 0x{io_local_crc:08X}")
    print(f"  SHA-256      : {io_local_sha}")

    if args.fast_only:
        return

    if not args.stock_ap or not args.mux_elf:
        raise ValueError("--stock-ap and --mux-elf are required unless --fast-only is set")

    stock = args.stock_ap.read_bytes()
    stock_md5 = hashlib.md5(stock).hexdigest()
    if len(stock) != STOCK_AP_EXPECTED_LEN or stock_md5 != STOCK_AP_EXPECTED_MD5:
        raise ValueError(
            f"Stock 1.0.8.22 nuttx_ap.bin mismatch: len={len(stock)} (expect {STOCK_AP_EXPECTED_LEN}), "
            f"md5={stock_md5} (expect {STOCK_AP_EXPECTED_MD5})"
        )
    if stock[:4] != b"\xff\xff\xff\xff":
        raise ValueError(f"Stock AP head must be FFFFFFFF, got {stock[:4].hex()}")
    orig_entry = struct.unpack_from("<I", stock, STOCK_ENTRY_LITERAL_OFF)[0]
    if orig_entry != STOCK_ORIGINAL_ENTRY:
        raise ValueError(f"Unexpected stock entry at +0x64: {orig_entry:#x} (expect {STOCK_ORIGINAL_ENTRY:#x})")

    mux_raw = elf_to_bin(objcopy, args.mux_elf, args.out_dir / "io-local-mux.bin")
    if not (64 <= len(mux_raw) <= MUX_MAX_SIZE):
        raise ValueError(f"io-local-mux size {len(mux_raw)} out of range (64..{MUX_MAX_SIZE})")

    # Resolve bt_radio.bin for static BTRD partition (0x30B5_A000)
    bt_radio_path = args.bt_radio
    if bt_radio_path is None:
        default_radio = Path(__file__).resolve().parent.parent / "target/bt_radio.bin"
        if default_radio.is_file():
            bt_radio_path = default_radio
    if bt_radio_path is None or not bt_radio_path.is_file():
        raise FileNotFoundError("bt_radio.bin not found! Pass --bt-radio <path to 613,996 B bt_radio.bin>")
    bt_radio_bytes = bt_radio_path.read_bytes()
    if len(bt_radio_bytes) not in BTRD_SUPPORTED_LENS:
        raise ValueError(f"Unsupported bt_radio.bin size {len(bt_radio_bytes)} (expected {BTRD_SUPPORTED_LENS})")
    if 16 + len(bt_radio_bytes) > BTRD_MAX_SIZE:
        raise ValueError("bt_radio.bin exceeds BTRD partition capacity")
    btrd_crc = zlib.crc32(bt_radio_bytes) & 0xFFFF_FFFF

    # Assemble complete Dual-Payload 1.0.8.22 AP image (0xA6E000 bytes).
    img = bytearray(b"\xff") * TOTAL_IMAGE_SIZE
    img[0 : len(stock)] = stock
    # Patch 1: 4-byte entry literal at +0x64 (0x10190015 -> 0x10A9A001).
    struct.pack_into("<I", img, STOCK_ENTRY_LITERAL_OFF, MUX_THUMB_ENTRY)
    # Patch 2: 4-byte BL at 0x693CCA (`ota_validation_confirm` -> `_mux_post_confirm`).
    actual_bl = bytes(stock[STOCK_CONFIRM_BL_OFF : STOCK_CONFIRM_BL_OFF + 4])
    if actual_bl != STOCK_CONFIRM_BL_ORIG:
        raise ValueError(f"Unexpected instruction at 0x{STOCK_CONFIRM_BL_OFF:x}: {actual_bl.hex()}")
    assert encode_thumb2_bl(STOCK_CONFIRM_BL_VMA, 0x104B_060C) == STOCK_CONFIRM_BL_ORIG
    img[STOCK_CONFIRM_BL_OFF : STOCK_CONFIRM_BL_OFF + 4] = encode_thumb2_bl(STOCK_CONFIRM_BL_VMA, MUX_POST_CONFIRM_ADDR)
    # Patch 3: 4-byte BL at 0x6868F0 (`sendGlassOsVersionReplyInternal` -> `_mux_diag_osver`).
    actual_osver_bl = bytes(stock[STOCK_OSVER_BL_OFF : STOCK_OSVER_BL_OFF + 4])
    if actual_osver_bl != STOCK_OSVER_BL_ORIG:
        raise ValueError(f"Unexpected instruction at 0x{STOCK_OSVER_BL_OFF:x}: {actual_osver_bl.hex()}")
    assert encode_thumb2_bl(STOCK_OSVER_BL_VMA, 0x106E_CCC0) == STOCK_OSVER_BL_ORIG
    img[STOCK_OSVER_BL_OFF : STOCK_OSVER_BL_OFF + 4] = encode_thumb2_bl(STOCK_OSVER_BL_VMA, MUX_DIAG_OSVER_ADDR)

    # Place io-local boot mux at 0x90A000 (0x10A9A000, isolated 8 KiB sector).
    img[MUX_FILE_OFF : MUX_FILE_OFF + len(mux_raw)] = mux_raw
    # Place io-local at 0x90C000 (0x10A9C000, 8 KiB aligned 760 KiB Fast-OTA slot).
    img[IO_LOCAL_FILE_OFF : IO_LOCAL_FILE_OFF + len(io_local_payload)] = io_local_payload
    # Place BTRD static BT radio partition at 0x9CA000 (0x30B5A000, 640 KiB).
    struct.pack_into("<IIII", img, BTRD_FILE_OFF, BTRD_MAGIC, len(bt_radio_bytes), btrd_crc, 0)
    img[BTRD_FILE_OFF + 16 : BTRD_FILE_OFF + 16 + len(bt_radio_bytes)] = bt_radio_bytes
    # Verify Trial Latch Sector (0xA6A000..0xA6C000) is clean 0xFF and stamp BES v5 footer in
    # its OWN physically separate 8 KiB sector (0xA6C000..0xA6E000, footer at 0xA6DFF8).
    assert img[LATCH_FILE_OFF : LATCH_FILE_OFF + 0x2000] == b"\xff" * 0x2000
    struct.pack_into("<II", img, TOTAL_IMAGE_SIZE - 8, BES_FOOTER_MAGIC, BES_AP_UNCACHED)

    # Paranoid integrity self-checks!
    assert img[:4] == b"\xff\xff\xff\xff", "Head magic must be FFFFFFFF for nuttx_ota.bin!"
    diffs = sum(1 for i in range(len(stock)) if img[i] != stock[i])
    assert diffs <= 12, f"Expected <=12 bytes changed in Stock 1.0.8.22 region, found {diffs}!"
    assert struct.unpack_from("<I", img, IO_LOCAL_FILE_OFF)[0] == IO_LOCAL_MAGIC
    assert struct.unpack_from("<I", img, BTRD_FILE_OFF)[0] == BTRD_MAGIC
    assert struct.unpack_from("<I", img, LATCH_FILE_OFF)[0] == 0xFFFF_FFFF

    out_bin = args.out_dir / "nuttx_ap.bin"
    out_bin.write_bytes(img)
    md5_hex = hashlib.md5(img).hexdigest()
    sha256_hex = hashlib.sha256(img).hexdigest()

    ota_info = [
        {
            "Name": "nuttx_ap.bin",
            "Size": len(img),
            "Md5": md5_hex,
            "BurnMode": 1,
            "BurnAddr": "0",
            "BurnPath": "",
        }
    ]
    (args.out_dir / "OtaFileInfo.json").write_text(json.dumps(ota_info, indent=2) + "\n", encoding="utf-8")

    print(f"Packed Dual-Payload 1.0.8.22 AP (Fast-OTA Ready): {out_bin}")
    print(f"  Total size      : {len(img)} B ({len(img):#x} / max 0xbc0000 = {len(img)/0xbc0000*100:.1f}%)")
    print(f"  Stock bytes diff: {diffs} B")
    print(f"  io-local boot mux   : {len(mux_raw)} B @ 0x10A9A000 (isolated 8 KiB sector)")
    print(f"  io-local    : {len(io_local_payload)} B @ 0x10A9C000 (CRC32=0x{io_local_crc:08X})")
    print(f"  BTRD Radio      : {len(bt_radio_bytes)} B @ 0x30B5A000 (CRC32=0x{btrd_crc:08X})")
    print(f"  Trial Latch     : 0x30BFA000 = 0xFFFFFFFF (isolated 8 KiB sector)")
    print(f"  BES v5 Footer   : 0x30BFDFF8 (isolated 8 KiB sector)")
    print(f"  MD5             : {md5_hex}")
    print(f"  SHA-256         : {sha256_hex}")


if __name__ == "__main__":
    main()
