"""Tests of make_release.py with a made-up stock file: python3 -B io-local/tools/test_make_release.py"""
import argparse
import contextlib
import hashlib
import io
import json
import random
import struct
import subprocess
import tempfile
import unittest
import zipfile
import zlib
from pathlib import Path
from unittest import mock

import make_candidate as candidate
import make_release as release
import pack_dual_10822 as pack

noise = random.Random(7).randbytes


class MakeRelease(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.at = Path(folder.name)
        self.radio, self.mux = noise(20_000), noise(3000) + b"\1"
        main = bytearray(noise(pack.STOCK_AP_EXPECTED_LEN))
        for at, was, _ in release.patches():
            main[at:at + 4] = was
        self.main = bytes(main)
        rows = [{"Name": n, "Size": len(d), "Md5": hashlib.md5(d).hexdigest()} for n, d in (("nuttx_ap.bin", self.main), (candidate.RADIO_MEMBER, self.radio))]
        self.stock = self.at / "stock.zip"
        with zipfile.ZipFile(self.stock, "w", zipfile.ZIP_DEFLATED) as target:
            for name, data in (("OtaFileInfo.json", json.dumps(rows, indent=2)), ("nuttx_ap.bin", self.main), (candidate.RADIO_MEMBER, self.radio)):
                target.writestr(name, data)
        for name, value in (("STOCK_ZIP_SHA256", hashlib.sha256(self.stock.read_bytes()).hexdigest()), ("RADIO_LEN", len(self.radio)),
                            ("RADIO_SHA256", hashlib.sha256(self.radio).hexdigest())):
            patch = mock.patch.object(candidate, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        names = mock.patch.object(release, "private_names", lambda: {"the user name": "someone"})
        names.start()
        self.addCleanup(names.stop)
        self.key = self.at / "key.pem"
        subprocess.run(["openssl", "genpkey", "-algorithm", "ed25519", "-out", self.key], check=True, capture_output=True)
        self.key.chmod(0o600)

    def build(self, extra=b"/home/dev/.cargo/x.rs /Users/dev/y.rs", version="io-local 261229.2155"):
        payload = bytearray(noise(8000) + extra)
        payload += b"\xff" * (-len(payload) % 4)
        struct.pack_into("<I", payload, 0, pack.IO_LOCAL_MAGIC)
        struct.pack_into("<I", payload, 8, len(payload))
        struct.pack_into("<I", payload, 0x64, pack.IO_LOCAL_EXPECTED_TRAMPOLINE)
        struct.pack_into("<I", payload, 0x20, pack.compute_io_local_payload_crc32(payload))
        (self.at / "io-local-payload.bin").write_bytes(payload)
        (self.at / "io-local-mux.bin").write_bytes(self.mux)
        (self.at / "io-local-payload.json").write_text(json.dumps({"version": version}))
        recipe = {"size": candidate.TOTAL, "patches": [{"at": a, "was": w.hex(), "bytes": n.hex()} for a, w, n in release.patches()]}
        whole = self.at / "whole.zip"
        candidate.repack(self.stock, release.from_recipe(self.stock, self.mux, bytes(payload), recipe), whole)
        (self.at / "whole-audit.json").write_text(json.dumps(candidate.audit(self.stock, whole)))
        return bytes(payload)

    def make(self, **changes):
        out = self.at / "out"
        args = argparse.Namespace(**{"stock_zip": self.stock, "build": self.at, "candidate": self.at / "whole.zip", "key": self.key, "min_lens": 5,
                                     "notes": "", "earlier": None, "out": out, "keep_package": None, **changes})
        return release.make(args), out

    def refused(self, words, **changes):
        with self.assertRaises(SystemExit) as stopped, contextlib.redirect_stderr(io.StringIO()):
            self.make(**changes)
        self.assertIn(words, str(stopped.exception))
        self.assertFalse((self.at / "out").exists())

    def test_the_pieces_are_ours_signed_and_make_the_audited_package(self):
        built = self.build()
        kept = self.at / "kept.zip"
        made, out = self.make(keep_package=kept)
        self.assertEqual(sorted(p.name for p in out.iterdir()), sorted(release.FILES))
        payload, text = (out / "io-local-payload.bin").read_bytes(), json.loads((out / "release.json").read_text())
        self.assertEqual(made["paths"], 2)
        self.assertNotIn(b"/dev/", payload)
        self.assertEqual(len(payload), len(built))
        self.assertEqual(payload.replace(b"_", b"")[-14:].count(b"y.rs"), 1)
        self.assertEqual(text["payload"], {**release.piece(payload), "crc32": struct.unpack_from("<I", payload, 0x20)[0]})
        self.assertEqual(text["payload"]["crc32"], zlib.crc32(payload[0x24:], zlib.crc32(payload[:0x20])))
        self.assertEqual(text["result"], release.piece(kept.read_bytes()))
        with zipfile.ZipFile(kept) as package:
            self.assertEqual([m["name"] for m in text["members"]], package.namelist())
        public = self.at / "public"
        public.write_bytes(bytes.fromhex("302a300506032b6570032100") + made["public"])
        for data, good in ((out / "release.json").read_bytes(), True), ((out / "release.json").read_bytes() + b" ", False):
            (self.at / "text").write_bytes(data)
            done = subprocess.run(["openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER", "-inkey", public, "-in", self.at / "text",
                                   "-sigfile", out / "release.json.sig"], capture_output=True)
            self.assertEqual(done.returncode == 0, good)

    def test_a_private_name_outside_a_path_stops_it(self):
        self.build(b"hello Someone")
        self.refused("holds the user name, 1 times")

    def test_rayneos_bytes_stop_it(self):
        self.build(self.radio[100:1000])
        self.refused("in common with RayNeo's " + candidate.RADIO_MEMBER)
        self.build(self.main[5000:6100])
        self.refused("in common with RayNeo's nuttx_ap.bin")

    def test_a_package_or_files_that_were_not_audited(self):
        self.build()
        (self.at / "io-local-payload.bin").write_bytes(noise(9000))
        self.refused("not from the audited package")
        self.build()
        (self.at / "whole.zip").write_bytes((self.at / "whole.zip").read_bytes() + b"x")
        self.refused("not the audited one")

    def test_the_key(self):
        self.build()
        self.refused("no key", key=self.at / "none.pem")
        self.key.chmod(0o644)
        self.refused("can read the key")
        subprocess.run(["openssl", "genpkey", "-algorithm", "rsa", "-out", self.key], check=True, capture_output=True)
        self.key.chmod(0o600)
        self.refused("not an Ed25519 key")
        self.refused("must not be inside this repository", key=Path(release.__file__))

    def test_where_it_writes(self):
        self.build()
        self.refused("outside this repository", out=release.ROOT / "release-out")
        self.refused("keep it out of the output folder", keep_package=self.at / "out/whole.zip")
        self.refused("is not empty", out=self.at / "..")

    def test_earlier_versions(self):
        self.build()
        before = self.at / "before.json"
        before.write_text(json.dumps({"version": "io-local 261228.1000", "earlier": ["io-local 261227.0900"]}))
        _, out = self.make(earlier=before)
        self.assertEqual(json.loads((out / "release.json").read_text())["earlier"], ["io-local 261228.1000", "io-local 261227.0900"])
        before.write_text(json.dumps({"version": "io-local 261230.1000", "earlier": []}))
        with self.assertRaises(SystemExit):
            self.make(earlier=before, out=self.at / "out2")


if __name__ == "__main__":
    unittest.main()
