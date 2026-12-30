#!/usr/bin/env python3
"""Repack the stock 1.0.8.22 OTA with the dual-payload AP image, then audit the result.

Reads the stock OTA zip and a packed dual `nuttx_ap.bin` (from firmware/tools/pack_dual_10822.py),
writes the candidate zip and an audit report next to it. Every check is a hard failure: a zip is
only left on disk if all of them pass. Nothing here talks to the glasses.
"""
import argparse
import hashlib
import json
import struct
import sys
import zipfile
import zlib
from pathlib import Path

BASE = 0x1019_0000
STOCK_ZIP_SHA256 = "329f84036737fbb76c21f9837bb9c01fc550f7ad185039ce97271fc02a1468d5"
RADIO_MEMBER = "nand_d7d52b8942f46328550b0da95c9b9ce8.bin"
RADIO_SHA256 = "180613fd6999479576e11fe30fba8e40b753c07fe14e641b7b643223cfadcf8b"
RADIO_LEN = 613_996

MUX_OFF, IO_LOCAL_OFF, BTRD_OFF, LATCH_OFF, FOOTER_OFF, TOTAL = 0x90A000, 0x90C000, 0x9CA000, 0xA6A000, 0xA6C000, 0xA6E000
IO_LOCAL_MAX = 0xBE000
# Site (file offset) -> (stock target, patched target). The only stock bytes allowed to change.
HOOKS = {0x693CCA: (0x104B_060C, 0x10A9_A100), 0x6868F0: (0x106E_CCC0, 0x10A9_A200)}
ENTRY_OFF, STOCK_ENTRY, MUX_ENTRY = 0x64, 0x1019_0015, 0x10A9_A001
ALLOWED = set(range(ENTRY_OFF, ENTRY_OFF + 4)) | {s + i for s in HOOKS for i in range(4)}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def bl_target(image, offset):
    high, low = struct.unpack_from("<HH", image, offset)
    if (high & 0xF800) != 0xF000 or (low & 0xD000) != 0xD000:
        return None
    sign = (high >> 10) & 1
    i1 = 1 - (((low >> 13) & 1) ^ sign)
    i2 = 1 - (((low >> 11) & 1) ^ sign)
    value = (sign << 24) | (i1 << 23) | (i2 << 22) | ((high & 0x3FF) << 12) | ((low & 0x7FF) << 1)
    if sign:
        value -= 1 << 25
    return (BASE + offset + 4 + value) & 0xFFFF_FFFF


def need(condition, message):
    if not condition:
        raise SystemExit(f"AUDIT FAILED: {message}")


def repack(stock_zip, dual_ap, output):
    with zipfile.ZipFile(stock_zip) as source:
        infos = source.infolist()
        files = {info.filename: source.read(info.filename) for info in infos}
    manifest = json.loads(files["OtaFileInfo.json"])
    rows = [row for row in manifest if row.get("Name") == "nuttx_ap.bin"]
    need(len(rows) == 1, "stock manifest must have exactly one nuttx_ap.bin row")
    rows[0]["Size"] = len(dual_ap)
    rows[0]["Md5"] = hashlib.md5(dual_ap).hexdigest()
    files["nuttx_ap.bin"] = dual_ap
    files["OtaFileInfo.json"] = json.dumps(manifest, indent=2).encode()
    with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED) as target:
        for info in infos:
            # Keep the stock timestamps so the same inputs always give the same zip.
            entry = zipfile.ZipInfo(info.filename, date_time=info.date_time)
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = info.external_attr
            target.writestr(entry, files[info.filename])


def audit(stock_zip, candidate_zip):
    stock_bytes = Path(stock_zip).read_bytes()
    need(sha256(stock_bytes) == STOCK_ZIP_SHA256, "stock OTA zip is not the pinned 1.0.8.22 original")
    stock, candidate = zipfile.ZipFile(stock_zip), zipfile.ZipFile(candidate_zip)
    need(candidate.testzip() is None, "candidate zip has a bad member")
    need(stock.namelist() == candidate.namelist(), "member list or order differs from stock")
    changed = [name for name in stock.namelist() if stock.read(name) != candidate.read(name)]
    need(sorted(changed) == ["OtaFileInfo.json", "nuttx_ap.bin"], f"unexpected changed members: {changed}")

    stock_ap, ap = stock.read("nuttx_ap.bin"), candidate.read("nuttx_ap.bin")
    stock_rows, rows = json.loads(stock.read("OtaFileInfo.json")), json.loads(candidate.read("OtaFileInfo.json"))
    need(len(stock_rows) == len(rows), "manifest row count differs")
    for before, after in zip(stock_rows, rows):
        if before.get("Name") == "nuttx_ap.bin":
            need(after == {**before, "Size": len(ap), "Md5": hashlib.md5(ap).hexdigest()},
                 "nuttx_ap.bin manifest row is not stock plus the new Size/Md5")
        else:
            need(before == after, f"manifest row changed: {before.get('Name')}")

    need(len(ap) == TOTAL, f"dual AP is {len(ap):#x} bytes, expected {TOTAL:#x}")
    need(len(stock_ap) <= MUX_OFF, "stock AP overlaps the boot switcher sector")
    differing = {i for i in range(len(stock_ap)) if stock_ap[i] != ap[i]}
    need(differing <= ALLOWED, f"stock bytes changed outside the three hooks: {sorted(map(hex, differing - ALLOWED))}")
    need(struct.unpack_from("<I", stock_ap, ENTRY_OFF)[0] == STOCK_ENTRY, "stock entry literal is not the expected one")
    need(struct.unpack_from("<I", ap, ENTRY_OFF)[0] == MUX_ENTRY, "entry literal does not point at the boot switcher")
    for site, (before, after) in HOOKS.items():
        need(bl_target(stock_ap, site) == before, f"stock call at {site:#x} is not the expected one")
        need(bl_target(ap, site) == after, f"patched call at {site:#x} does not reach its hook")
    need(set(ap[len(stock_ap):MUX_OFF]) <= {0xFF}, "padding after stock is not blank")

    magic, _, length, _ = struct.unpack_from("<4I", ap, IO_LOCAL_OFF)
    need(magic == 0x4F52_4E47, "io-local payload magic missing")
    need(4096 <= length <= IO_LOCAL_MAX and length % 4 == 0, f"io-local payload length {length} out of range")
    payload = ap[IO_LOCAL_OFF:IO_LOCAL_OFF + length]
    crc = zlib.crc32(payload[0x24:], zlib.crc32(payload[:0x20])) & 0xFFFF_FFFF
    need(struct.unpack_from("<I", payload, 0x20)[0] == crc, "io-local payload CRC does not match its header")
    need(struct.unpack_from("<I", payload, 0x64)[0] == BASE + IO_LOCAL_OFF + 0x15, "io-local trampoline is for another layout")
    need(set(ap[IO_LOCAL_OFF + length:BTRD_OFF]) <= {0xFF}, "io-local slot tail is not blank")

    radio_magic, radio_len, radio_crc, _ = struct.unpack_from("<4I", ap, BTRD_OFF)
    radio = ap[BTRD_OFF + 16:BTRD_OFF + 16 + radio_len]
    need(radio_magic == 0x4452_5442 and radio_len == RADIO_LEN, "radio partition header is wrong")
    need(zlib.crc32(radio) & 0xFFFF_FFFF == radio_crc, "radio blob CRC does not match its header")
    need(radio == stock.read(RADIO_MEMBER) and sha256(radio) == RADIO_SHA256, "radio blob is not the stock 1.0.8.22 one")

    need(set(ap[LATCH_OFF:FOOTER_OFF]) == {0xFF}, "trial latch sector is not armed (all FF)")
    need(struct.unpack_from("<II", ap, TOTAL - 8) == (0xBE57_341D, 0x3019_0000), "image footer is wrong")
    need(set(ap[FOOTER_OFF:TOTAL - 8]) == {0xFF}, "footer sector has stray bytes")

    mux = ap[MUX_OFF:IO_LOCAL_OFF].rstrip(b"\xff")
    return {
        "schema": 2,
        "stockVersion": "Strix OS 1.0.8.22",
        "stockZipSha256": STOCK_ZIP_SHA256,
        "candidate": Path(candidate_zip).name,
        "candidateSize": Path(candidate_zip).stat().st_size,
        "candidateSha256": sha256(Path(candidate_zip).read_bytes()),
        "changedMembers": sorted(changed),
        "dualAp": {"size": len(ap), "md5": hashlib.md5(ap).hexdigest(), "sha256": sha256(ap),
                   "stockChangedBytes": sorted(map(hex, differing))},
        "mux": {"size": len(mux), "sha256": sha256(mux)},
        "ioLocal": {"size": length, "crc32": f"0x{crc:08X}", "sha256": sha256(payload)},
        "btRadio": {"size": radio_len, "sha256": sha256(radio)},
        "offlineAudit": "PASS",
        "hardwareValidated": False,
        "installApproved": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stock-zip", required=True, type=Path)
    parser.add_argument("--dual-ap", type=Path, help="packed dual nuttx_ap.bin; omit to audit an existing --out zip")
    parser.add_argument("--out", required=True, type=Path, help="candidate zip to write (or to audit)")
    args = parser.parse_args()
    if args.dual_ap:
        need(sha256(args.stock_zip.read_bytes()) == STOCK_ZIP_SHA256, "stock OTA zip is not the pinned 1.0.8.22 original")
        repack(args.stock_zip, args.dual_ap.read_bytes(), args.out)
    try:
        report = audit(args.stock_zip, args.out)
    except SystemExit:
        if args.dual_ap:
            args.out.unlink(missing_ok=True)
        raise
    report_path = args.out.with_name(args.out.stem + "-audit.json")
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    print(f"audit PASS -> {report_path}", file=sys.stderr)


if __name__ == "__main__":
    main()
