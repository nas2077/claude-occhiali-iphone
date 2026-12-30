import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { HEIGHT, Viewer, WIDTH, messagesIn, stateIn } from "../mirror/wire.mjs";
import { mirrorDesk } from "../mirror.mjs";

// What the firmware's own code sent for screens drawn in its simulator (io-local-desktop-sim/tests/mirror.rs).
const pictures = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, "fixtures/mirror.json"), "utf8"))
  .map(({ sum, messages }) => ({ sum, messages: messages.split(" ").filter(Boolean).map((hex) => Buffer.from(hex, "hex")) }));
const packed = (messages) => Buffer.concat(messages.flatMap((m) => [Buffer.from([m.length & 255, m.length >> 8]), m]));
const sumOf = ({ pixels }) => {
  let sum = 0x811c9dc5;
  for (let i = 0; i < pixels.length; i += 2) sum = Math.imul(sum ^ (pixels[i] << 4 | pixels[i + 1]), 0x01000193) >>> 0;
  return sum;
};
const STATE = Buffer.from([1, 6, 0x81, 1, 0, 120, 0, 5, 1, 0x1c, 2, 220, 0]);

const relay = path.resolve(import.meta.dirname, "..");
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-mirror-test-"));
const port = 21000 + Math.floor(Math.random() * 1000);
const base = `http://127.0.0.1:${port}`;
let child, output = "";

before(async () => {
  child = spawn(process.execPath, ["server.mjs"], {
    cwd: relay, stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, GLASSES_RELAY_PORT: String(port), GLASSES_DATA_DIR: path.join(scratch, "data") },
  });
  child.stdout.on("data", (chunk) => { output += chunk; });
  child.stderr.on("data", (chunk) => { output += chunk; });
  const deadline = Date.now() + 10_000;
  while (!output.includes("glasses relay on")) {
    if (child.exitCode !== null || Date.now() > deadline) throw new Error(`Relay did not start: ${output}`);
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
});

after(() => {
  child?.kill("SIGTERM");
  fs.rmSync(scratch, { recursive: true, force: true });
});

/** An open page: what it is told, one event at a time. */
function watch(headers = {}) {
  return new Promise((resolve, reject) => {
    const request = http.get(`${base}/api/mirror/watch`, { headers }, (response) => {
      const events = [], waiting = [];
      let text = "";
      response.setEncoding("utf8").on("data", (chunk) => {
        text += chunk;
        for (let end; (end = text.indexOf("\n\n")) >= 0; text = text.slice(end + 2)) {
          const event = /^event: (.*)\ndata: (.*)$/.exec(text.slice(0, end));
          if (event) (waiting.shift() ?? ((e) => events.push(e)))({ event: event[1], data: event[2] });
        }
      });
      response.on("error", () => {});
      resolve({ status: response.statusCode, type: response.headers["content-type"], close: () => request.destroy(),
        next: () => events.length ? Promise.resolve(events.shift()) : new Promise((done) => waiting.push(done)) });
    });
    request.on("error", reject);
  });
}

const post = async (body, headers = {}) => {
  const response = await fetch(`${base}/api/mirror`, { method: "POST", body, headers });
  return { status: response.status, ...(await response.json()) };
};

test("real screens come out as the glasses drew them, whole ones and changes", () => {
  const viewer = new Viewer();
  assert.ok(pictures.length > 8);
  for (const { sum, messages } of pictures) {
    for (const message of messages) assert.notEqual(viewer.take(message), "lost");
    assert.equal(sumOf(viewer), sum);
  }
  assert.equal(viewer.lost, 0);
  assert.equal(viewer.pixels.length, WIDTH * HEIGHT);
  assert.ok(viewer.pixels.every((level) => level < 16));
});

test("after a gap nothing is shown until all rows come again, and what is missing is counted", () => {
  const viewer = new Viewer();
  const all = pictures.flatMap(({ messages }) => messages);
  const lasts = all.map((m, at) => m[6] & 1 ? at : -1).filter((at) => at >= 0);
  // The second frame loses a piece in the middle, so it and all that lean on it are passed over.
  const missing = lasts[0] + 2;
  let lost = false, whole = null;
  all.forEach((message, at) => {
    if (at === missing) return;
    const seen = viewer.take(message);
    if (seen === "lost") lost = true;
    if (lost && seen === "frame") {
      whole ??= message[6];
      assert.equal(viewer.waiting, false);
    }
  });
  assert.ok(lost);
  assert.equal(whole & 2, 2, "the first one shown after it begins a sending of all rows");
  assert.ok(viewer.lost > 0);
  assert.equal(sumOf(viewer), pictures.at(-1).sum);
});

test("made-up bytes never break the reader", () => {
  let seed = 7;
  const next = () => (seed = Math.imul(seed, 1103515245) + 12345 >>> 0) >>> 16;
  const viewer = new Viewer();
  for (let n = 0; n < 20_000; n++) {
    const body = Uint8Array.from({ length: next() % 60 }, () => next());
    viewer.take(Uint8Array.from([1, 6, 0x82, n & 255, n >> 8 & 255, next() % 3 ? 0 : next() % 4, next() & 7, 0, ...body]));
    messagesIn(body);
    stateIn(body);
  }
  assert.ok(viewer.pixels.every((level) => level < 16));
});

test("the state is read, and one from later firmware with more in it", () => {
  assert.deepEqual(stateIn(STATE), { on: true, why: 0, left: 120, fps: 5, dark: true });
  assert.deepEqual(stateIn(Buffer.concat([STATE, Buffer.from([9, 9])])), stateIn(STATE));
  assert.equal(stateIn(pictures[0].messages[0]), null);
});

test("what Lens posts reaches every open page as it was, and Lens hears who watches", async () => {
  assert.deepEqual(await post(Buffer.alloc(0)), { status: 200, watching: 0, key: false });
  const [one, two] = await Promise.all([watch(), watch({ "sec-fetch-site": "same-origin" })]);
  assert.match(one.type, /text\/event-stream/);
  assert.deepEqual(await one.next(), { event: "phone", data: "1" });
  await two.next();
  // Somebody new needs all rows, once.
  assert.deepEqual(await post(packed([STATE])), { status: 200, watching: 2, key: true });
  const body = packed(pictures[0].messages);
  assert.deepEqual(await post(body), { status: 200, watching: 2, key: false });
  for (const page of [one, two]) {
    assert.deepEqual(messagesIn(Buffer.from((await page.next()).data, "base64")).map(stateIn)[0].left, 120);
    const viewer = new Viewer();
    for (const message of messagesIn(Buffer.from((await page.next()).data, "base64"))) viewer.take(message);
    assert.equal(sumOf(viewer), pictures[0].sum);
  }
  await fetch(`${base}/api/mirror`, { method: "DELETE" });
  assert.deepEqual(await one.next(), { event: "phone", data: "0" });
  one.close();
  two.close();
  await new Promise((resolve) => setTimeout(resolve, 100));
  assert.equal((await post(Buffer.alloc(0))).watching, 0);
});

test("the pictures are for the owner, and in a browser for the relay's own page alone", async () => {
  const stranger = { "tailscale-user-login": "someone@example.com" };
  for (const at of ["/mirror", "/mirror/page.js", "/api/mirror/watch"]) assert.equal((await fetch(base + at, { headers: stranger })).status, 403, at);
  assert.equal((await fetch(`${base}/mirror`, { headers: { "x-forwarded-for": "192.0.2.1" } })).status, 403);
  for (const site of ["cross-site", "same-site", "none"]) assert.equal((await watch({ "sec-fetch-site": site })).status, 403, site);
  assert.equal((await post(packed([STATE]), { origin: "https://example.com" })).status, 403);
  assert.equal((await post(packed([STATE]), stranger)).status, 403);
  assert.equal((await post(Buffer.from([9, 0, 1]))).status, 400);
  assert.equal((await fetch(`${base}/mirror/../server.mjs`)).status, 404);
});

test("the page and its scripts are served, and may reach nothing but the relay", async () => {
  for (const at of ["/mirror", "/glasses/mirror"]) {
    const response = await fetch(base + at);
    assert.equal(response.status, 200);
    assert.match(response.headers.get("content-security-policy"), /default-src 'none'; script-src 'self';.*connect-src 'self'/);
    const text = await response.text();
    for (const [, src] of text.matchAll(/src="([^"]+)"/g)) assert.equal((await fetch(new URL(src, base + at))).status, 200, src);
    assert.doesNotMatch(text, /https?:\/\//);
  }
  assert.match((await fetch(`${base}/mirror/wire.mjs`)).headers.get("content-type"), /javascript/);
});

test("nothing of it is written down, and its posts do not fill the journal", () => {
  const files = fs.readdirSync(scratch, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  const piece = pictures[0].messages[0].subarray(8, 40);
  for (const entry of files) assert.equal(fs.readFileSync(path.join(entry.parentPath, entry.name)).includes(piece), false, entry.name);
  assert.doesNotMatch(output, /POST \/api\/mirror /);
});

/** A page's connection, with as much waiting in it as the test says. */
function slow() {
  const on = {};
  return { writableLength: 0, got: [], on, writeHead() {}, write(text) { this.got.push(text); }, end() {}, once() {}, emit: (name) => on[name]?.(),
    ...{ on: (name, body) => { on[name] = body; } } };
}

test("a page that cannot keep up is passed over, not queued for, and gets all rows when it can", () => {
  const desk = mirrorDesk(), page = slow();
  desk.watch({}, page);
  assert.equal(desk.post(packed([STATE])).key, true);
  const had = page.got.length;
  page.writableLength = 1 << 20;
  for (let n = 0; n < 50; n++) assert.equal(desk.post(packed(pictures[0].messages)).key, false);
  assert.equal(page.got.length, had);
  page.writableLength = 0;
  page.emit("drain");
  assert.equal(desk.post(packed([STATE])).key, true);
  assert.equal(page.got.length, had + 1);
  page.emit("close");
  assert.deepEqual(desk.post(Buffer.alloc(0)), { watching: 0, key: false });
  desk.over();
});

test("the pages are told when Lens has gone quiet, and only so many can watch", async () => {
  const desk = mirrorDesk({ goneAfter: 30 }), pages = Array.from({ length: 9 }, slow);
  assert.deepEqual(pages.map((page) => desk.watch({}, page)), [true, true, true, true, true, true, true, true, false]);
  desk.post(Buffer.alloc(0));
  assert.match(pages[0].got.at(-1), /event: phone\ndata: 1/);
  await new Promise((resolve) => setTimeout(resolve, 80));
  assert.match(pages[0].got.at(-1), /event: phone\ndata: 0/);
  for (const page of pages) page.emit("close");
});
