#!/usr/bin/env python3
"""Persistent authenticated RNLink/BLE control for the clean-room glasses.

The stock MARS_FOTA channel is glasses-driven. Settings use the System channel's
SettingsSync envelope with two clean-room trailing booleans and an explicit read
request. Dashboard bundles use the separate versioned APP_UPDATE channel with
hash-pinned chunks and installed-version/hash readback. No command is retried automatically.
"""

import asyncio
import binascii
import fcntl
import hashlib
import hmac
import json
import os
import secrets
import sys
import time
import zipfile
from pathlib import Path


SYSTEM = 0x0F
MARS_FOTA = 0x09
APP_UPDATE = 0xF2
APP_PROTOCOL_VERSION = 1
APP_CHUNK_SIZE = 384
DASHBOARD_APP_ID = "com.nelssec.rayneo_dashboard"
APP_SYNC_FIELDS = {
    "nextEvent", "weather", "nextReminder", "agents", "heard",
    "recentTitle", "recentSummary", "lastQuestion", "lastAnswer", "todos",
}
CONNECTION_PAIRING = 0x10
SETTINGS_WRITE_TAG = 0x03
SETTINGS_READ_TAG = 0x06


def _local():
    """Values for one pair of glasses: the environment first, then local.json beside this file."""
    try:
        kept = json.loads((Path(__file__).resolve().parent / "local.json").read_text())
    except (OSError, ValueError):
        kept = {}

    def six(name, key):
        text = (os.environ.get(name) or kept.get(key) or "").replace(":", "").replace("-", "")
        try:
            value = bytes.fromhex(text)
        except ValueError:
            value = b""
        return value if len(value) == 6 else b""

    name = os.environ.get("GLASSES_BLE_NAME") or kept.get("glassesName") or "The glasses"
    return six("GLASSES_BLE_ADDRESS", "glassesAddress"), six("GLASSES_BLE_PHONE_ID", "phoneId"), name


# PEER is the Bluetooth address of the glasses. PHONE is six bytes that name this computer to
# them; the glasses keep it when they pair. Both are empty until they are set.
PEER, PHONE, NAME = _local()
MAC = ":".join(f"{byte:02X}" for byte in PEER)
RX = "7db3e235-3608-41f3-a03c-955fcbd2ea4b"
TX = "ea8b70d5-2bd3-49ab-9c31-9c38b2c3c4f9"
PAIRED = "ea8b60c5-2bd3-49ab-9c31-9d38b1c5c5f9"
SALT = bytes.fromhex("0712c8ad27744195de5fa1ea6d025fb8")


class ProtocolError(Exception):
    pass


# Seconds between packets of one message. A 51200-byte firmware slice is a few hundred packets, and
# the glasses ask again if a slice takes too long, so an install sets this lower.
PACING = float(os.environ.get("GLASSES_BLE_PACING_MS", "30")) / 1000
# A firmware install starts with this much shorter pause and goes back to PACING for the rest of
# the install the first time the glasses ask for a slice twice.
INSTALL_PACING = float(os.environ.get("GLASSES_BLE_INSTALL_PACING_MS", "4")) / 1000


def crc(data):
    return binascii.crc_hqx(data, 0)


def varint(value):
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return bytes(result)


def frame(sequence, business, payload):
    body = sequence.to_bytes(2, "big") + bytes([0, business]) + payload
    return b"\xAA\x55" + len(body).to_bytes(2, "big") + body + crc(body).to_bytes(2, "big")


class Frames:
    def __init__(self):
        self.buffer = bytearray()

    def feed(self, data):
        self.buffer.extend(data)
        packets = []
        while len(self.buffer) >= 4:
            magic = bytes(self.buffer[:2])
            if magic not in (b"\xAA\x55", b"\x55\xAA"):
                start = self.buffer.find(b"\xAA\x55", 1)
                if start < 0:
                    self.buffer.clear()
                    break
                del self.buffer[:start]
                continue
            size = int.from_bytes(self.buffer[2:4], "big") + 6
            if size < 10:
                raise ProtocolError("invalid RNLink frame length")
            if len(self.buffer) < size:
                break
            raw = bytes(self.buffer[:size])
            del self.buffer[:size]
            if crc(raw[4:-2]) != int.from_bytes(raw[-2:], "big"):
                raise ProtocolError("RNLink frame CRC mismatch")
            if magic == b"\x55\xAA":
                continue
            if raw[6] != 0:
                raise ProtocolError("unsupported RNLink frame metadata")
            packets.append((int.from_bytes(raw[4:6], "big"), raw[7], raw[8:-2]))
        return packets


def encode_envelope(message_type, json_bytes, data=b"", include_empty_data=True):
    payload = b"\x08\x01\x10" + bytes([message_type])
    payload += b"\x1a" + varint(len(json_bytes)) + json_bytes
    if data or include_empty_data or message_type == 7:
        payload += b"\x22" + varint(len(data)) + data
    return payload


def parse_envelope(payload):
    fields = {}
    offset = 0

    def read_varint():
        nonlocal offset
        value = 0
        for shift in range(0, 70, 7):
            if offset >= len(payload):
                raise ProtocolError("truncated envelope varint")
            byte = payload[offset]
            offset += 1
            value |= (byte & 127) << shift
            if byte < 128:
                return value
        raise ProtocolError("envelope varint overflow")

    while offset < len(payload):
        key = read_varint()
        field, wire = key >> 3, key & 7
        if field == 0 or field in fields:
            raise ProtocolError("invalid envelope field")
        if wire == 0:
            fields[field] = read_varint()
        elif wire == 2:
            size = read_varint()
            if size > len(payload) - offset:
                raise ProtocolError("truncated envelope bytes")
            fields[field] = payload[offset:offset + size]
            offset += size
        else:
            raise ProtocolError("unsupported envelope wire type")
    if fields.get(1) != 1 or type(fields.get(2)) is not int or not isinstance(fields.get(3, b""), bytes):
        raise ProtocolError("not a MARS_FOTA envelope")
    # The glasses leave the JSON out of a request that has nothing to say (types 5 and 6).
    try:
        body = json.loads(fields[3]) if fields.get(3) else {}
    except Exception as error:
        raise ProtocolError("invalid MARS_FOTA JSON") from error
    return fields[2], body, fields.get(4, b"")


def tlv(tag, value):
    return bytes([tag]) + len(value).to_bytes(2, "big") + value


def untlv(data):
    fields = []
    while data:
        if len(data) < 3:
            raise ProtocolError("truncated TLV")
        size = int.from_bytes(data[1:3], "big")
        if size > len(data) - 3:
            raise ProtocolError("truncated TLV")
        fields.append((data[0], data[3:3 + size]))
        data = data[3 + size:]
    return fields


def container(payload, tag):
    outer = untlv(payload)
    if len(outer) != 1 or outer[0][0] != tag:
        raise ProtocolError("unexpected authentication container")
    fields = untlv(outer[0][1])
    if len(dict(fields)) != len(fields):
        raise ProtocolError("duplicate authentication fields")
    return dict(fields)


def version_request(phone):
    fields = [
        (16, b"\x01"),
        (17, phone),
        (18, b"RayNeo PC Probe"),
        (19, b"\x02"),
        (22, b"Linux"),
        (23, b"PC"),
        (27, b"\x01"),
    ]
    return tlv(17, b"".join(tlv(tag, value) for tag, value in fields))


def proof(random, phone, peer):
    return hashlib.sha256(random + phone + peer + SALT).digest()


def json_bytes(value):
    return json.dumps(value, separators=(",", ":")).encode()


def version_parts(version):
    if not isinstance(version, str):
        raise ProtocolError("app version must be major.minor.patch")
    parts = version.split(".")
    if len(parts) != 3 or any(not part.isdigit() for part in parts):
        raise ProtocolError("app version must be major.minor.patch")
    try:
        return tuple(int(part) for part in parts)
    except ValueError as error:
        raise ProtocolError("app version is invalid") from error


def valid_app_hash(value):
    return (
        isinstance(value, str)
        and len(value) == 64
        and all(character in "0123456789abcdefABCDEF" for character in value)
    )


def validate_settings(settings):
    if not isinstance(settings, dict):
        raise ProtocolError("settings must be an object")
    if set(settings) != {"captionsEnabled", "translationEnabled", "headUpAngle"}:
        raise ProtocolError("incomplete clean-room settings")
    if not isinstance(settings["captionsEnabled"], bool):
        raise ProtocolError("captionsEnabled must be a boolean")
    if not isinstance(settings["translationEnabled"], bool):
        raise ProtocolError("translationEnabled must be a boolean")
    angle = settings["headUpAngle"]
    if not isinstance(angle, int) or isinstance(angle, bool) or not 0 <= angle <= 60:
        raise ProtocolError("headUpAngle must be from 0 to 60")


def encode_settings(settings):
    validate_settings(settings)
    return bytes([
        1,
        SETTINGS_WRITE_TAG,
        1,      # HeadUp wake mode; other io-local fields retain their defaults.
        1,      # distance preset
        210,    # brightness
        100,    # parallax
        1,      # light home
        1,      # tap sensitivity
        settings["headUpAngle"],
        0,      # debug HUD
        int(settings["captionsEnabled"]),
        int(settings["translationEnabled"]),
    ])


def decode_settings(payload):
    if len(payload) not in (12, 13) or payload[:2] != bytes([1, SETTINGS_WRITE_TAG]):
        raise ProtocolError("glasses do not support clean-room settings readback")
    if payload[10] not in (0, 1) or payload[11] not in (0, 1):
        raise ProtocolError("invalid clean-room settings readback")
    settings = {
        "captionsEnabled": bool(payload[10]),
        "translationEnabled": bool(payload[11]),
        "headUpAngle": payload[8],
    }
    validate_settings(settings)
    return settings


class RNLinkSession:
    """One authenticated Bleak connection; each request has at most one send."""

    def __init__(self, client):
        self.client = client
        self.queue = asyncio.Queue(maxsize=256)
        self.stream = Frames()
        self.failure = None
        self.sequence = 2
        self.characteristic = None
        self.maximum = None

    @classmethod
    async def connect(cls):
        try:
            from bleak import BleakClient, BleakScanner
        except ImportError as error:
            raise ProtocolError("the RNLink BLE Python environment is unavailable") from error
        # Return as soon as the exact glasses address is seen.  A full scanner
        # discover() always waits for its entire timeout, which can consume the
        # short pairing window before authentication even starts.
        if not PEER or not PHONE:
            raise ProtocolError("GLASSES_BLE_ADDRESS and GLASSES_BLE_PHONE_ID are not set (see relay/local.example.json)")
        target = await BleakScanner.find_device_by_address(MAC, timeout=10)
        if target is None:
            raise ProtocolError(f"{NAME} was not found by BLE scan")
        session = cls(None)
        client = BleakClient(target, disconnected_callback=session.disconnected, timeout=15)
        session.client = client
        try:
            await client.connect()
            # BlueZ can retry a transient LE connection abort internally.  Its
            # first failed attempt invokes disconnected_callback before the
            # retried connection succeeds; that early notification must not
            # poison the authenticated session's permanent failure state.
            session.failure = None
            while not session.queue.empty():
                session.queue.get_nowait()
            await session.authenticate()
            return session
        except Exception:
            await session.close()
            raise

    def queue_failure(self, error):
        if self.failure is not None:
            return
        self.failure = error
        while not self.queue.empty():
            self.queue.get_nowait()
        try:
            self.queue.put_nowait(error)
        except asyncio.QueueFull:
            pass

    def receive_notification(self, _, data):
        if self.failure is not None:
            return
        try:
            for _, business, payload in self.stream.feed(data):
                self.queue.put_nowait((business, payload))
        except (ProtocolError, asyncio.QueueFull) as error:
            self.queue_failure(error)

    def disconnected(self, _):
        self.queue_failure(ProtocolError("RNLink/BLE disconnected"))

    async def authenticate(self):
        descriptor = bytes(await self.client.read_gatt_char(PAIRED))
        if len(descriptor) != 20 or descriptor[:6] != PEER:
            raise ProtocolError("paired descriptor mismatch")
        await self.client.start_notify(RX, self.receive_notification)
        await asyncio.sleep(3)
        self.characteristic = self.client.services.get_characteristic(TX)
        if self.characteristic is None:
            raise ProtocolError("RNLink write characteristic is unavailable")
        self.maximum = self.characteristic.max_write_without_response_size
        if not self.maximum:
            raise ProtocolError("RNLink write size is unavailable")

        await self.send_raw(0, CONNECTION_PAIRING, version_request(PHONE))
        fields = container(await self.receive_frame(CONNECTION_PAIRING, 17), 17)
        if fields.get(16) not in (b"\x01", b"\x02") or fields.get(17) != PEER:
            raise ProtocolError("authentication version or peer mismatch")
        if fields.get(26, b"") or 25 in fields:
            raise ProtocolError("account/key authentication is unsupported")
        random = secrets.token_bytes(4)
        await self.send_raw(
            1,
            CONNECTION_PAIRING,
            tlv(24, tlv(16, random) + tlv(17, proof(random, PHONE, PEER))),
        )
        fields = container(await self.receive_frame(CONNECTION_PAIRING, 25), 25)
        expected = proof(fields.get(16, b""), PHONE, PEER)
        if not hmac.compare_digest(expected, fields.get(17, b"")):
            raise ProtocolError("peer authentication proof mismatch")
        await asyncio.sleep(5)
        while not self.queue.empty():
            self.queue.get_nowait()

    async def send_raw(self, sequence, business, payload):
        if self.failure is not None:
            raise self.failure
        raw = frame(sequence, business, payload)
        # The packet size grows shortly after connecting, once both ends have agreed on it.
        # Never more than 244 bytes: a Bluetooth value is at most 512 bytes, the link can offer 514,
        # and the glasses lose every multi-packet message sent in 514-byte packets.
        size = min(self.characteristic.max_write_without_response_size or self.maximum, 244)
        started = time.monotonic()
        for offset in range(0, len(raw), size):
            await self.client.write_gatt_char(
                self.characteristic,
                raw[offset:offset + size],
                response=False,
            )
            await asyncio.sleep(getattr(self, "pacing", PACING))
        if len(raw) > 1024:
            trace(f"sent {len(raw)} bytes in {size}-byte packets over {time.monotonic() - started:.1f}s", b"")

    async def send(self, business, payload):
        sequence = self.sequence
        self.sequence = (self.sequence + 1) & 0xFFFF
        await self.send_raw(sequence, business, payload)

    async def receive_frame(self, business, tag=None, timeout=12):
        async with asyncio.timeout(timeout):
            while True:
                item = await self.queue.get()
                if isinstance(item, Exception):
                    raise item
                reply_business, payload = item
                if reply_business == business and (tag is None or payload[:1] == bytes([tag])):
                    return payload

    async def request(self, business, payload):
        # The glasses echo every settings write and push status on their own, so frames from
        # before this request may be waiting. Answering from one of those returns old settings.
        while not self.queue.empty():
            stale = self.queue.get_nowait()
            if isinstance(stale, Exception):
                raise stale
        await self.send(business, payload)
        async with asyncio.timeout(12):
            while True:
                item = await self.queue.get()
                if isinstance(item, Exception):
                    raise item
                reply_business, reply = item
                if reply_business != business:
                    continue
                if business == SYSTEM and reply[:2] != bytes([1, SETTINGS_WRITE_TAG]):
                    continue
                return reply

    async def request_fota(self, message_type, body):
        await self.send(MARS_FOTA, encode_envelope(message_type, json_bytes(body)))
        reply_type, reply_body, data = await self.receive_fota(timeout=12)
        if reply_type != message_type:
            raise ProtocolError("unexpected MARS_FOTA reply type")
        return reply_type, reply_body, data

    async def receive_fota(self, timeout=None):
        async with asyncio.timeout(timeout):
            while True:
                item = await self.queue.get()
                if isinstance(item, Exception):
                    raise item
                business, payload = item
                if business == MARS_FOTA:
                    trace("glasses", payload)
                    try:
                        return parse_envelope(payload)
                    except ProtocolError as error:
                        raise ProtocolError(f"{error}: {payload[:48].hex()}") from error

    async def request_app(self, message_type, body, data=b""):
        await self.send(
            APP_UPDATE,
            encode_envelope(
                message_type,
                json_bytes(body),
                data,
                include_empty_data=False,
            ),
        )
        reply_type, reply_body, reply_data = await self.receive_app(timeout=12)
        if reply_type != message_type or not isinstance(reply_body, dict):
            raise ProtocolError("unexpected APP_UPDATE reply")
        return reply_body, reply_data

    async def receive_app(self, timeout=None):
        async with asyncio.timeout(timeout):
            while True:
                item = await self.queue.get()
                if isinstance(item, Exception):
                    raise item
                business, payload = item
                if business == APP_UPDATE:
                    return parse_envelope(payload)

    async def send_fota(self, message_type, body, data=b""):
        await self.send(
            MARS_FOTA,
            encode_envelope(
                message_type,
                body,
                data,
                include_empty_data=False,
            ),
        )

    async def close(self):
        try:
            if self.client.is_connected:
                await self.client.disconnect()
        except Exception:
            pass


class OtaPackage:
    """Audited random-access member database; never a streamed ZIP."""

    REQUIRED = {"Name", "Size", "Md5", "BurnMode", "BurnAddr", "BurnPath"}

    def __init__(self, filename, expected_sha256):
        self.filename = Path(filename)
        digest = hashlib.sha256(self.filename.read_bytes()).hexdigest()
        if not hmac.compare_digest(digest, expected_sha256):
            raise ProtocolError("OTA package SHA-256 mismatch")
        try:
            with zipfile.ZipFile(self.filename) as archive:
                bad = archive.testzip()
                if bad:
                    raise ProtocolError(f"OTA ZIP CRC failure at {bad}")
                infos = archive.infolist()
                names = [info.filename for info in infos if not info.is_dir()]
                if len(names) != len(set(names)):
                    raise ProtocolError("OTA ZIP contains duplicate members")
                self.files = {
                    info.filename: archive.read(info.filename)
                    for info in infos if not info.is_dir()
                }
        except ProtocolError:
            raise
        except Exception as error:
            raise ProtocolError(f"cannot read OTA package: {error}") from error
        self.zip_size = self.filename.stat().st_size
        self.manifest_bytes = self.files.get("OtaFileInfo.json")
        if self.manifest_bytes is None:
            raise ProtocolError("OTA package has no manifest")
        try:
            manifest = json.loads(self.manifest_bytes)
        except Exception as error:
            raise ProtocolError("OTA manifest is invalid JSON") from error
        if not isinstance(manifest, list):
            raise ProtocolError("OTA manifest is not a top-level array")
        self.rows = {}
        for row in manifest:
            if not isinstance(row, dict) or self.REQUIRED - row.keys():
                raise ProtocolError("OTA manifest row is incomplete")
            name = row["Name"]
            if not isinstance(name, str) or not name or name in self.rows:
                raise ProtocolError("OTA manifest has an invalid or duplicate Name")
            data = self.files.get(name)
            if data is None:
                raise ProtocolError("OTA manifest member is missing")
            if type(row["Size"]) is not int or row["Size"] != len(data):
                raise ProtocolError("OTA member size mismatch")
            if row["Md5"] != hashlib.md5(data).hexdigest():
                raise ProtocolError("OTA member MD5 mismatch")
            if row["BurnMode"] not in (1, 2, 3):
                raise ProtocolError("OTA BurnMode is unsupported")
            if row["BurnMode"] == 2 and not row["BurnAddr"]:
                raise ProtocolError("OTA BurnMode2 has no BurnAddr")
            if row["BurnMode"] == 3 and not row["BurnPath"]:
                raise ProtocolError("OTA BurnMode3 has no BurnPath")
            self.rows[name] = row
        if set(self.files) - set(self.rows) - {"OtaFileInfo.json"}:
            raise ProtocolError("OTA ZIP contains files absent from the manifest")

    def slice(self, request):
        if not isinstance(request, dict):
            raise ProtocolError("OTA slice request must be an object")
        name, start, size = request.get("Name"), request.get("Start"), request.get("Size")
        if not isinstance(name, str) or name not in self.rows:
            raise ProtocolError("OTA slice names an unknown member")
        if type(start) is not int or type(size) is not int or start < 0 or size < 0:
            raise ProtocolError("OTA slice range is invalid")
        data = self.files[name]
        end = start + size
        if end > len(data):
            raise ProtocolError("OTA slice range exceeds the member")
        body = json.dumps(
            {"Name": name, "Start": start, "Size": size},
            separators=(",", ":"),
        ).encode()
        return body, data[start:end]


class AppPackage:
    """Hash-pinned Glassly dashboard bundle for APP_PROTOCOL_VERSION 1."""

    def __init__(self, filename, expected_sha256, expected_version):
        self.filename = Path(filename)
        self.version = expected_version
        version_parts(expected_version)
        if not valid_app_hash(expected_sha256):
            raise ProtocolError("app package SHA-256 is invalid")
        if self.filename.stat().st_size > 16 * 1024 * 1024:
            raise ProtocolError("app package exceeds the 16 MiB limit")
        self.data = self.filename.read_bytes()
        self.sha256 = hashlib.sha256(self.data).hexdigest()
        if not hmac.compare_digest(self.sha256, expected_sha256.lower()):
            raise ProtocolError("app package SHA-256 mismatch")
        try:
            with zipfile.ZipFile(self.filename) as archive:
                if archive.testzip() is not None:
                    raise ProtocolError("app package ZIP CRC failure")
                names = [info.filename for info in archive.infolist() if not info.is_dir()]
                if len(names) != len(set(names)) or "miniapp.json" not in names:
                    raise ProtocolError("app package has no unique miniapp.json")
                manifest = json.loads(archive.read("miniapp.json"))
        except ProtocolError:
            raise
        except Exception as error:
            raise ProtocolError(f"cannot read app package: {error}") from error
        if (
            not isinstance(manifest, dict)
            or manifest.get("packageName") != DASHBOARD_APP_ID
            or manifest.get("version") != expected_version
        ):
            raise ProtocolError("app package identity/version does not match the candidate")


class RNLinkController:
    """Serial operations over one exclusive, persistent authenticated session."""

    def __init__(self, session_factory):
        self.session_factory = session_factory
        self.session = None
        self.progress = []
        self.ota_started = False

    async def get_session(self):
        if self.session is None:
            session = self.session_factory()
            if hasattr(session, "__await__"):
                session = await session
            self.session = session
        return self.session

    async def fail(self, error):
        session, self.session = self.session, None
        if session is not None:
            await session.close()
        if isinstance(error, ProtocolError):
            raise error
        raise ProtocolError(str(error)) from error

    async def firmware_check(self, ota_size=11501289):
        session = await self.get_session()
        try:
            replies = {}
            for message_type, body in [
                (1, {}),
                (2, {}),
                (3, {"OtaSize": ota_size}),
                (11, {}),
            ]:
                reply_type, reply_body, _ = await session.request_fota(message_type, body)
                if reply_type != message_type or not isinstance(reply_body, dict):
                    raise ProtocolError("unexpected MARS_FOTA precheck reply")
                replies[message_type] = reply_body
            version = replies[1]
            battery = replies[2].get("BatteryLevel")
            if not isinstance(version.get("OsVersion"), str) or not version["OsVersion"]:
                raise ProtocolError("firmware precheck has no OsVersion")
            if type(battery) is not int or not 0 <= battery <= 100:
                raise ProtocolError("firmware precheck has no valid BatteryLevel")
            if replies[3].get("Result") is not True and replies[3].get("Result") is not False:
                raise ProtocolError("firmware space precheck has no boolean Result")
            if replies[11].get("Result") is not True and replies[11].get("Result") is not False:
                raise ProtocolError("firmware idle precheck has no boolean Result")
            return {
                "connected": True,
                "currentVersion": version["OsVersion"],
                "batteryLevel": battery,
                "idle": version.get("OtaValidationState") == "idle" and replies[11]["Result"],
                "validationConfirmed": version.get("OtaValidationConfirmed") is True,
                "spaceAvailable": replies[3]["Result"],
            }
        except Exception as error:
            await self.fail(error)

    async def ota_install(self, filename, expected_sha256, target_version):
        if self.ota_started:
            raise ProtocolError("OTA Mode:2 was already sent in this controller")
        package = OtaPackage(filename, expected_sha256)
        if not isinstance(target_version, str) or not target_version:
            raise ProtocolError("OTA target version is required")
        report = await self.firmware_check(package.zip_size)
        if (
            report["batteryLevel"] < 20
            or not report["idle"]
            or not report["validationConfirmed"]
            or not report["spaceAvailable"]
        ):
            await self.fail(ProtocolError("firmware install gates did not pass"))
        session = await self.get_session()
        # A firmware slice in the 20-byte packets of a fresh connection takes longer than the
        # glasses wait for it. Do not start until the link has agreed on larger ones.
        for _ in range(40):
            if (session.characteristic.max_write_without_response_size or 0) >= 100:
                break
            await asyncio.sleep(0.5)
        else:
            await self.fail(ProtocolError("the Bluetooth link only allows 20-byte packets; too slow to install"))
        self.ota_started = True
        session.pacing = min(PACING, INSTALL_PACING)
        asked = None
        try:
            reply_type, body, _ = await session.request_fota(4, {"Mode": 2})
            if reply_type != 4 or not isinstance(body, dict) or body.get("Result") is not True:
                raise ProtocolError("glasses did not accept the OTA start page")
            while True:
                message_type, body, _ = await session.receive_fota()
                if message_type == 5:
                    response = json.dumps(
                        {"OtaVersion": target_version}, separators=(",", ":")
                    ).encode()
                    await session.send_fota(5, response)
                elif message_type == 6:
                    await session.send_fota(6, package.manifest_bytes)
                elif message_type == 7:
                    response, data = package.slice(body)
                    if response == asked and session.pacing < PACING:
                        session.pacing = PACING
                        trace("slice asked for twice; back to the slow pace", b"")
                    asked = response
                    await session.send_fota(7, response, data)
                elif message_type == 8:
                    self.progress.append(body)
                elif message_type == 9:
                    await self.close()
                    return {"state": "installing", "progress": self.progress}
                elif message_type == 10:
                    raise ProtocolError("glasses reported an OTA processing failure")
                else:
                    raise ProtocolError(f"unexpected OTA message type {message_type}")
        except Exception as error:
            await self.fail(error)

    async def settings_read(self):
        session = await self.get_session()
        try:
            reply = await session.request(SYSTEM, bytes([1, SETTINGS_READ_TAG]))
            return decode_settings(reply)
        except Exception as error:
            await self.fail(error)

    async def settings_write(self, settings):
        session = await self.get_session()
        try:
            await session.send(SYSTEM, encode_settings(settings))
            reply = await session.request(SYSTEM, bytes([1, SETTINGS_READ_TAG]))
            readback = decode_settings(reply)
            if readback != settings:
                raise ProtocolError("glasses settings readback did not match the write")
            return readback
        except Exception as error:
            await self.fail(error)

    async def app_check(self, package=DASHBOARD_APP_ID):
        if package != DASHBOARD_APP_ID:
            raise ProtocolError("unsupported app package")
        session = await self.get_session()
        try:
            body, _ = await session.request_app(
                1,
                {"package": package, "protocolVersion": APP_PROTOCOL_VERSION},
            )
            if (
                body.get("package") != package
                or body.get("protocolVersion") != APP_PROTOCOL_VERSION
                or not isinstance(body.get("runtimeSupported"), bool)
            ):
                raise ProtocolError("invalid APP_UPDATE capability reply")
            supported = body["runtimeSupported"]
            version = body.get("currentVersion")
            sha256 = body.get("currentSha256")
            if supported:
                if version is None and sha256 is None:
                    pass
                else:
                    version_parts(version)
                    if not valid_app_hash(sha256):
                        raise ProtocolError("invalid installed app SHA-256")
            elif version is not None or sha256 is not None:
                raise ProtocolError("unsupported runtime returned an installed app")
            return {
                "connected": True,
                "runtimeSupported": supported,
                "protocolVersion": APP_PROTOCOL_VERSION,
                "currentVersion": version if supported else None,
                "currentSha256": sha256.lower() if supported and sha256 else None,
            }
        except Exception as error:
            await self.fail(error)

    async def app_install(self, filename, expected_sha256, target_version):
        package = AppPackage(filename, expected_sha256, target_version)
        try:
            report = await self.app_check()
            if not report["runtimeSupported"]:
                raise ProtocolError("clean-room dashboard app runtime is unavailable")
            current = report["currentVersion"]
            if current is not None and version_parts(package.version) <= version_parts(current):
                raise ProtocolError("dashboard app update is not newer than the installed version")
            session = await self.get_session()
            identity = {
                "package": DASHBOARD_APP_ID,
                "version": package.version,
                "sha256": package.sha256,
            }
            body, _ = await session.request_app(
                2,
                {**identity, "size": len(package.data), "protocolVersion": APP_PROTOCOL_VERSION},
            )
            if body.get("result") is not True or body.get("package") != DASHBOARD_APP_ID:
                raise ProtocolError("glasses rejected the dashboard app begin")
            for offset in range(0, len(package.data), APP_CHUNK_SIZE):
                chunk = package.data[offset:offset + APP_CHUNK_SIZE]
                body, _ = await session.request_app(
                    3,
                    {
                        "package": DASHBOARD_APP_ID,
                        "offset": offset,
                        "size": len(chunk),
                    },
                    chunk,
                )
                if (
                    body.get("result") is not True
                    or body.get("package") != DASHBOARD_APP_ID
                    or body.get("offset") != offset
                ):
                    raise ProtocolError("glasses rejected a dashboard app chunk")
            body, _ = await session.request_app(4, identity)
            if body.get("result") is not True or body.get("package") != DASHBOARD_APP_ID:
                raise ProtocolError("glasses rejected the dashboard app commit")
            readback = await self.app_check()
            if (
                readback["currentVersion"] != package.version
                or readback["currentSha256"] != package.sha256
            ):
                raise ProtocolError("dashboard app installed-version/hash readback mismatch")
            return readback
        except Exception as error:
            await self.fail(error)

    async def app_sync(self, field, value):
        if field not in APP_SYNC_FIELDS or not isinstance(value, str):
            raise ProtocolError("unsupported dashboard sync field")
        encoded = value.encode("utf-8")
        if len(encoded) > APP_CHUNK_SIZE:
            raise ProtocolError("dashboard sync field is too large")
        session = await self.get_session()
        try:
            body, _ = await session.request_app(
                5,
                {"package": DASHBOARD_APP_ID, "field": field},
                encoded,
            )
            if body.get("result") is not True or body.get("package") != DASHBOARD_APP_ID:
                raise ProtocolError("glasses rejected the dashboard sync field")
            return {"synced": field}
        except Exception as error:
            await self.fail(error)

    async def close(self):
        session, self.session = self.session, None
        if session is not None:
            await session.close()


async def handle_command(controller, request):
    operation = request.get("operation")
    if operation == "ping":
        return {"ok": True, "persistent": True}
    if operation == "firmware_check":
        return await controller.firmware_check(request.get("otaSize", 11501289))
    if operation == "settings_read":
        return await controller.settings_read()
    if operation == "settings_write":
        return await controller.settings_write(request.get("settings"))
    if operation == "app_check":
        return await controller.app_check(request.get("package", DASHBOARD_APP_ID))
    if operation == "app_install":
        return await controller.app_install(
            request.get("packagePath"),
            request.get("sha256"),
            request.get("targetVersion"),
        )
    if operation == "app_sync":
        return await controller.app_sync(request.get("field"), request.get("value"))
    if operation == "ota_install":
        return await controller.ota_install(
            request.get("package"),
            request.get("sha256"),
            request.get("targetVersion"),
        )
    if operation == "close":
        await controller.close()
        return {"ok": True}
    raise ProtocolError("unknown RNLink transport operation")


def trace(who, payload):
    """Append the start of an OTA message to GLASSES_FOTA_LOG, when that is set."""
    filename = os.environ.get("GLASSES_FOTA_LOG")
    if filename:
        with open(filename, "a") as log:
            log.write(f"{time.monotonic():.2f} {who} {len(payload)} {payload[:400].hex()}\n")


def exclusive_lock():
    filename = os.environ.get("GLASSES_RNLINK_LOCK")
    if not filename:
        return None
    Path(filename).parent.mkdir(parents=True, exist_ok=True)
    descriptor = os.open(filename, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError as error:
        os.close(descriptor)
        raise ProtocolError("another RNLink transport session is active") from error
    return descriptor


async def main():
    lock = exclusive_lock()
    controller = RNLinkController(RNLinkSession.connect)
    try:
        while True:
            line = await asyncio.to_thread(sys.stdin.readline)
            if not line:
                break
            request_id = None
            try:
                request = json.loads(line)
                if not isinstance(request, dict):
                    raise ProtocolError("transport request must be an object")
                request_id = request.get("id")
                result = await handle_command(controller, request)
                response = {"id": request_id, "result": result}
            except Exception as error:
                response = {"id": request_id, "error": str(error) or type(error).__name__}
            print(json.dumps(response, separators=(",", ":")), flush=True)
    finally:
        await controller.close()
        if lock is not None:
            os.close(lock)


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except Exception as error:
        print(json.dumps({"error": str(error) or type(error).__name__}), flush=True)
        raise SystemExit(1)
