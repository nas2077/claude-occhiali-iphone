#!/usr/bin/env python3
"""Check, and only when told to, install the audited io-local candidate on the glasses.

Without --install this only reads: it checks the package against its audit report, loads it with
the same code an install uses, and asks the glasses for their version, battery and update state.

With --install it sends the package after the same checks pass and after you type the package's
first eight hash characters. That writes the glasses' firmware. Run it yourself; nothing else does.

Run with the Python that has bleak, from the repository root:
  GLASSES_BLE_PYTHON io-local/tools/install_trial.py            # checks only
  GLASSES_BLE_PYTHON io-local/tools/install_trial.py --install  # writes firmware
"""

import argparse
import asyncio
import fcntl
import hashlib
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "relay"))
import rnlink_transport as transport  # noqa: E402

CANDIDATE = ROOT / "io-local/firmware/target/candidate"
STOCK_VERSION = "Strix OS 1.0.8.22"
LOCK = Path.home() / ".local/share/glasses-relay/rnlink.lock"


def fail(message):
    print(f"STOP: {message}")
    raise SystemExit(1)


def load_package():
    report = json.loads((CANDIDATE / "io-local-dual-1.0.8.22-audit.json").read_text())
    package = CANDIDATE / report["candidate"]
    digest = hashlib.sha256(package.read_bytes()).hexdigest()
    if report.get("offlineAudit") != "PASS":
        fail("the audit report does not say PASS")
    if digest != report["candidateSha256"]:
        fail("the package is not the one that was audited; run io-local/build-candidate.sh again")
    if report.get("stockVersion") != STOCK_VERSION:
        fail("the package was built for a different stock version")
    parsed = transport.OtaPackage(str(package), digest)
    print(f"package   {package.name}")
    print(f"sha256    {digest}")
    print(f"size      {parsed.zip_size} bytes, {len(parsed.rows)} members, audit PASS")
    return package, digest, parsed


def gates(report):
    problems = []
    if report["currentVersion"] != STOCK_VERSION:
        problems.append(f"glasses run {report['currentVersion']!r}, the package needs {STOCK_VERSION!r}")
    if report["batteryLevel"] < 50:
        problems.append(f"battery is {report['batteryLevel']}%, want 50% or more")
    if not report["idle"]:
        problems.append("the glasses are not idle (an update is in progress or unconfirmed)")
    if not report["validationConfirmed"]:
        problems.append("the glasses have not confirmed their current firmware")
    if not report["spaceAvailable"]:
        problems.append("the glasses report no room for the package")
    return problems


async def run(install):
    package, digest, parsed = load_package()
    LOCK.parent.mkdir(parents=True, exist_ok=True)
    lock = os.open(LOCK, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        fail("the relay is holding the glasses' Bluetooth link; release it first (see the README)")
    controller = transport.RNLinkController(transport.RNLinkSession.connect)
    try:
        # Some connections stay on 20-byte packets, which are too slow for the glasses' 20-second
        # wait per slice. Reconnect until this one has agreed on larger packets.
        for attempt in range(1, 9):
            try:
                session = await controller.get_session()
            except (TimeoutError, transport.ProtocolError) as error:
                print(f"link      attempt {attempt}: no connection ({error or 'timed out'})")
                await asyncio.sleep(3)
                continue
            for _ in range(12):
                size = session.characteristic.max_write_without_response_size or 0
                if size >= 100:
                    break
                await asyncio.sleep(0.5)
            print(f"link      attempt {attempt}: {size}-byte packets")
            if size >= 100:
                break
            await controller.close()
            await asyncio.sleep(3)
        else:
            fail("the Bluetooth link never agreed on packets large enough to install")
        report = await controller.firmware_check(parsed.zip_size)
        print(f"glasses   {report['currentVersion']}, battery {report['batteryLevel']}%")
        print(f"          idle {report['idle']}, confirmed {report['validationConfirmed']}, room {report['spaceAvailable']}")
        problems = gates(report)
        for problem in problems:
            print(f"NOT READY: {problem}")
        if problems:
            raise SystemExit(1)
        print("READY: every check passed.")
        if not install:
            print("Nothing was written. Add --install to send the package.")
            return
        print()
        print("This writes the glasses' firmware. io-local has never run on these glasses.")
        typed = input(f"Type the first eight characters of the hash ({digest[:8]}) to go ahead: ")
        if typed.strip() != digest[:8]:
            fail("not confirmed; nothing was written")
        result = await controller.ota_install(str(package), digest, STOCK_VERSION)
        for step in result.get("progress", []):
            print(f"progress  {json.dumps(step, separators=(',', ':'))}")
        print("The glasses took the whole package and are installing it. Leave them alone until they restart.")
    except transport.ProtocolError as error:
        fail(str(error))
    except TimeoutError:
        fail("the glasses did not answer in time")
    finally:
        await controller.close()
        os.close(lock)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--install", action="store_true", help="send the package; writes firmware")
    asyncio.run(run(parser.parse_args().install))
