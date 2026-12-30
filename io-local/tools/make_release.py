#!/usr/bin/env python3
"""Make the files of a GitHub release from the last audited build. See RELEASING.md.

It writes the project's own two files, a description of the release and a signature over it, and
nothing of RayNeo's. It stops, and leaves nothing, if a file holds a private name, more of RayNeo's
bytes than the few hardware tables that are in the source too, or if the package that Lens would
build from the pieces is not the audited one. It sends nothing anywhere.

The compiler puts the path of its source files into the firmware. The home folder in those paths is
overwritten here with underscores of the same length, so no code moves and nothing else changes.

  STOCK_ZIP=/path/to/the-stock-update.zip python3 io-local/tools/make_release.py \\
      --key ~/.config/io-local/release-key.pem --min-lens 202612291500 --out ~/io-local-release
"""
import argparse
import base64
import getpass
import hashlib
import json
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE.parent / "firmware/tools")]
import make_candidate as candidate_tool  # noqa: E402
import pack_dual_10822 as pack  # noqa: E402

LAYOUT = "1.0.8.22"
VERSION = re.compile(r"io-local \d{6}\.\d{4}")
HOME_PATH = re.compile(rb"/(?:home|Users)/[^/\x00-\x1f]{1,64}/")
FILES = ("io-local-mux.bin", "io-local-payload.bin", "release.json", "release.json.sig")
# How much may be the same as in any one of RayNeo's files: the longest run, and all runs of 32 bytes
# or more. What there is are register, filter and gain tables, and public ones such as AES and CRC.
LONGEST_RUN, ALL_RUNS, ALL_RADIO_RUNS = 1024, 6 * 1024, 512


def stop(message):
    raise SystemExit(f"NO RELEASE: {message}")


def need(condition, message):
    if not condition:
        stop(message)


def piece(data):
    return {"size": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def scrub(payload):
    """The payload without home folders, its checksum put right, and how many paths were changed."""
    clean, count = HOME_PATH.subn(lambda found: b"/" + b"_" * (len(found[0]) - 2) + b"/", payload)
    clean = bytearray(clean)
    struct.pack_into("<I", clean, 0x20, pack.compute_io_local_payload_crc32(clean))
    allowed = set(range(0x20, 0x24)).union(*(range(*found.span()) for found in HOME_PATH.finditer(payload)))
    need(len(clean) == len(payload) and all(i in allowed for i in range(len(clean)) if clean[i] != payload[i]),
         "more than the paths would change in the payload")
    return bytes(clean), count


def private_names():
    """What must not be in a published file: this account, this computer, and the owner's own list."""
    def git(key):
        return subprocess.run(["git", "-C", str(ROOT), "config", key], capture_output=True, text=True).stdout.strip()
    names = {"the user name": getpass.getuser(), "the home folder": str(Path.home()), "the computer's name": socket.gethostname(),
             "the name in git": git("user.name"), "the address in git": git("user.email")}
    own = ROOT / "local/private-strings.txt"
    for number, line in enumerate(own.read_text().splitlines() if own.is_file() else [], 1):
        if line and not line.startswith("#"):
            names[f"line {number} of local/private-strings.txt"] = line
    return {what: name for what, name in names.items() if len(name) > 2}


def check_private(files, names):
    for name, data in files.items():
        need(not HOME_PATH.search(data), f"{name} holds the path of a home folder")
        for what, private in names.items():
            pattern = private[3:].encode() if private.startswith("re:") else re.escape(private.encode())
            count = len(re.findall(pattern, data, re.IGNORECASE))
            need(count == 0, f"{name} holds {what}, {count} times")


def shared_runs(ours, theirs, width=32):
    """Lengths of the byte runs that are in both. Every run of 47 bytes or more is found, most shorter ones too."""
    places = {}
    for at in range(0, len(theirs) - width + 1, 16):
        block = theirs[at:at + width]
        if len(set(block)) > 2:
            places.setdefault(block, at)
    runs, at = [], 0
    while at <= len(ours) - width:
        there = places.get(ours[at:at + width])
        if there is None:
            at += 1
            continue
        start, end, there_end = at, at + width, there + width
        while start and there and ours[start - 1] == theirs[there - 1]:
            start, there = start - 1, there - 1
        while end < len(ours) and there_end < len(theirs) and ours[end] == theirs[there_end]:
            end, there_end = end + 1, there_end + 1
        runs.append(end - start)
        at = end
    return runs


def check_rayneo(files, stock_zip):
    """Stop if one of our files holds more of RayNeo's than the hardware tables. The most there is."""
    most = {}
    with zipfile.ZipFile(stock_zip) as stock:
        for member in stock.namelist():
            theirs = stock.read(member)
            for name, data in files.items():
                runs = shared_runs(data, theirs)
                total, limit = sum(runs), ALL_RADIO_RUNS if member == candidate_tool.RADIO_MEMBER else ALL_RUNS
                need(max(runs, default=0) <= LONGEST_RUN and total <= limit,
                     f"{name} has {total} bytes in common with RayNeo's {member}, {max(runs, default=0)} of them in one piece")
                if total > most.get(name, (0, 0))[0]:
                    most[name] = (total, max(runs))
    return most


def openssl(*arguments, data=None):
    done = subprocess.run(["openssl", *map(str, arguments)], input=data, capture_output=True)
    need(done.returncode == 0, "openssl could not use the key. Is it an Ed25519 key?")
    return done.stdout


def sign(key, data):
    """The signature and the public key, both raw. Checked with the public key before it is used."""
    need(key.is_file(), f"there is no key at {key}")
    need(ROOT not in key.resolve().parents, "the key must not be inside this repository")
    need(key.stat().st_mode & 0o077 == 0, "other users of this computer can read the key: chmod 600")
    public = openssl("pkey", "-in", key, "-pubout", "-outform", "DER")
    need(len(public) == 44 and public[:12].hex() == "302a300506032b6570032100", "the key is not an Ed25519 key")
    with tempfile.TemporaryDirectory() as work:
        text, signature, der = Path(work, "text"), Path(work, "sig"), Path(work, "public")
        text.write_bytes(data)
        der.write_bytes(public)
        openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", text, "-out", signature)
        openssl("pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER", "-inkey", der, "-in", text, "-sigfile", signature)
        made = signature.read_bytes()
    need(len(made) == 64, "the signature has the wrong length")
    return made, public[12:]


def patches():
    return [
        (pack.STOCK_ENTRY_LITERAL_OFF, struct.pack("<I", pack.STOCK_ORIGINAL_ENTRY), struct.pack("<I", pack.MUX_THUMB_ENTRY)),
        (pack.STOCK_OSVER_BL_OFF, pack.STOCK_OSVER_BL_ORIG, pack.encode_thumb2_bl(pack.STOCK_OSVER_BL_VMA, pack.MUX_DIAG_OSVER_ADDR)),
        (pack.STOCK_CONFIRM_BL_OFF, pack.STOCK_CONFIRM_BL_ORIG, pack.encode_thumb2_bl(pack.STOCK_CONFIRM_BL_VMA, pack.MUX_POST_CONFIRM_ADDR)),
    ]


def from_recipe(stock_zip, mux, payload, recipe):
    """The main firmware as Lens builds it: from RayNeo's file, our two files and the description alone."""
    with zipfile.ZipFile(stock_zip) as stock:
        main, radio = stock.read("nuttx_ap.bin"), stock.read(candidate_tool.RADIO_MEMBER)
    image = bytearray(b"\xff") * recipe["size"]
    image[:len(main)] = main
    for patch in recipe["patches"]:
        need(image[patch["at"]:patch["at"] + 4].hex() == patch["was"], "RayNeo's file has other bytes where a patch goes")
        image[patch["at"]:patch["at"] + 4] = bytes.fromhex(patch["bytes"])
    heading = struct.pack("<4I", pack.BTRD_MAGIC, len(radio), zlib.crc32(radio), 0)
    for at, part in ((candidate_tool.MUX_OFF, mux), (candidate_tool.IO_LOCAL_OFF, payload), (candidate_tool.BTRD_OFF, heading + radio),
                     (candidate_tool.TOTAL - 8, struct.pack("<2I", pack.BES_FOOTER_MAGIC, pack.BES_AP_UNCACHED))):
        image[at:at + len(part)] = part
    return bytes(image)


def earlier_versions(path, version):
    """The versions Lens may offer under "Other versions": those of the release before, and that one."""
    if path is None:
        return []
    before = json.loads(path.read_text())
    versions = [before["version"], *before["earlier"]]
    need(all(VERSION.fullmatch(v) and v < version for v in versions), "the earlier release is not older than this one")
    return versions[:10]


def make(args):
    build, out, key = args.build, args.out.resolve(), args.key.expanduser()
    need(ROOT != out and ROOT not in out.parents, "the output folder must be outside this repository")
    need(not out.exists() or not any(out.iterdir()), f"{out} is not empty")
    keep = args.keep_package.resolve() if args.keep_package else None
    need(keep is None or out not in keep.parents, "the whole package holds RayNeo's firmware: keep it out of the output folder")

    mux, built = (build / "io-local-mux.bin").read_bytes(), (build / "io-local-payload.bin").read_bytes()
    version = json.loads((build / "io-local-payload.json").read_text())["version"]
    need(VERSION.fullmatch(version), "the build has no version in its description. Run build-candidate.sh to its end")
    report = json.loads(args.candidate.with_name(args.candidate.stem + "-audit.json").read_text())
    need(report["offlineAudit"] == "PASS" and report["candidateSha256"] == piece(args.candidate.read_bytes())["sha256"],
         "the package is not the audited one")
    need(report["mux"]["sha256"] == piece(mux)["sha256"] and report["ioLocal"]["sha256"] == piece(built)["sha256"],
         "the two files are not from the audited package")

    payload, paths = scrub(built)
    work = Path(tempfile.mkdtemp(prefix="io-local-release-"))
    try:
        # The audited package again, with the changed payload in it, through the same tool and audit.
        with zipfile.ZipFile(args.candidate) as package:
            main = bytearray(package.read("nuttx_ap.bin"))
        main[candidate_tool.IO_LOCAL_OFF:candidate_tool.IO_LOCAL_OFF + len(payload)] = payload
        whole = work / "package.zip"
        candidate_tool.repack(args.stock_zip, bytes(main), whole)
        audit = candidate_tool.audit(args.stock_zip, whole)
        with zipfile.ZipFile(whole) as package:
            members = [{"name": m.filename, **piece(package.read(m))} for m in package.infolist()]
            manifest = package.read("OtaFileInfo.json")
        image = {
            "patches": [{"at": at, "was": was.hex(), "bytes": new.hex()} for at, was, new in patches()],
            "size": audit["dualAp"]["size"], "sha256": audit["dualAp"]["sha256"], "md5": audit["dualAp"]["md5"],
            "manifest_sha256": hashlib.sha256(manifest).hexdigest(),
        }
        need(piece(from_recipe(args.stock_zip, mux, payload, image))["sha256"] == image["sha256"],
             "Lens would not build the audited firmware from these pieces")
        release = {
            "format": 1, "version": version, "layout": LAYOUT, "min_lens": args.min_lens, "notes": args.notes,
            "payload": {**piece(payload), "crc32": struct.unpack_from("<I", payload, 0x20)[0]}, "mux": piece(mux),
            "stock": {"version": audit["stockVersion"], **piece(args.stock_zip.read_bytes())},
            "image": image, "result": piece(whole.read_bytes()), "members": members,
            "earlier": earlier_versions(args.earlier, version),
        }
        text = (json.dumps(release, indent=2, ensure_ascii=False) + "\n").encode()
        ours = {"io-local-mux.bin": mux, "io-local-payload.bin": payload, "release.json": text}
        check_private(ours, private_names())
        shared = check_rayneo({name: ours[name] for name in FILES[:2]}, args.stock_zip)
        signature, public = sign(key, text)
        ours["release.json.sig"] = signature
        out.mkdir(parents=True, exist_ok=True)
        for name in FILES:
            (out / name).write_bytes(ours[name])
        if keep:
            shutil.copyfile(whole, keep)
            keep.chmod(0o600)
    finally:
        shutil.rmtree(work)
    return {"version": version, "tag": version.replace(" ", "-"), "paths": paths, "shared": shared, "public": public}


def main():
    built = HERE.parent / "firmware/target"
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--stock-zip", type=Path, default=os.environ.get("STOCK_ZIP"), help="RayNeo's update file; or STOCK_ZIP")
    parser.add_argument("--build", type=Path, default=built / "dual-10822", help="folder with the boot switcher and the payload")
    parser.add_argument("--candidate", type=Path, default=built / "candidate/io-local-dual-1.0.8.22.zip", help="the audited package")
    parser.add_argument("--key", type=Path, required=True, help="the Ed25519 private key, outside this repository")
    parser.add_argument("--min-lens", type=int, required=True, help="the lowest build number of Lens that may use this release")
    parser.add_argument("--notes", default="", help="what is new, in a sentence or two")
    parser.add_argument("--earlier", type=Path, help="release.json of the release before, for the list of other versions")
    parser.add_argument("--out", type=Path, required=True, help="an empty folder for the files to publish")
    parser.add_argument("--keep-package", type=Path, help="also keep the whole package, for a test. It holds RayNeo's firmware: never publish it")
    args = parser.parse_args()
    if not args.stock_zip:
        parser.error("give RayNeo's file with --stock-zip or STOCK_ZIP")
    made = make(args)
    print(f"{made['version']}: {', '.join(FILES)} are in {args.out}")
    print(f"home folders taken out of the payload: {made['paths']}; private names left: 0")
    for name, (total, longest) in made["shared"].items():
        print(f"{name}: at most {total} bytes in common with any one file of RayNeo's, {longest} in one piece")
    print(f"tag of the release: {made['tag']}")
    print(f"public key, which has to be in ReleaseKeys (ios/Lens/OnPhone/Install/PublishedRelease.swift): {base64.b64encode(made['public']).decode()}")


if __name__ == "__main__":
    main()
