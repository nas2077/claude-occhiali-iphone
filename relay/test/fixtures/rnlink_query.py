#!/usr/bin/env python3
"""Deterministic persistent RNLink transport fixture."""
import json
import os
from pathlib import Path
import sys

control = os.environ.get("MOCK_QUERY_CONTROL", "")
settings = {
    "captionsEnabled": True,
    "translationEnabled": True,
    "headUpAngle": 20,
}
app_version = "0.9.0"
app_sha256 = "b" * 64

for line in sys.stdin:
    request = json.loads(line)
    request_id = request.get("id")
    operation = request.get("operation")
    if operation == "ping":
        result = {"ok": True, "persistent": True}
    elif operation == "firmware_check":
        if control and Path(control + ".fail").exists():
            print(json.dumps({"id": request_id, "error": "BLE unavailable"}), flush=True)
            continue
        result = {
            "connected": True,
            "currentVersion": "Strix OS 1.0.8.22",
            "batteryLevel": 88,
            "idle": True,
            "validationConfirmed": True,
            "spaceAvailable": True,
        }
    elif operation == "settings_read":
        result = settings
    elif operation == "settings_write":
        if control and Path(control + ".settings-fail").exists():
            print(json.dumps({"id": request_id, "error": "settings readback failed"}), flush=True)
            continue
        settings = request["settings"]
        if control:
            Path(control + ".settings").write_text(json.dumps(settings))
        result = settings
    elif operation == "app_check":
        if control and Path(control + ".app-fail").exists():
            print(json.dumps({"id": request_id, "error": "app runtime unavailable"}), flush=True)
            continue
        if control and Path(control + ".app-version").exists():
            app_version = Path(control + ".app-version").read_text().strip()
            app_sha256 = "b" * 64
        if control and Path(control + ".app-unsupported").exists():
            result = {
                "connected": True,
                "runtimeSupported": False,
                "protocolVersion": 1,
                "currentVersion": None,
                "currentSha256": None,
            }
        else:
            result = {
                "connected": True,
                "runtimeSupported": True,
                "protocolVersion": 1,
                "currentVersion": app_version,
                "currentSha256": app_sha256,
            }
    elif operation == "app_install":
        if control and Path(control + ".app-install-fail").exists():
            print(json.dumps({"id": request_id, "error": "app readback failed"}), flush=True)
            continue
        app_version = request["targetVersion"]
        app_sha256 = request["sha256"]
        if control:
            Path(control + ".app-install").write_text(json.dumps({
                "version": app_version,
                "sha256": app_sha256,
            }))
        result = {
            "connected": True,
            "runtimeSupported": True,
            "protocolVersion": 1,
            "currentVersion": app_version,
            "currentSha256": app_sha256,
        }
    elif operation == "app_sync":
        if control:
            with Path(control + ".app-sync").open("a") as log:
                log.write(json.dumps({"field": request.get("field"), "value": request.get("value")}) + "\n")
        result = {"synced": request.get("field")}
    else:
        print(json.dumps({"id": request_id, "error": "unknown operation"}), flush=True)
        continue
    print(json.dumps({"id": request_id, "result": result}), flush=True)
