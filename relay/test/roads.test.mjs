import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const relay = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const data = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-roads-test-"));
const database = path.join(data, "roads-test.db");
const port = 21000 + Math.floor(Math.random() * 1000);
const base = `http://127.0.0.1:${port}`;
let child;

before(async () => {
  child = spawn(process.execPath, ["server.mjs"], {
    cwd: relay,
    env: { ...process.env, GLASSES_RELAY_PORT: String(port), GLASSES_DATA_DIR: data, GLASSES_ROADS_DB: database },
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

async function request(route) {
  const response = await fetch(base + route);
  return { status: response.status, body: await response.json() };
}

// Each group of hand-written roads sits around its own centre, far enough apart that no query sees two groups.
const METRES = 111319.49;
const LON = -122;
const CLIP = 45, SIMPLIFY = 45.2, LONG = 45.4, MANY = 45.6;
const fixture = [];
function road(lat, highway, metres, tags = {}) {
  const east = METRES * Math.cos(lat * Math.PI / 180);
  fixture.push({ tags: { highway, ...tags }, points: metres.map(([x, y]) => [LON + x / east, lat + y / METRES]) });
}
const around = (lat, radius) => request(`/api/roads?lat=${lat}&lon=${LON}` + (radius ? `&radius=${radius}` : ""));
const length = (points) => points.slice(1).reduce((sum, p, i) => sum + Math.hypot(p[0] - points[i][0], p[1] - points[i][1]), 0);

road(CLIP, "primary", [[-1000, 40], [1000, 40]], { name: "Main Street" });
road(CLIP, "residential", [[500, -300], [700, -300], [700, -200], [500, -200]]);   // leaves the square and comes back
road(CLIP, "motorway_link", [[-100, -500], [100, -500]]);
road(CLIP, "tertiary", [[-312, 100], [-250, 104]]);
road(CLIP, "residential", [[0, 300], [10, 300]]);                                   // too short to draw
road(CLIP, "residential", [[900, 0], [900, 200]]);                                  // outside 600 m, inside 1500 m
road(CLIP, "footway", [[-200, 200], [200, 200]]);
road(CLIP, "service", [[-200, 250], [200, 250]], { service: "driveway" });
road(CLIP, "service", [[-200, -250], [200, -250]], { service: "alley" });

road(SIMPLIFY, "residential", Array.from({ length: 21 }, (_, i) => [-200 + i * 20, 100 + (i % 2 ? 3 : 0)]));
road(SIMPLIFY, "residential", [[0, 0], [100, 1], [200, 0], [200, 150]]);

road(LONG, "secondary", Array.from({ length: 100 }, (_, i) => [-495 + i * 10, i % 2 ? 30 : -30]));

road(MANY, "motorway", [[-50, 500], [50, 500]]);
for (let i = 0; i < 3; i++) road(MANY, "primary", [[-300, 400 + i * 20], [-280, 400 + i * 20]]);
for (let i = 0; i < 70; i++) road(MANY, "residential", [[0, -350 + i * 10], [100 + i * 5, -350 + i * 10]]);

test("without a road database the answer is 503", async () => {
  const { status, body } = await around(CLIP);
  assert.equal(status, 503);
  assert.match(body.error, /not installed/);
});

test("the importer builds a database from hand-written roads", () => {
  const source = path.join(data, "roads.json");
  fs.writeFileSync(source, JSON.stringify(fixture));
  const done = spawnSync("/usr/bin/python3", ["-I", path.join(relay, "tools/import_roads.py"), "--json", source, database], { encoding: "utf8" });
  assert.equal(done.status, 0, done.stderr);
  // The footway and the driveway are not roads to drive on.
  assert.match(done.stdout, new RegExp(`^${fixture.length - 2} roads written`));
});

test("roads are projected to metres around the position and clipped to the square", async () => {
  const { status, body } = await around(CLIP);
  assert.equal(status, 200);
  assert.deepEqual([body.lat, body.lon, body.radius], [CLIP, LON, 600]);
  assert.deepEqual(body.roads, [
    { kind: 0, points: [[-100, -500], [100, -500]] },
    { kind: 1, points: [[-600, 40], [600, 40]] },
    { kind: 2, points: [[-312, 100], [-250, 104]] },
    { kind: 3, points: [[-200, -250], [200, -250]] },
    { kind: 3, points: [[500, -300], [600, -300]] },
    { kind: 3, points: [[600, -200], [500, -200]] },
  ]);
});

test("a wider radius reaches further and is capped at 1500 m", async () => {
  const wide = (await around(CLIP, 5000)).body;
  assert.equal(wide.radius, 1500);
  assert.deepEqual(wide.roads[1], { kind: 1, points: [[-1000, 40], [1000, 40]] });
  assert.ok(wide.roads.some((line) => line.points[0][0] === 900));
  assert.ok(wide.roads.some((line) => line.points.length === 4));   // the loop is whole again

  const narrow = (await around(CLIP, 150)).body;
  assert.deepEqual(narrow.roads, [{ kind: 1, points: [[-150, 40], [150, 40]] }]);
});

test("small wobbles are simplified away and real corners are kept", async () => {
  const { body } = await around(SIMPLIFY);
  assert.deepEqual(body.roads, [
    { kind: 3, points: [[-200, 100], [200, 100]] },
    { kind: 3, points: [[0, 0], [200, 0], [200, 150]] },
  ]);
});

test("a line of more than 32 points is split into joined lines", async () => {
  const { body } = await around(LONG);
  assert.equal(body.roads.length, 4);
  const lines = body.roads.toSorted((a, b) => a.points[0][0] - b.points[0][0]);
  for (const line of lines) {
    assert.equal(line.kind, 1);
    assert.ok(line.points.length <= 32 && line.points.length >= 2);
  }
  for (let i = 1; i < lines.length; i++) assert.deepEqual(lines[i].points[0], lines[i - 1].points.at(-1));
  const joined = lines.flatMap((line, i) => (i ? line.points.slice(1) : line.points));
  assert.deepEqual(joined, Array.from({ length: 100 }, (_, i) => [-495 + i * 10, i % 2 ? 30 : -30]));
});

test("at most 60 lines come back: the nearest ones, listed bigger roads first and then longer ones", async () => {
  const { body } = await around(MANY);
  assert.equal(body.roads.length, 60);
  const kinds = body.roads.map((line) => line.kind);
  assert.deepEqual(kinds, [...kinds].sort((a, b) => a - b));
  const streets = body.roads.filter((line) => line.kind === 3);
  const lengths = streets.map((line) => length(line.points));
  assert.deepEqual(lengths, [...lengths].sort((a, b) => b - a));
  // The street through the position is kept; the ones 350 m off, at the far end of the list, are not.
  const rows = streets.map((line) => line.points[0][1]);
  assert.ok(rows.includes(0));
  assert.ok(!rows.includes(-350) && !rows.includes(340));
});

test("a position outside the imported area has no roads", async () => {
  const { status, body } = await request("/api/roads?lat=10&lon=10");
  assert.equal(status, 200);
  assert.deepEqual(body, { lat: 10, lon: 10, radius: 600, roads: [] });
});

test("a missing or invalid position or radius is refused", async () => {
  for (const query of ["", "?lat=45", "?lon=-122", "?lat=abc&lon=-122", "?lat=45&lon=", "?lat=91&lon=-122",
    "?lat=45&lon=-181", "?lat=1e1&lon=-122", "?lat=45&lon=-122&radius=0", "?lat=45&lon=-122&radius=far",
    "?lat=45&lon=-122&radius=-600"]) {
    const { status, body } = await request("/api/roads" + query);
    assert.equal(status, 400, query);
    assert.ok(body.error);
  }
});

test("the road route is closed to requests the relay does not answer", async () => {
  const response = await fetch(`${base}/api/roads?lat=${CLIP}&lon=${LON}`, { headers: { "x-forwarded-for": "203.0.113.5" } });
  assert.equal(response.status, 403);
});
