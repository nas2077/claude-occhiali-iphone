import asyncio
import hashlib
import json
import os
from pathlib import Path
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

# Two tests need files that are not in this tree: the dashboard package and the stock firmware
# package. They are skipped when the files are absent.
STOCK_WORK = Path(os.environ.get("GLASSES_STOCK_WORK", Path.home() / ".hermes/work/rayneo-io-re"))


SETTINGS = {
    "captionsEnabled": False,
    "translationEnabled": True,
    "headUpAngle": 35,
}


class FakeBleakClient:
    instances = []
    disconnect_during_connect = False

    def __init__(self, target, disconnected_callback, timeout):
        self.target = target
        self.disconnected_callback = disconnected_callback
        self.is_connected = False
        self.notify = None
        self.writes = []
        self.services = self
        self.characteristic = types.SimpleNamespace(max_write_without_response_size=512)
        self.__class__.instances.append(self)

    async def connect(self):
        if self.__class__.disconnect_during_connect:
            self.disconnected_callback(self)
        self.is_connected = True

    async def read_gatt_char(self, characteristic):
        assert characteristic == transport.PAIRED
        return transport.PEER + bytes(14)

    async def start_notify(self, characteristic, callback):
        assert characteristic == transport.RX
        self.notify = callback

    def get_characteristic(self, characteristic):
        assert characteristic == transport.TX
        return self.characteristic

    async def write_gatt_char(self, characteristic, data, response):
        self.writes.append(bytes(data))
        sequence, business, payload = transport.Frames().feed(data)[0]
        if business == transport.CONNECTION_PAIRING and sequence == 0:
            fields = (
                transport.tlv(16, b"\x01")
                + transport.tlv(17, transport.PEER)
                + transport.tlv(26, b"")
            )
            reply = transport.tlv(17, fields)
        elif business == transport.CONNECTION_PAIRING and sequence == 1:
            random = b"abcd"
            reply = transport.tlv(
                25,
                transport.tlv(16, random)
                + transport.tlv(17, transport.proof(random, transport.PHONE, transport.PEER)),
            )
        elif business == transport.SYSTEM:
            reply = payload
        else:
            raise AssertionError("unexpected authenticated write")
        self.notify(None, transport.frame(sequence, business, reply))

    async def disconnect(self):
        self.is_connected = False


class FakeBleakScanner:
    finds = []

    @classmethod
    async def find_device_by_address(cls, address, timeout):
        cls.finds.append((address, timeout))
        return types.SimpleNamespace(address=address)


class BleakAuthenticationTests(unittest.IsolatedAsyncioTestCase):
    async def test_authenticates_once_then_uses_same_connection(self):
        FakeBleakClient.instances.clear()
        FakeBleakScanner.finds.clear()
        bleak = types.SimpleNamespace(BleakClient=FakeBleakClient, BleakScanner=FakeBleakScanner)
        with (
            mock.patch.dict(sys.modules, {"bleak": bleak}),
            mock.patch.object(transport.secrets, "token_bytes", return_value=b"1234"),
            mock.patch.object(transport.asyncio, "sleep", new=mock.AsyncMock()),
        ):
            session = await transport.RNLinkSession.connect()
            reply = await session.request(transport.SYSTEM, transport.encode_settings(SETTINGS))
            self.assertEqual(transport.decode_settings(reply), SETTINGS)
            self.assertEqual(session.sequence, 3)
            await session.close()
        self.assertEqual(len(FakeBleakClient.instances), 1)
        self.assertEqual(FakeBleakScanner.finds, [(transport.MAC, 10)])
        self.assertEqual(len(FakeBleakClient.instances[0].writes), 3)
        self.assertFalse(FakeBleakClient.instances[0].is_connected)

    async def test_transient_connect_disconnect_does_not_poison_session(self):
        FakeBleakClient.instances.clear()
        FakeBleakScanner.finds.clear()
        FakeBleakClient.disconnect_during_connect = True
        bleak = types.SimpleNamespace(BleakClient=FakeBleakClient, BleakScanner=FakeBleakScanner)
        try:
            with (
                mock.patch.dict(sys.modules, {"bleak": bleak}),
                mock.patch.object(transport.secrets, "token_bytes", return_value=b"1234"),
                mock.patch.object(transport.asyncio, "sleep", new=mock.AsyncMock()),
            ):
                session = await transport.RNLinkSession.connect()
                await session.close()
        finally:
            FakeBleakClient.disconnect_during_connect = False
        self.assertEqual(len(FakeBleakClient.instances), 1)
        self.assertEqual(len(FakeBleakClient.instances[0].writes), 2)
        self.assertFalse(FakeBleakClient.instances[0].is_connected)


class WireTransportTests(unittest.TestCase):
    def test_fragmented_frame_roundtrip(self):
        payload = b"\x08\x01\x10\x01\x1a\x02\x7b\x7d\x22\x00"
        raw = transport.frame(9, transport.MARS_FOTA, payload)
        stream = transport.Frames()
        packets = []
        for byte in raw:
            packets.extend(stream.feed(bytes([byte])))
        self.assertEqual(packets, [(9, transport.MARS_FOTA, payload)])

    def test_envelope_preserves_manifest_bytes_and_binary_slice(self):
        manifest_value = [{"Name": "nuttx_ap.bin"}] * 20
        manifest = json.dumps(manifest_value, separators=(",", ":")).encode()
        envelope = transport.encode_envelope(7, manifest, b"abc", include_empty_data=True)
        message_type, body, data = transport.parse_envelope(envelope)
        self.assertEqual(message_type, 7)
        self.assertEqual(body, manifest_value)
        self.assertEqual(data, b"abc")


class FakeSession:
    def __init__(self):
        self.sent = []
        self.requests = []
        self.replies = []
        self.closed = False

    async def send(self, business, payload):
        self.sent.append((business, bytes(payload)))

    async def request(self, business, payload):
        self.requests.append((business, bytes(payload)))
        if not self.replies:
            raise AssertionError("unexpected request")
        reply_business, reply = self.replies.pop(0)
        assert reply_business == business
        return reply

    async def close(self):
        self.closed = True


class SettingsTransportTests(unittest.TestCase):
    def test_write_then_readback_uses_persistent_authenticated_session(self):
        session = FakeSession()
        session.replies.append((transport.SYSTEM, transport.encode_settings(SETTINGS)))
        controller = transport.RNLinkController(lambda: session)

        result = asyncio.run(controller.settings_write(SETTINGS))

        self.assertEqual(result, SETTINGS)
        self.assertEqual(len(session.sent), 1)
        self.assertEqual(session.sent[0][0], transport.SYSTEM)
        self.assertEqual(session.sent[0][1][0:2], b"\x01\x03")
        self.assertEqual(session.sent[0][1][8], 35)
        self.assertEqual(session.sent[0][1][10:12], b"\x00\x01")
        self.assertEqual(session.requests, [(transport.SYSTEM, b"\x01\x06")])
        self.assertEqual(controller.session, session)
        self.assertFalse(session.closed)

    def test_readback_mismatch_fails_without_retry(self):
        session = FakeSession()
        mismatched = dict(SETTINGS, headUpAngle=20)
        session.replies.append((transport.SYSTEM, transport.encode_settings(mismatched)))
        controller = transport.RNLinkController(lambda: session)

        with self.assertRaises(transport.ProtocolError):
            asyncio.run(controller.settings_write(SETTINGS))

        self.assertEqual(len(session.sent), 1)
        self.assertEqual(len(session.requests), 1)
        self.assertTrue(session.closed)

    def test_read_requires_extended_cleanroom_settings(self):
        session = FakeSession()
        session.replies.append((transport.SYSTEM, b"\x01\x03" + bytes(8)))
        controller = transport.RNLinkController(lambda: session)

        with self.assertRaises(transport.ProtocolError):
            asyncio.run(controller.settings_read())

        self.assertEqual(len(session.requests), 1)
        self.assertTrue(session.closed)


class FakeAppSession:
    def __init__(self, current_version="0.9.0", supported=True, commit=True):
        self.current_version = current_version
        self.current_sha256 = "b" * 64 if current_version else None
        self.supported = supported
        self.commit = commit
        self.requests = []
        self.received = bytearray()
        self.identity = None
        self.closed = False

    async def request_app(self, message_type, body, data=b""):
        self.requests.append((message_type, dict(body), bytes(data)))
        if message_type == 1:
            return {
                "package": transport.DASHBOARD_APP_ID,
                "protocolVersion": transport.APP_PROTOCOL_VERSION,
                "runtimeSupported": self.supported,
                "currentVersion": self.current_version if self.supported else None,
                "currentSha256": self.current_sha256 if self.supported else None,
            }, b""
        if message_type == 2:
            self.identity = body
            self.received.clear()
            return {"result": True, "package": transport.DASHBOARD_APP_ID}, b""
        if message_type == 3:
            if body["offset"] != len(self.received):
                raise AssertionError("out-of-order app chunk")
            self.received.extend(data)
            return {
                "result": True,
                "package": transport.DASHBOARD_APP_ID,
                "offset": body["offset"],
            }, b""
        if message_type == 4:
            if self.commit:
                expected = hashlib.sha256(self.received).hexdigest()
                assert expected == self.identity["sha256"]
                self.current_version = self.identity["version"]
                self.current_sha256 = expected
            return {"result": True, "package": transport.DASHBOARD_APP_ID}, b""
        if message_type == 5:
            return {"result": True, "package": transport.DASHBOARD_APP_ID}, b""
        raise AssertionError("unexpected app request")

    async def close(self):
        self.closed = True


class AppTransportTests(unittest.TestCase):
    def setUp(self):
        self.package = STOCK_WORK / "rayneo-dashboard/build/com.nelssec.rayneo_dashboard-1.0.0.gls"
        if not self.package.is_file():
            self.skipTest(f"{self.package} is not on this machine")
        self.sha256 = hashlib.sha256(self.package.read_bytes()).hexdigest()

    def install(self, controller):
        return asyncio.run(controller.app_install(str(self.package), self.sha256, "1.0.0"))

    def test_real_dashboard_bundle_chunks_commit_and_readback(self):
        session = FakeAppSession()
        controller = transport.RNLinkController(lambda: session)
        result = self.install(controller)
        types = [request[0] for request in session.requests]
        self.assertEqual(types[:2], [1, 2])
        self.assertEqual(types[-2:], [4, 1])
        self.assertEqual(types.count(3), 372)
        self.assertEqual(result["currentVersion"], "1.0.0")
        self.assertEqual(result["currentSha256"], self.sha256)
        self.assertFalse(session.closed)

    def test_same_version_never_begins_and_does_not_retry(self):
        session = FakeAppSession(current_version="1.0.0")
        controller = transport.RNLinkController(lambda: session)
        with self.assertRaises(transport.ProtocolError):
            self.install(controller)
        self.assertEqual([request[0] for request in session.requests], [1])
        self.assertTrue(session.closed)

    def test_commit_readback_mismatch_closes_without_retry(self):
        session = FakeAppSession(commit=False)
        controller = transport.RNLinkController(lambda: session)
        with self.assertRaises(transport.ProtocolError):
            self.install(controller)
        types = [request[0] for request in session.requests]
        self.assertEqual(types[-2:], [4, 1])
        self.assertEqual(types.count(4), 1)
        self.assertTrue(session.closed)

    def test_unsupported_runtime_is_a_connected_locked_report(self):
        session = FakeAppSession(current_version=None, supported=False)
        controller = transport.RNLinkController(lambda: session)
        report = asyncio.run(controller.app_check())
        self.assertTrue(report["connected"])
        self.assertFalse(report["runtimeSupported"])
        self.assertFalse(session.closed)

    def test_ready_made_dashboard_field_syncs_without_firmware_ota(self):
        session = FakeAppSession()
        controller = transport.RNLinkController(lambda: session)
        result = asyncio.run(controller.app_sync("nextEvent", "Next: standup"))
        self.assertEqual(result, {"synced": "nextEvent"})
        self.assertEqual(session.requests, [(5, {
            "package": transport.DASHBOARD_APP_ID,
            "field": "nextEvent",
        }, b"Next: standup")])
        self.assertFalse(session.closed)


class FakeOtaSession:
    def __init__(self):
        self.requests = []
        self.replies = []
        self.incoming = []
        self.sent = []
        self.closed = False
        self.characteristic = types.SimpleNamespace(max_write_without_response_size=244)

    async def request_fota(self, message_type, body):
        self.requests.append((message_type, body))
        if not self.replies:
            raise AssertionError("unexpected FOTA request")
        return self.replies.pop(0)

    async def send_fota(self, message_type, body, data=b""):
        self.sent.append((message_type, bytes(body), bytes(data)))

    async def receive_fota(self):
        if not self.incoming:
            raise AssertionError("unexpected FOTA receive")
        return self.incoming.pop(0)

    async def close(self):
        self.closed = True


def firmware_reply(message_type, body):
    return message_type, body, b""


def successful_prechecks():
    return [
        firmware_reply(1, {
            "OsVersion": "Strix OS 1.0.8.22",
            "OtaValidationState": "idle",
            "OtaValidationConfirmed": True,
        }),
        firmware_reply(2, {"BatteryLevel": 88}),
        firmware_reply(3, {"Result": True}),
        firmware_reply(11, {"Result": True}),
        firmware_reply(4, {"Result": True}),
    ]


class OtaTransportTests(unittest.TestCase):
    def test_exact_stock_package_passes_strict_audit(self):
        filename = STOCK_WORK / "firmware/Strix-OS-1.0.8.22-original.zip"
        if not filename.is_file():
            self.skipTest(f"{filename} is not on this machine")
        package = transport.OtaPackage(
            filename,
            "329f84036737fbb76c21f9837bb9c01fc550f7ad185039ce97271fc02a1468d5",
        )
        self.assertEqual(package.zip_size, 11501289)
        self.assertEqual(len(package.rows), 23)
        self.assertEqual(package.slice({"Name": "nuttx_ap.bin", "Start": 0, "Size": 0})[1], b"")

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.package = Path(self.temporary.name) / "candidate.zip"
        self.member = bytes(range(32))
        self.manifest = json.dumps([{
            "Name": "nuttx_ap.bin",
            "Size": len(self.member),
            "Md5": hashlib.md5(self.member).hexdigest(),
            "BurnMode": 1,
            "BurnAddr": "",
            "BurnPath": "",
        }], separators=(",", ":")).encode()
        with zipfile.ZipFile(self.package, "w") as archive:
            archive.writestr("OtaFileInfo.json", self.manifest)
            archive.writestr("nuttx_ap.bin", self.member)
        self.package_sha256 = hashlib.sha256(self.package.read_bytes()).hexdigest()

    def tearDown(self):
        self.temporary.cleanup()

    def install(self, controller):
        return asyncio.run(controller.ota_install(
            str(self.package),
            self.package_sha256,
            "Strix OS test",
        ))

    def test_mode2_once_idempotent_pulls_progress_and_install(self):
        session = FakeOtaSession()
        session.replies.extend(successful_prechecks())
        slice_request = {"Name": "nuttx_ap.bin", "Start": 3, "Size": 7}
        session.incoming.extend([
            (5, {}, b""),
            (5, {}, b""),
            (6, {}, b""),
            (7, slice_request, b""),
            (7, slice_request, b""),
            (8, {"percent": 50}, b""),
            (9, {}, b""),
        ])
        controller = transport.RNLinkController(lambda: session)

        result = self.install(controller)

        self.assertEqual(result["state"], "installing")
        self.assertEqual([r[0] for r in session.requests], [1, 2, 3, 11, 4])
        self.assertEqual(session.requests[-1][1], {"Mode": 2})
        self.assertEqual([s[0] for s in session.sent], [5, 5, 6, 7, 7])
        self.assertEqual(json.loads(session.sent[0][1]), {"OtaVersion": "Strix OS test"})
        self.assertEqual(session.sent[2][1], self.manifest)
        self.assertEqual(session.sent[2][2], b"")
        self.assertEqual(session.sent[3][2], self.member[3:10])
        self.assertEqual(session.sent[3], session.sent[4])
        self.assertEqual(controller.progress, [{"percent": 50}])
        self.assertTrue(session.closed)

    def test_failure_notification_aborts_without_retry(self):
        session = FakeOtaSession()
        session.replies.extend(successful_prechecks())
        session.incoming.extend([(5, {}, b""), (10, {"errcode": 7}, b"")])
        controller = transport.RNLinkController(lambda: session)

        with self.assertRaises(transport.ProtocolError):
            self.install(controller)

        self.assertEqual([r[0] for r in session.requests], [1, 2, 3, 11, 4])
        self.assertEqual([s[0] for s in session.sent], [5])
        self.assertTrue(session.closed)

    def test_failed_precheck_never_sends_mode2(self):
        session = FakeOtaSession()
        session.replies.extend(successful_prechecks()[:3])
        session.replies.append(firmware_reply(11, {"Result": False}))
        controller = transport.RNLinkController(lambda: session)

        with self.assertRaises(transport.ProtocolError):
            self.install(controller)

        self.assertEqual([r[0] for r in session.requests], [1, 2, 3, 11])
        self.assertEqual(session.sent, [])
        self.assertTrue(session.closed)

    def test_negative_idle_precheck_is_a_connected_report(self):
        session = FakeOtaSession()
        session.replies.extend(successful_prechecks()[:3])
        session.replies.append(firmware_reply(11, {"Result": False}))
        controller = transport.RNLinkController(lambda: session)

        report = asyncio.run(controller.firmware_check(1234))

        self.assertTrue(report["connected"])
        self.assertFalse(report["idle"])
        self.assertTrue(report["spaceAvailable"])
        self.assertEqual([r[0] for r in session.requests], [1, 2, 3, 11])
        self.assertFalse(session.closed)


if __name__ == "__main__":
    unittest.main()
