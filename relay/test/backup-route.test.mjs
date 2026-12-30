import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { answer, makeGlasses, pack } from "./support/synthetic-glasses.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const relay = path.resolve(here, "..");
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-backup-route-test-"));
const data = path.join(scratch, "data");
const port = 19000 + Math.floor(Math.random() * 1000);
const base = `http://127.0.0.1:${port}`;
const glasses = makeGlasses({ packageDir: path.join(scratch, "package") });
let child;

before(async () => {
  child = spawn(process.execPath, ["server.mjs"], {
    cwd: relay,
    env: { ...process.env, GLASSES_RELAY_PORT: String(port), GLASSES_DATA_DIR: data, GLASSES_STOCK_PACKAGE: path.join(scratch, "package") },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let output = "";
  child.stdout.on("data", (chunk) => { output += chunk; });
  child.stderr.on("data", (chunk) => { output += chunk; });
  child.output = () => output;
  const deadline = Date.now() + 10_000;
  while (!output.includes("glasses relay on")) {
    if (child.exitCode !== null) throw new Error(`Relay exited: ${output}`);
    if (Date.now() > deadline) throw new Error(`Relay did not start: ${output}`);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
});

after(() => {
  child?.kill("SIGTERM");
  fs.rmSync(scratch, { recursive: true, force: true });
});

const next = async (id, answers) => {
  const response = await fetch(`${base}/api/glasses-backup/next?n=48${id ? `&id=${id}` : ""}`, {
    method: "POST", headers: { "content-type": "application/octet-stream" }, body: pack(answers),
  });
  assert.equal(response.status, 200);
  return response.json();
};

test("the relay's route runs a whole backup, and the folder it leaves is private and verifies", async () => {
  let reply = await next(null, []);
  assert.deepEqual(reply.requests, [{ k: 20, j: "{\"s\":0}" }]);
  let rounds = 0;
  while (!reply.done) {
    assert.ok(reply.requests.length > 0 && reply.requests.length <= 48);
    assert.ok(reply.progress >= 0 && reply.progress <= 1);
    reply = await next(reply.id, reply.requests.map(({ k, j }) => answer(glasses, k, j)));
    assert.ok(++rounds < 2000);
  }
  assert.equal(reply.complete, true);
  assert.equal(reply.line, "Backed up and checked");
  const folder = path.join(data, "backup/020000000001");
  assert.equal(reply.folder, folder);
  assert.equal(fs.statSync(folder).mode & 0o777, 0o700);
  assert.equal(fs.statSync(path.join(folder, "nor.bin")).mode & 0o777, 0o600);
  assert.ok(fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor));
  // The journal names the route and nothing else: no address, no contents.
  assert.ok(child.output().includes("POST /api/glasses-backup/next"));
  assert.ok(!/020000000001|00:00:00:01/i.test(child.output()));

  // The check, as it is run by hand.
  const { spawnSync } = await import("node:child_process");
  const checked = spawnSync(process.execPath, ["tools/verify-backup.mjs", folder, "--package", path.join(scratch, "package")], { cwd: relay, encoding: "utf8" });
  assert.equal(checked.status, 1, "the page the chip would not read is a finding");
  assert.match(checked.stdout, /ok {4}factory .* \[only on this unit\]/);
  assert.match(checked.stdout, /1 pages would not read/);
  assert.match(checked.stdout, /^1 problems$/m);
});

test("answers with nothing before them are not filed: the glasses are asked what they are first", async () => {
  const stray = [answer(glasses, 21, JSON.stringify({ d: 0, o: 0xffc000, n: 512 }))];
  const reply = await next(null, stray);
  assert.equal(reply.id, null);
  assert.deepEqual(reply.requests, [{ k: 20, j: "{\"s\":0}" }]);
});
