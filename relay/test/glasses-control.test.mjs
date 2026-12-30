import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const relay = path.resolve(here, "..");
const data = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-control-test-"));
const queryControl = path.join(data, "query");
const port = 18000 + Math.floor(Math.random() * 1000);
const base = `http://127.0.0.1:${port}`;
let child;

before(async () => {
  child = spawn(process.execPath, ["server.mjs"], {
    cwd: relay,
    env: {
      ...process.env,
      GLASSES_RELAY_PORT: String(port),
      GLASSES_DATA_DIR: data,
      GLASSES_CONTROL_BIN: path.join(relay, "../control/target/debug/rayneo-cleanroom"),
      GLASSES_BLE_QUERY: path.join(here, "fixtures/rnlink_query.py"),
      MOCK_QUERY_CONTROL: queryControl,
    },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let output = "";
  child.stdout.on("data", (chunk) => { output += chunk; });
  child.stderr.on("data", (chunk) => { output += chunk; });
  const deadline = Date.now() + 10_000;
  while (!output.includes("glasses relay on")) {
    if (child.exitCode !== null) throw new Error(`Relay exited: ${output}`);
    if (Date.now() > deadline) throw new Error(`Relay did not start: ${output}`);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
});

after(() => {
  child?.kill("SIGTERM");
  fs.rmSync(data, { recursive: true, force: true });
});

async function request(route, method = "GET", body) {
  const response = await fetch(base + route, {
    method,
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  return { status: response.status, body: await response.json() };
}

test("glasses settings defaults, partial update, and validation", async () => {
  const initial = await request("/api/glasses/settings");
  assert.equal(initial.status, 200);
  assert.deepEqual(initial.body.settings, {
    captionsEnabled: true,
    translationEnabled: true,
    headUpAngle: 20,
  });
  assert.equal(initial.body.revision, 0);
  const configAlias = await request("/api/glasses/config");
  assert.equal(configAlias.status, 200);
  assert.deepEqual(configAlias.body.settings, initial.body.settings);

  for (const settings of [
    { headUpAngle: 61 },
    { captionsEnabled: "yes" },
    { unknown: true },
    {},
  ]) {
    const invalid = await request("/api/glasses/settings", "PUT", { settings });
    assert.equal(invalid.status, 400);
  }

  const updated = await request("/api/glasses/settings", "PUT", {
    settings: { headUpAngle: 35, captionsEnabled: false },
  });
  assert.equal(updated.status, 200);
  assert.deepEqual(updated.body.settings, {
    captionsEnabled: false,
    translationEnabled: true,
    headUpAngle: 35,
  });
  assert.equal(updated.body.revision, 1);
  assert.equal(updated.body.sync.state, "synced");
  assert.deepEqual(JSON.parse(fs.readFileSync(queryControl + ".settings", "utf8")), updated.body.settings);

  const reread = await request("/api/glasses/settings");
  assert.equal(reread.status, 200);
  assert.deepEqual(reread.body.settings, updated.body.settings);
});

test("settings stay pending after failed readback and sync on explicit save", async () => {
  fs.writeFileSync(queryControl + ".settings-fail", "offline");
  const pending = await request("/api/glasses/settings", "PUT", {
    settings: { headUpAngle: 40 },
  });
  assert.equal(pending.status, 200);
  assert.equal(pending.body.settings.headUpAngle, 40);
  assert.equal(pending.body.revision, 2);
  assert.equal(pending.body.sync.state, "pending");

  fs.rmSync(queryControl + ".settings-fail");
  const synced = await request("/api/glasses/settings", "PUT", {
    settings: { headUpAngle: 40 },
  });
  assert.equal(synced.status, 200);
  assert.equal(synced.body.revision, 2);
  assert.equal(synced.body.sync.state, "synced");
});

test("firmware install requires confirmation and a recent check", async () => {
  const initial = await request("/api/glasses/firmware");
  assert.equal(initial.status, 200);
  assert.equal(initial.body.connected, false);
  assert.equal(initial.body.canInstall, false);

  const unconfirmed = await request("/api/glasses/firmware/install", "POST", {});
  assert.equal(unconfirmed.status, 400);
  const unchecked = await request("/api/glasses/firmware/install", "POST", { confirm: true });
  assert.equal(unchecked.status, 409);
});

test("read-only firmware check succeeds but clean-room install stays guarded", async () => {
  const checked = await request("/api/glasses/firmware/check", "POST", {});
  assert.equal(checked.status, 200);
  assert.equal(checked.body.connected, true);
  assert.equal(checked.body.currentVersion, "Strix OS 1.0.8.22");
  assert.equal(checked.body.batteryLevel, 88);
  assert.equal(checked.body.updateAvailable, false);
  assert.equal(checked.body.canInstall, false);

  const install = await request("/api/glasses/firmware/install", "POST", { confirm: true });
  assert.equal(install.status, 409);
  const status = await request("/api/glasses/firmware");
  assert.equal(status.body.installState, "idle");
});

test("failed RNLink/BLE check is visible and never flashes", async () => {
  fs.writeFileSync(queryControl + ".fail", "offline");
  const checked = await request("/api/glasses/firmware/check", "POST", {});
  assert.equal(checked.status, 503);
  const status = await request("/api/glasses/firmware");
  assert.equal(status.status, 200);
  assert.equal(status.body.connected, false);
  assert.equal(status.body.canInstall, false);
  assert.match(status.body.detail, /RNLink|BLE|reach/i);
  const install = await request("/api/glasses/firmware/install", "POST", { confirm: true });
  assert.equal(install.status, 409);
});

test("dashboard candidate is versioned and runtime check failure stays locked", async () => {
  const initial = await request("/api/glasses/apps");
  assert.equal(initial.status, 200);
  assert.equal(initial.body.apps.length, 1);
  const app = initial.body.apps[0];
  assert.equal(app.package, "com.nelssec.rayneo_dashboard");
  assert.equal(app.protocolVersion, 1);
  assert.equal(app.candidateVersion, "1.0.0");
  assert.equal(app.canInstall, false);

  fs.writeFileSync(queryControl + ".app-fail", "offline");
  const checked = await request("/api/glasses/apps/check", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  assert.equal(checked.status, 503);
  const status = await request("/api/glasses/apps");
  assert.equal(status.body.apps[0].runtimeSupported, false);
  assert.equal(status.body.apps[0].canInstall, false);
  fs.rmSync(queryControl + ".app-fail");

  fs.writeFileSync(queryControl + ".app-unsupported", "native-only");
  const unsupported = await request("/api/glasses/apps/check", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  assert.equal(unsupported.status, 200);
  assert.equal(unsupported.body.connected, true);
  assert.equal(unsupported.body.runtimeSupported, false);
  assert.equal(unsupported.body.canInstall, false);
  const lockedInstall = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
    confirm: true,
  });
  assert.equal(lockedInstall.status, 409);
  fs.rmSync(queryControl + ".app-unsupported");
});

test("dashboard install is confirmed, hash-read back, and never automatically retried", async () => {
  fs.writeFileSync(queryControl + ".app-version", "0.9.0");
  fs.writeFileSync(queryControl + ".app-install-fail", "offline");
  const checked = await request("/api/glasses/apps/check", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  assert.equal(checked.status, 200);
  assert.equal(checked.body.currentVersion, "0.9.0");
  assert.equal(checked.body.updateAvailable, true);
  assert.equal(checked.body.canInstall, true);

  const unconfirmed = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  assert.equal(unconfirmed.status, 400);

  const failed = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
    confirm: true,
  });
  assert.equal(failed.status, 503);
  const failedStatus = await request("/api/glasses/apps");
  assert.equal(failedStatus.body.apps[0].installState, "failed");
  assert.equal(failedStatus.body.apps[0].canInstall, false);

  fs.rmSync(queryControl + ".app-install-fail");
  const noRetry = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
    confirm: true,
  });
  assert.equal(noRetry.status, 409);

  await request("/api/glasses/apps/check", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  fs.rmSync(queryControl + ".app-version");
  const installed = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
    confirm: true,
  });
  assert.equal(installed.status, 200);
  assert.equal(installed.body.currentVersion, "1.0.0");
  assert.equal(installed.body.updateAvailable, false);
  assert.equal(installed.body.installState, "idle");
  assert.equal(JSON.parse(fs.readFileSync(queryControl + ".app-install", "utf8")).version, "1.0.0");
});

test("up-to-date dashboard does not reinstall", async () => {
  const status = await request("/api/glasses/apps");
  assert.equal(status.body.apps[0].currentVersion, "1.0.0");
  assert.equal(status.body.apps[0].updateAvailable, false);
  const checked = await request("/api/glasses/apps/check", "POST", {
    package: "com.nelssec.rayneo_dashboard",
  });
  assert.equal(checked.body.canInstall, false);
  const install = await request("/api/glasses/apps/install", "POST", {
    package: "com.nelssec.rayneo_dashboard",
    confirm: true,
  });
  assert.equal(install.status, 409);
});

test("installed dashboard receives the relay glance and dashboard fields", async () => {
  const start = new Date(Date.now() + 30 * 60000).toISOString();
  const end = new Date(Date.now() + 60 * 60000).toISOString();
  await request("/api/dashboard", "PUT", {
    events: [{ title: "Design sync", start, end, allDay: false }],
  });
  await request("/api/reminders", "PUT", {
    items: [{ title: "Send the review", due: end }],
  });
  const synced = await request("/api/glasses/apps/sync", "POST", {});
  assert.equal(synced.status, 200);
  assert.equal(synced.body.synced, 10);
  const rows = fs.readFileSync(queryControl + ".app-sync", "utf8").trim().split("\n").map(JSON.parse);
  const fields = Object.fromEntries(rows.slice(-10).map((row) => [row.field, row.value]));
  assert.match(fields.nextEvent, /^Next: Design sync/);
  assert.match(fields.nextReminder, /Send the review/);
  assert.equal(Object.keys(fields).length, 10);
  assert.ok("agents" in fields);
  assert.ok("lastAnswer" in fields);
});
