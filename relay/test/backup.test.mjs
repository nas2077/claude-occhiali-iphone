import assert from "node:assert/strict";
import { test } from "node:test";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { backupDesk } from "../backup.mjs";
import { verify } from "../tools/verify-backup.mjs";
import { answer, makeGlasses, pack } from "./support/synthetic-glasses.mjs";

const scratch = () => fs.mkdtempSync(path.join(os.tmpdir(), "glasses-backup-test-"));
const sha256 = (bytes) => crypto.createHash("sha256").update(bytes).digest("hex");

/** Carries questions and answers between a desk and made-up glasses, as the phone does. */
function carry(desk, glasses, { rounds = 100000, spoil = null, stopAt = null } = {}) {
  let reply = desk.next({});
  const seen = { asked: 0, refused: 0, phases: [], reply };
  for (let round = 0; round < rounds && !reply.done; round++) {
    if (stopAt && stopAt(reply, seen)) break;
    const answers = reply.requests.map(({ k, j }) => answer(glasses, k, j));
    seen.asked += answers.length;
    if (spoil) spoil(reply.requests, answers);
    if (seen.phases.at(-1) !== reply.phase) seen.phases.push(reply.phase);
    reply = desk.next({ id: reply.id, body: pack(answers) });
    seen.refused += reply.refused;
    seen.reply = reply;
  }
  return seen;
}

function setup() {
  const dir = scratch();
  const glasses = makeGlasses({ packageDir: path.join(dir, "package") });
  const make = () => backupDesk({ dataDir: path.join(dir, "data"), packageDir: path.join(dir, "package") });
  return { dir, glasses, make, folder: path.join(dir, "data/backup/020000000001") };
}

test("a whole backup: everything that matters is copied, the rest is checked or listed, and it verifies", () => {
  const { glasses, make, folder } = setup();
  const desk = make();
  const seen = carry(desk, glasses);
  desk.close();
  assert.equal(seen.reply.done, true);
  assert.equal(seen.reply.complete, true);
  assert.equal(seen.reply.folder, folder);
  assert.deepEqual(seen.phases, ["report", "nor-first", "block-map", "nor-scan", "nand-scan", "font", "nor-package", "nor", "resource_a", "resource_b", "ota", "data", "confirm"]);

  // Private: the folder and every file in it.
  assert.equal(fs.statSync(folder).mode & 0o777, 0o700);
  for (const name of fs.readdirSync(folder)) assert.equal(fs.statSync(path.join(folder, name)).mode & 0o777, 0o600, name);

  // The NOR image is the chip, byte for byte.
  assert.ok(fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor));
  const manifest = JSON.parse(fs.readFileSync(path.join(folder, "manifest.json"), "utf8"));
  assert.equal(manifest.complete, true);
  assert.equal(manifest.glasses.address, "020000000001");
  assert.equal(manifest.chips.nand.protection, 56);
  assert.deepEqual(manifest.glasses.firmware, ["io-local-test"]);
  assert.equal(manifest.chips.nand.id, "c881c8");
  const region = Object.fromEntries(manifest.nor.regions.map((item) => [item.name, item]));
  assert.equal(region.factory.sha256, sha256(glasses.nor.subarray(0xff8000, 0x1000000)));
  assert.equal(region.factory.onlyOnThisUnit, true);
  assert.equal(region.factory.bytesFromPackage, 0);
  // The stock programs were not carried: the glasses summed them and the package supplied them.
  assert.ok(region.ap.bytesFromPackage >= 149000 && region.ota.bytesFromPackage >= 39000, JSON.stringify([region.ap, region.ota]));
  assert.ok(region.ap.bytesRead >= 70000, "io-local, which is in no package, was read");

  // The block map, with the replaced block and its mark.
  assert.deepEqual(manifest.nand.blockMap.replaced, [{ partition: "font", logical: 5, from: 6, to: 1004 }]);
  assert.equal(manifest.nand.blockMap.sequence, 7);
  assert.deepEqual(manifest.nand.markedBad, [6]);
  assert.deepEqual(manifest.nand.pagesCorrected, [glasses.corrected]);
  assert.deepEqual(manifest.nand.pagesUnreadable, [glasses.unreadable]);
  assert.equal(manifest.nand.blocks.length, 1024);
  assert.equal(manifest.nand.blocks[6], "B");
  assert.equal(manifest.nand.blocks[Math.floor(glasses.unreadable / 64)], "U");

  // The font partition: every written page copied, data and spare; the page that only looked blank too.
  const nand = fs.readFileSync(path.join(folder, "nand.bin"));
  const spare = fs.readFileSync(path.join(folder, "nand.spare.bin"));
  const fontBlocks = new Set(glasses.tables.font);
  let fontPages = 0;
  for (const [page, { raw }] of glasses.pages) {
    if (!fontBlocks.has(Math.floor(page / 64)) && page >= 64) continue;
    fontPages++;
    assert.ok(nand.subarray(page * 2048, (page + 1) * 2048).equals(raw.subarray(0, 2048)), `data of page ${page}`);
    assert.ok(spare.subarray(page * 128, (page + 1) * 128).equals(raw.subarray(2048)), `spare of page ${page}`);
  }
  assert.ok(fontPages > 340);
  assert.ok(nand.subarray(glasses.hiddenPage * 2048 + 1000, glasses.hiddenPage * 2048 + 1006).equals(Buffer.from("hidden")));
  const parts = Object.fromEntries(manifest.nand.partitions.map((item) => [item.name, item]));
  assert.equal(parts.font.pages.notCopied, 0);
  assert.equal(parts.font.filesystem.files.find((file) => file.path === "font.ttf").sha256, sha256(glasses.trees.font["font.ttf"]));

  // Resources: files the package has were summed, not carried; the changed one and the unknown one were copied.
  const files = Object.fromEntries(parts.resource_a.filesystem.files.map((file) => [file.path, file]));
  assert.equal(files["hifi.bin"].sameAsPackage, true);
  assert.equal(files["smf.json"].sameAsPackage, true);
  assert.equal(files["images.bin"].sameAsPackage, false);
  assert.equal(files["images.bin"].sha256, sha256(glasses.trees.resource_a["images.bin"]));
  assert.equal(files["local.cfg"].inPackage, false);
  assert.equal(files["local.cfg"].sha256, sha256(glasses.trees.resource_a["local.cfg"]));
  assert.ok(parts.resource_a.pages.fromPackage > 140, JSON.stringify(parts.resource_a.pages));
  assert.equal(parts.resource_b.filesystem.files.find((file) => file.path === "plugin_apps/game.rnp").sameAsPackage, true);

  // Stock's own data: named and measured, not copied.
  assert.equal(parts.data.policy, "list");
  assert.deepEqual(parts.data.filesystem.files.map((file) => file.path), ["recordings/", "recordings/one.opus", "recordings/two.opus", "todo.json", "log/", "log/a.log"]);
  assert.equal(parts.data.filesystem.blocksUsed, 14);
  assert.ok(parts.data.pages.copied < 20, JSON.stringify(parts.data.pages));
  assert.deepEqual(parts.ota.filesystem.files.map((file) => file.path), ["place_holder.txt"]);

  // Far fewer questions than carrying it all would take, and none of them unanswered.
  assert.ok(seen.asked < 9000, `${seen.asked} questions`);
  assert.equal(seen.refused, 0);

  // The check on the desktop agrees, and says what the chip would not read.
  const checked = verify(folder, { packageDir: path.join(path.dirname(path.dirname(path.dirname(folder))), "package") });
  assert.deepEqual(checked.failures, [`1 pages would not read: ${glasses.unreadable}`]);
  assert.ok(checked.lines.some((line) => /^ok {4}factory .*only on this unit/.test(line)));
  assert.ok(!checked.lines.join("\n").includes("hidden"), "contents are never printed");

  // A changed image is caught.
  const fd = fs.openSync(path.join(folder, "nor.bin"), "r+");
  fs.writeSync(fd, Buffer.from([0x55]), 0, 1, 0xffc010);
  fs.closeSync(fd);
  const tampered = verify(folder, { packageDir: path.join(path.dirname(path.dirname(path.dirname(folder))), "package") });
  assert.ok(tampered.failures.includes("nor.bin is not what the manifest recorded"));
  assert.ok(tampered.failures.includes("NOR factory: hash differs from the manifest"));
});

test("a backup cut off in the middle, and a relay restarted, carries on from what is on disk", () => {
  const { glasses, make, folder } = setup();
  const whole = setup();
  const reference = carry(whole.make(), whole.glasses);

  let desk = make();
  let fontRounds = 0;
  const first = carry(desk, glasses, { stopAt: (reply) => reply.phase === "font" && ++fontRounds > 20 });
  assert.equal(first.reply.done, false);
  // The link drops with answers in the air, and the relay is restarted.
  desk.close();
  desk = make();
  const second = carry(desk, glasses, { stopAt: (reply) => reply.phase === "resource_a" });
  // And again without a restart: the phone comes back and starts its run over.
  const third = carry(desk, glasses);
  desk.close();
  assert.equal(third.reply.complete, true);
  assert.ok(fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor));
  for (const name of ["nor.bin", "nand.bin", "nand.spare.bin", "nand.have.bin", "nand.ecc.bin"]) {
    assert.equal(sha256(fs.readFileSync(path.join(folder, name))), sha256(fs.readFileSync(path.join(whole.folder, name))), name);
  }
  // Nothing already on disk was fetched twice: three runs cost one batch more than one run, plus the final check done once.
  const asked = first.asked + second.asked + third.asked;
  assert.ok(asked <= reference.asked + 3 * 32 + 6, `${asked} against ${reference.asked}`);
});

test("a piece damaged on the way is refused, left out of the image and asked for again", () => {
  const { glasses, make, folder } = setup();
  const desk = make();
  let spoiled = null;
  const again = [];
  const seen = carry(desk, glasses, {
    spoil(requests, answers) {
      requests.forEach(({ k, j }, index) => {
        const ask = JSON.parse(j);
        if (k !== 21 || ask.d !== 0 || ask.o !== 0xffc000) return;
        again.push(j);
        if (spoiled) return;
        spoiled = j;
        answers[index][2][5] ^= 0x40;
      });
    },
    stopAt: (reply) => {
      if (spoiled && again.length === 1 && reply.phase !== "report") {
        // After the damaged piece was posted, the image still has nothing there.
        const image = fs.readFileSync(path.join(folder, "nor.bin"));
        if (reply.refused) assert.ok(image.subarray(0xffc000, 0xffc200).every((byte) => byte === 0xff));
      }
      return false;
    },
  });
  desk.close();
  assert.equal(seen.refused, 1);
  assert.equal(again.length, 2, "the piece was asked for a second time");
  assert.equal(seen.reply.complete, true);
  assert.ok(fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor));
});

test("what changes on the glasses while they are read is read again; a second backup starts afresh", () => {
  const { glasses, make, folder } = setup();
  const desk = make();
  // io-local writes its settings in the middle of the copy.
  let wrote = false;
  const seen = carry(desk, glasses, {
    stopAt: (reply) => {
      if (!wrote && reply.phase === "resource_a") {
        wrote = true;
        glasses.nor.write("changed", 0xa9c100);
      }
      return false;
    },
  });
  assert.equal(seen.reply.complete, true);
  assert.equal(seen.phases.filter((phase) => phase === "confirm").length, 2, "checked, read again, checked again");
  assert.ok(fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor));

  // Tapped again later: the finished one is kept under its date and a new one is made.
  glasses.firmware = "io-local-next";
  const next = carry(desk, glasses);
  desk.close();
  assert.equal(next.reply.complete, true);
  const kept = fs.readdirSync(path.dirname(folder)).sort();
  assert.equal(kept.length, 2);
  assert.match(kept[1], /^020000000001\.\d{8}T\d{6}$/);
  assert.deepEqual(JSON.parse(fs.readFileSync(path.join(folder, "manifest.json"), "utf8")).glasses.firmware, ["io-local-next"]);
});

test("with the options file, stock's own data is copied too", () => {
  const { dir, glasses, make, folder } = setup();
  fs.mkdirSync(path.join(dir, "data/backup"), { recursive: true });
  fs.writeFileSync(path.join(dir, "data/backup/options.json"), JSON.stringify({ copyData: true }));
  const desk = make();
  const seen = carry(desk, glasses);
  desk.close();
  assert.equal(seen.reply.done, true);
  const manifest = JSON.parse(fs.readFileSync(path.join(folder, "manifest.json"), "utf8"));
  const data = manifest.nand.partitions.find((item) => item.name === "data");
  assert.equal(data.policy, "copy");
  assert.equal(data.pages.unreadable, 1);
  assert.equal(data.pages.notCopied, 0);
  // Every file but the one with the unreadable page hashes as it was written.
  const files = Object.fromEntries(data.filesystem.files.map((file) => [file.path, file]));
  assert.equal(files["log/a.log"].sha256, sha256(glasses.trees.data.log["a.log"]));
  assert.equal(files["recordings/two.opus"].sha256, sha256(glasses.trees.data.recordings["two.opus"]));
});
