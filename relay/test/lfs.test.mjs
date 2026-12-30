import assert from "node:assert/strict";
import { test } from "node:test";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";
import { Corrupt, Lfs, Missing, ctzHeader, ctzIndex, imageDevice, makeImage } from "../lfs.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
// Images written by the reference implementation (littlefs 2.11 through littlefs-python), with
// what it says is in them. Regenerate with the script named in backup/NOTES.md.
const reference = JSON.parse(fs.readFileSync(path.join(here, "fixtures/lfs-reference.json"), "utf8"));
const sha256 = (data) => crypto.createHash("sha256").update(data).digest("hex");

for (const fixture of reference) {
  test(`reads the reference image "${fixture.name}": every file, byte for byte, and the same blocks in use`, () => {
    const image = zlib.gunzipSync(Buffer.from(fixture.gz, "base64"));
    assert.equal(image.length, fixture.blockSize * fixture.blockCount);
    const lfs = new Lfs(imageDevice(image, fixture.blockSize));
    const superblock = lfs.superblock();
    assert.equal(superblock.blockSize, fixture.blockSize);
    assert.equal(superblock.blockCount, fixture.blockCount);
    assert.match(superblock.version, /^2\.[01]$/);
    const { files, meta, data } = lfs.walk();
    const found = {};
    for (const file of files) {
      found[file.path] = file.dir ? null : { size: file.size, sha256: sha256(lfs.read(file.entry)) };
    }
    assert.deepEqual(found, fixture.files);
    // The reference counts a block once however often it is reached; so must this.
    assert.equal(new Set([...meta, ...data]).size, fixture.used);
    assert.equal([...meta].filter((block) => data.has(block)).length, 0, "no block is both a directory and file data");
  });
}

test("a file's place in its skip list is found as the reference does", () => {
  const size = 131072;
  assert.deepEqual(ctzIndex(size, 0), [0, 0]);
  assert.deepEqual(ctzIndex(size, size - 1), [0, size - 1]);
  assert.deepEqual(ctzIndex(size, size), [1, 4]);
  assert.deepEqual(ctzIndex(size, 2 * size - 4), [2, 8]);
  assert.deepEqual(ctzIndex(size, 3 * size - 12), [3, 4]);
  assert.deepEqual(ctzIndex(size, 4 * size - 16), [4, 12]);
  assert.deepEqual([0, 1, 2, 3, 4, 8].map(ctzHeader), [0, 4, 8, 4, 12, 16]);
});

test("an image made by the test writer reads back, files across blocks and nested directories included", () => {
  const tree = {
    "hifi.bin": Buffer.alloc(300000, 7),
    "smf.json": Buffer.from("{\"a\":1}"),
    plugin_apps: { "a.rnp": Buffer.alloc(131072 * 2 + 9, 3), deep: { "x.txt": Buffer.from("x") } },
    "empty.bin": Buffer.alloc(0),
  };
  const image = makeImage(tree, { blockSize: 131072, blockCount: 24 });
  const lfs = new Lfs(imageDevice(image, 131072));
  assert.equal(lfs.superblock().blockCount, 24);
  const { files } = lfs.walk();
  assert.deepEqual(files.map((file) => file.path).sort(), ["empty.bin", "hifi.bin", "plugin_apps/", "plugin_apps/a.rnp", "plugin_apps/deep/", "plugin_apps/deep/x.txt", "smf.json"]);
  const byPath = Object.fromEntries(files.map((file) => [file.path, file]));
  assert.ok(lfs.read(byPath["hifi.bin"].entry).equals(tree["hifi.bin"]));
  assert.ok(lfs.read(byPath["plugin_apps/a.rnp"].entry).equals(tree.plugin_apps["a.rnp"]));
  assert.equal(byPath["plugin_apps/a.rnp"].extents.length, 3);
  assert.equal(lfs.read(byPath["plugin_apps/deep/x.txt"].entry).toString(), "x");
});

test("bytes that have not arrived are asked for, saying whether the rest of the block is wanted", () => {
  const entries = Object.fromEntries(Array.from({ length: 150 }, (_, index) => [`small-${index}.txt`, Buffer.alloc(40, index)]));
  const image = makeImage({ "big.bin": Buffer.alloc(400000, 5), ...entries }, { blockSize: 131072, blockCount: 12 });
  const have = new Set();
  const asked = [];
  const device = {
    blockSize: 131072,
    blockCount: 12,
    read(block, offset, length, whole) {
      const page = Math.floor(offset / 2048);
      if (!have.has(`${block}:${page}`)) throw new Missing(block, offset, length, whole);
      return image.subarray(block * 131072 + offset, block * 131072 + offset + length);
    },
  };
  // Walk, fetch what is missing, walk again: the way the backup does.
  let result;
  for (let round = 0; round < 100 && !result; round++) {
    try {
      result = new Lfs(device).walk();
    } catch (error) {
      assert.ok(error instanceof Missing);
      asked.push([error.block, error.whole]);
      const from = Math.floor(error.offset / 2048);
      const to = error.whole ? 64 : from + 1;
      for (let page = from; page < to; page++) have.add(`${error.block}:${page}`);
    }
  }
  assert.ok(result, "the walk finishes");
  assert.equal(result.files.find((file) => file.path === "big.bin").extents.length, 4);
  assert.ok(asked.some(([block, whole]) => whole && block === 0), "a directory longer than a page is wanted whole");
  // Only directory blocks are ever wanted whole; of the file, only the first page of each block after the first.
  assert.ok(asked.filter(([, whole]) => whole).every(([block]) => block < 2));
  const pointerPages = asked.filter(([block, whole]) => !whole && block >= 2).length;
  assert.equal(pointerPages, 3, "one page from each block that carries a pointer back");
  assert.ok(have.size < 64 + 16, "the file's data was never needed");
});

test("damage is reported, not followed", () => {
  const image = makeImage({ "a.bin": Buffer.alloc(300000, 1), d: { "b.bin": Buffer.alloc(10, 2) } }, { blockSize: 131072, blockCount: 12 });
  // A blank image has no filesystem.
  assert.throws(() => new Lfs(imageDevice(Buffer.alloc(131072 * 4, 0xff), 131072)).superblock(), Corrupt);
  // A directory whose block was wiped is noted and the rest is still listed.
  const wiped = Buffer.from(image);
  const dirBlock = new Lfs(imageDevice(image, 131072)).pair([0, 1]).entries.find((entry) => entry.name === "d").pair[0];
  wiped.fill(0xff, dirBlock * 131072, (dirBlock + 1) * 131072);
  const problems = [];
  const { files } = new Lfs(imageDevice(wiped, 131072)).walk({ problems });
  assert.deepEqual(files.map((file) => file.path), ["a.bin", "d/"]);
  assert.equal(problems.length, 1);
  assert.match(problems[0], /^d\//);
  assert.throws(() => new Lfs(imageDevice(wiped, 131072)).walk(), Corrupt);
  // One flipped bit in the root's commit makes the commit invalid.
  const flipped = Buffer.from(image);
  flipped[20] ^= 1;
  assert.throws(() => new Lfs(imageDevice(flipped, 131072)).superblock(), Corrupt);
  // A file whose pointer leads outside the filesystem.
  const stray = Buffer.from(image);
  const file = new Lfs(imageDevice(image, 131072)).pair([0, 1]).entries.find((entry) => entry.name === "a.bin");
  stray.writeUInt32LE(4000, file.head * 131072);
  const strayProblems = [];
  new Lfs(imageDevice(stray, 131072)).walk({ problems: strayProblems });
  assert.match(strayProblems[0], /^a\.bin: file block 4000/);
});
