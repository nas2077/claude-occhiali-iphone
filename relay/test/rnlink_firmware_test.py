"""The relay's RNLink transport against the real firmware responder.

Every other transport test talks to a fake written from the same assumptions as the transport.
This one runs `rnlink_transport.py` unchanged against the firmware's own Rust code (frame decoder,
link service, package store, settings handling, dashboard feed), built for the host as
`rnlink_stdio`. Only the radio is replaced: bytes go over a pipe instead of BLE.

Build the responder first:
    cd io-local/firmware && cargo build --target x86_64-unknown-linux-gnu -p io-local-desktop-sim --bin rnlink_stdio
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import types
import unittest
from unittest import mock
import zipfile

# A made-up pair of glasses and phone, set before the transport reads them.
os.environ["GLASSES_BLE_ADDRESS"] = "02:00:00:00:00:01"
os.environ["GLASSES_BLE_PHONE_ID"] = "020000000002"

from relay import rnlink_transport as transport

REPO = Path(__file__).resolve().parents[2]
RESPONDER = Path(os.environ.get(
    "IO_LOCAL_RNLINK_STDIO",
    REPO / "io-local/firmware/target/x86_64-unknown-linux-gnu/debug/rnlink_stdio",
))
FIELDS = ["nextEvent", "weather", "nextReminder", "agents", "heard",
          "recentTitle", "recentSummary", "lastQuestion", "lastAnswer", "todos"]
# What the firmware keeps of each field, in bytes (DashboardFeed in io-local-app-dashboard).
CAPACITY = dict(zip(FIELDS, [128, 128, 128, 160, 240, 96, 240, 128, 240, 240]))


class Glasses:
    """The firmware responder process."""

    def __init__(self):
        self.process = subprocess.Popen(
            [str(RESPONDER), transport.PEER.hex()], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
        )
        self.errors = []

    def command(self, line):
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()
        replies = []
        while True:
            reply = self.process.stdout.readline()
            if not reply:
                raise AssertionError("firmware responder exited")
            reply = reply.strip()
            if reply == ".":
                return replies
            if reply.startswith("E "):
                self.errors.append(reply)
            replies.append(reply)

    def feed(self, field):
        (reply,) = self.command(f"F {FIELDS.index(field) + 1}")
        return bytes.fromhex(reply[2:]).decode()

    def reboot(self):
        self.command("B")

    def close(self):
        self.process.stdin.close()
        self.process.wait(timeout=5)
        self.process.stdout.close()


class PipeClient:
    """Stands in for BleakClient: same calls, but the peer is the firmware responder."""

    glasses = None

    def __init__(self, target, disconnected_callback, timeout):
        self.notify = None
        self.services = self
        # A typical negotiated BLE write size, so long frames are split as they are on air.
        self.characteristic = types.SimpleNamespace(max_write_without_response_size=182)

    async def connect(self):
        pass

    async def read_gatt_char(self, characteristic):
        assert characteristic == transport.PAIRED
        (reply,) = self.glasses.command("P")
        return bytes.fromhex(reply[2:])

    async def start_notify(self, characteristic, callback):
        assert characteristic == transport.RX
        self.notify = callback

    def get_characteristic(self, characteristic):
        assert characteristic == transport.TX
        return self.characteristic

    async def write_gatt_char(self, characteristic, data, response):
        for reply in self.glasses.command("W " + bytes(data).hex()):
            if reply.startswith("N "):
                self.notify(None, bytes.fromhex(reply[2:]))

    async def disconnect(self):
        pass


class Scanner:
    @classmethod
    async def find_device_by_address(cls, address, timeout):
        return types.SimpleNamespace(address=address)


def package(folder, version, filler):
    """A dashboard bundle the transport accepts: a zip with the right miniapp.json."""
    path = Path(folder) / f"dashboard-{version}.gls"
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
        archive.writestr("miniapp.json", json.dumps({"packageName": transport.DASHBOARD_APP_ID, "version": version}))
        archive.writestr("background/index.js", filler)
    return path, hashlib.sha256(path.read_bytes()).hexdigest()


@unittest.skipUnless(RESPONDER.is_file(), f"firmware responder not built: {RESPONDER}")
class TransportAgainstFirmware(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.glasses = PipeClient.glasses = Glasses()
        self.addCleanup(self.glasses.close)
        bleak = types.SimpleNamespace(BleakClient=PipeClient, BleakScanner=Scanner)
        for patch in (
            mock.patch.dict(sys.modules, {"bleak": bleak}),
            mock.patch.object(transport.asyncio, "sleep", new=mock.AsyncMock()),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        self.controller = transport.RNLinkController(transport.RNLinkSession.connect)
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)

    async def reconnect(self):
        await self.controller.close()
        self.glasses.reboot()

    async def test_authenticates_and_reports_an_empty_app_runtime(self):
        report = await self.controller.app_check()
        self.assertEqual(report["runtimeSupported"], True)
        self.assertIsNone(report["currentVersion"])
        self.assertIsNone(report["currentSha256"])
        self.assertEqual(self.glasses.errors, [])

    async def test_settings_are_written_and_read_back_exactly(self):
        for settings in (
            {"captionsEnabled": False, "translationEnabled": True, "headUpAngle": 35},
            {"captionsEnabled": True, "translationEnabled": False, "headUpAngle": 0},
            {"captionsEnabled": True, "translationEnabled": True, "headUpAngle": 60},
        ):
            self.assertEqual(await self.controller.settings_write(settings), settings)
            self.assertEqual(await self.controller.settings_read(), settings)

    async def test_settings_survive_a_new_connection(self):
        settings = {"captionsEnabled": False, "translationEnabled": False, "headUpAngle": 12}
        await self.controller.settings_write(settings)
        await self.controller.close()
        self.assertEqual(await self.controller.settings_read(), settings)

    async def test_dashboard_install_reads_back_and_survives_a_power_cycle(self):
        path, digest = package(self.folder.name, "1.0.0", os.urandom(150_000))
        report = await self.controller.app_install(path, digest, "1.0.0")
        self.assertEqual((report["currentVersion"], report["currentSha256"]), ("1.0.0", digest))
        await self.reconnect()
        report = await self.controller.app_check()
        self.assertEqual((report["currentVersion"], report["currentSha256"]), ("1.0.0", digest))
        self.assertEqual(self.glasses.errors, [])

    async def test_update_replaces_and_a_cut_off_update_keeps_the_old_package(self):
        first, first_digest = package(self.folder.name, "1.0.0", os.urandom(40_000))
        second, second_digest = package(self.folder.name, "1.1.0", os.urandom(60_000))
        third, third_digest = package(self.folder.name, "1.2.0", os.urandom(50_000))
        await self.controller.app_install(first, first_digest, "1.0.0")
        report = await self.controller.app_install(second, second_digest, "1.1.0")
        self.assertEqual(report["currentVersion"], "1.1.0")

        # Begin 1.2.0, send one chunk, then lose power before the commit.
        session = await self.controller.get_session()
        data = third.read_bytes()
        body, _ = await session.request_app(2, {
            "package": transport.DASHBOARD_APP_ID, "version": "1.2.0", "sha256": third_digest,
            "size": len(data), "protocolVersion": transport.APP_PROTOCOL_VERSION,
        })
        self.assertIs(body.get("result"), True)
        body, _ = await session.request_app(
            3, {"package": transport.DASHBOARD_APP_ID, "offset": 0, "size": 384}, data[:384])
        self.assertIs(body.get("result"), True)
        await self.reconnect()
        report = await self.controller.app_check()
        self.assertEqual((report["currentVersion"], report["currentSha256"]), ("1.1.0", second_digest))

        with self.assertRaises(transport.ProtocolError):
            await self.controller.app_install(first, first_digest, "1.0.0")

    async def test_a_corrupted_upload_is_refused_at_commit(self):
        good, digest = package(self.folder.name, "1.0.0", os.urandom(20_000))
        data = bytearray(good.read_bytes())
        session = await self.controller.get_session()
        identity = {"package": transport.DASHBOARD_APP_ID, "version": "1.0.0", "sha256": digest}
        await session.request_app(2, {**identity, "size": len(data), "protocolVersion": 1})
        data[5000] ^= 0x01
        for offset in range(0, len(data), 384):
            chunk = bytes(data[offset:offset + 384])
            await session.request_app(
                3, {"package": transport.DASHBOARD_APP_ID, "offset": offset, "size": len(chunk)}, chunk)
        body, _ = await session.request_app(4, identity)
        self.assertIs(body.get("result"), False)
        self.assertIsNone((await self.controller.app_check())["currentVersion"])

    async def test_every_dashboard_field_reaches_the_feed(self):
        for index, field in enumerate(FIELDS):
            value = f"{field} {index}: Zürich → 9:30 ☔ 12°"
            self.assertEqual(await self.controller.app_sync(field, value), {"synced": field})
            self.assertEqual(self.glasses.feed(field), value)
        self.assertEqual(self.glasses.errors, [])

    async def test_long_fields_are_cut_on_a_character_boundary(self):
        for field in FIELDS:
            # 384 bytes is the most the relay sends (utf8Limit in server.mjs).
            value = "é" * 192
            await self.controller.app_sync(field, value)
            kept = self.glasses.feed(field)
            self.assertEqual(kept, "é" * (CAPACITY[field] // 2), field)
        await self.controller.app_sync("heard", "")
        self.assertEqual(self.glasses.feed("heard"), "")

    async def test_firmware_precheck_answers_and_never_offers_an_install(self):
        try:
            report = await self.controller.firmware_check()
        except transport.ProtocolError as error:
            self.fail(f"the transport cannot read io-local's firmware prechecks: {error}")
        # "iOrange" is what builds before the firmware was renamed call themselves.
        self.assertRegex(report["currentVersion"], "io-local|iOrange")
        # While io-local runs, a full OTA must stay refused: the relay's install gates need all three.
        self.assertEqual(
            (report["idle"], report["validationConfirmed"], report["spaceAvailable"]), (False, False, False))
        self.assertEqual(self.glasses.errors, [])


if __name__ == "__main__":
    unittest.main()
