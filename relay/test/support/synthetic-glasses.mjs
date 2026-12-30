// A made-up pair of glasses for tests: the contents of both flash chips, a stock package to
// compare with, and the four answers the firmware gives (io-local-storage/src/backup.rs). The same
// chips can be written out for the Rust stand-in (rnlink_stdio, IO_LOCAL_SIM_STORE), which answers
// with the firmware's own code.

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { makeImage } from "../../lfs.mjs";
import { NAND_PARTS } from "../../backup.mjs";

const PAGE = 2048, RAW = 2176, BLOCK_PAGES = 64, BLOCK = PAGE * BLOCK_PAGES;
const crc32 = (bytes, start = 0) => zlib.crc32(bytes, start) >>> 0;

/** Bytes that depend on where they are, so a misplaced piece is noticed. */
export function pattern(seed, size) {
  const out = Buffer.alloc(size);
  let state = (seed * 2654435761) >>> 0;
  for (let index = 0; index < size; index++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    out[index] = state >>> 24;
  }
  return out;
}

export function makeGlasses({ packageDir }) {
  const nor = Buffer.alloc(0x1000000, 0xff);
  const pages = new Map();
  const put = (page, data, status = 0) => {
    const raw = Buffer.alloc(RAW, 0xff);
    data.copy(raw, 0, 0, Math.min(data.length, PAGE));
    // The chip's own check bytes: written pages never have a blank spare area.
    pattern(page + 7, 64).copy(raw, PAGE + 64);
    pages.set(page, { status, raw });
  };

  // The stock package: two programs in the NOR, four files in the resources.
  const pack = {
    "nuttx_ap.bin": pattern(1, 150000), "nuttx_ota.bin": pattern(2, 40000),
    "hifi.bin": pattern(3, 300000), "smf.json": pattern(4, 2402), "nand_aa.bin": pattern(5, 140000), "nand_bb.rnp": pattern(6, 9000),
  };
  fs.mkdirSync(packageDir, { recursive: true });
  for (const [name, bytes] of Object.entries(pack)) fs.writeFileSync(path.join(packageDir, name), bytes);
  fs.writeFileSync(path.join(packageDir, "OtaFileInfo.json"), JSON.stringify([
    { Name: "nuttx_ap.bin", Size: 150000, BurnMode: 1, BurnPath: "" },
    { Name: "nuttx_ota.bin", Size: 40000, BurnMode: 1, BurnPath: "" },
    { Name: "hifi.bin", Size: 300000, BurnMode: 3, BurnPath: "/mnt/nand_resource/hifi.bin" },
    { Name: "smf.json", Size: 2402, BurnMode: 3, BurnPath: "/mnt/nand_resource/smf.json" },
    { Name: "nand_aa.bin", Size: 140000, BurnMode: 3, BurnPath: "/mnt/nand_resource/images.bin" },
    { Name: "nand_bb.rnp", Size: 9000, BurnMode: 3, BurnPath: "/mnt/nand_resource_backup/plugin_apps/game.rnp" },
  ]));

  // NOR: boot code, the stock programs where the package says, io-local after them, and the tail
  // that exists nowhere else.
  pattern(10, 30000).copy(nor, 0);
  pack["nuttx_ota.bin"].copy(nor, 0x0e0000);
  pack["nuttx_ap.bin"].copy(nor, 0x190000);
  pattern(11, 64).copy(nor, 0x180000);
  pattern(12, 70000).copy(nor, 0xa9c000);
  pattern(13, 5000).copy(nor, 0xd80000);
  pattern(14, 300).copy(nor, 0xfe0000);
  const factory = pattern(15, 0x600);
  factory.copy(nor, 0xffc000);
  factory.copy(nor, 0xffe000);

  // NAND block 0: the map. Font block 5 was replaced by the first spare block; an older record says otherwise.
  const tables = Object.fromEntries(NAND_PARTS.map((part) => [part.name, Array.from({ length: part.blocks }, (_, index) => part.first + index)]));
  const record = (seq) => {
    const out = Buffer.alloc(4096, 0);
    out.writeUInt32LE(0x4e414e44, 0);
    out.writeUInt32LE(2, 4);
    out.writeUInt32LE(seq, 8);
    for (const part of NAND_PARTS) tables[part.name].forEach((block, index) => out.writeUInt16LE(block, part.table + index * 2));
    return out;
  };
  const older = record(6);
  tables.font[5] = 1004;
  const newer = record(7);
  [older, newer].forEach((bytes, slot) => {
    put(slot * 2, bytes.subarray(0, PAGE));
    put(slot * 2 + 1, bytes.subarray(PAGE));
  });
  // The replaced block carries the factory's bad-block mark.
  const bad = Buffer.alloc(RAW, 0xff);
  bad[PAGE] = 0x00;
  pages.set((1 + 5) * BLOCK_PAGES, { status: 0, raw: bad });

  const trees = {
    font: { "font.ttf": pattern(20, 700000), "fallback.ttf": pattern(21, 5000), "version.txt": Buffer.from("1") },
    resource_a: { "hifi.bin": pack["hifi.bin"], "smf.json": pack["smf.json"], "images.bin": Buffer.concat([pack["nand_aa.bin"].subarray(0, 139000), pattern(22, 1000)]), "local.cfg": pattern(23, 6000) },
    resource_b: { "hifi.bin": pack["hifi.bin"], plugin_apps: { "game.rnp": pack["nand_bb.rnp"] } },
    ota: { "place_holder.txt": Buffer.from("1") },
    data: { recordings: { "one.opus": pattern(24, 400000), "two.opus": pattern(25, 9000) }, "todo.json": pattern(26, 300), log: { "a.log": pattern(27, 150000) } },
  };
  const logical = {};
  for (const part of NAND_PARTS) {
    const image = makeImage(trees[part.name], { blockSize: BLOCK, blockCount: part.blocks });
    logical[part.name] = image;
    for (let block = 0; block < part.blocks; block++) {
      for (let index = 0; index < BLOCK_PAGES; index++) {
        const data = image.subarray(block * BLOCK + index * PAGE, block * BLOCK + (index + 1) * PAGE);
        if (data.some((byte) => byte !== 0xff)) put(tables[part.name][block] * BLOCK_PAGES + index, data);
      }
    }
  }
  // A page whose only written bytes are in its middle: it looks blank until it is read whole.
  const middle = Buffer.alloc(PAGE, 0xff);
  middle.write("hidden", 1000);
  const hidden = Buffer.alloc(RAW, 0xff);
  middle.copy(hidden);
  const hiddenPage = tables.font[100] * BLOCK_PAGES + 9;
  pages.set(hiddenPage, { status: 0, raw: hidden });
  // One page of the font the chip had to correct, and one of stock's data it cannot read at all.
  const written = (name, skip) => [...pages.keys()].filter((page) => page >= tables[name][0] * BLOCK_PAGES && page < (tables[name][0] + 20) * BLOCK_PAGES).sort((a, b) => a - b)[skip];
  const corrected = written("font", 70);
  pages.get(corrected).status = 0x10;
  const unreadable = written("data", 40);
  pages.get(unreadable).status = 0xff;

  return { nor, pages, pack, tables, trees, logical, corrected, unreadable, hiddenPage, address: "020000000001", firmware: "io-local-test" };
}

/** What the firmware would answer: `[kind, json text, data]`. */
export function answer(glasses, kind, json) {
  const ask = JSON.parse(json);
  const none = Buffer.alloc(0);
  const say = (fields, data = none) => [kind, JSON.stringify(fields), data];
  const raw = (page) => glasses.pages.get(page) ?? { status: 0, raw: Buffer.alloc(RAW, 0xff) };
  const readable = (page) => raw(page).status !== 0xff;
  if (kind === 20) {
    if (ask.s === 0) return say({ ok: 1, s: 0, v: 1, fw: glasses.firmware, nor: "c86317", nor2: "c86317", layout: "dual", nand: "c881c8", mac: glasses.address, macFactory: 1 });
    if (ask.s === 3) throw new Error("a backup must never ask for the Bluetooth chip's flash");
    if (ask.s === 2) return say({ ok: 1, s: 2, norSize: 16777216, a0: 56, b0: 16, c0: 0, psFree: 3145728, font: 700000, up: 1000, bat: 80 });
    return say({ ok: 1, s: 1, map: 1, slot: 1, seq: 7, records: 2 });
  }
  if (kind === 21 && ask.d === 0) {
    const data = glasses.nor.subarray(ask.o, ask.o + ask.n);
    return say({ ok: 1, d: 0, o: ask.o, n: ask.n, c: crc32(data) }, Buffer.from(data));
  }
  if (kind === 21) {
    if (!readable(ask.p)) return say({ ok: 0, d: 1, p: ask.p, q: ask.q, err: "timeout" });
    const data = raw(ask.p).raw.subarray(ask.q * 544, ask.q * 544 + 544);
    return say({ ok: 1, d: 1, p: ask.p, q: ask.q, n: 544, c: crc32(data), s: raw(ask.p).status }, Buffer.from(data));
  }
  if (kind === 22 && ask.d === 1) {
    const count = Math.min(ask.n, ask.f ? 4 : 32);
    const data = Buffer.alloc(count);
    for (let index = 0; index < count; index++) {
      const page = raw(ask.p + index);
      if (!readable(ask.p + index)) { data[index] = 16; continue; }
      const looked = ask.f ? page.raw : Buffer.concat([page.raw.subarray(0, 32), page.raw.subarray(PAGE - 32)]);
      data[index] = (looked.every((byte) => byte === 0xff) ? 1 : 0) | (((page.status >> 4) & 3) << 1) | (page.raw[PAGE] !== 0xff ? 8 : 0) | (ask.f ? 32 : 0);
    }
    return say({ ok: 1, d: 1, p: ask.p, n: count, f: ask.f ? 1 : 0, c: crc32(data) }, data);
  }
  if (kind === 22) {
    const count = Math.min(ask.n, 16);
    const data = Buffer.alloc(count);
    for (let index = 0; index < count; index++) data[index] = glasses.nor.subarray(ask.o + index * 4096, ask.o + (index + 1) * 4096).every((byte) => byte === 0xff) ? 1 : 0;
    return say({ ok: 1, d: 0, o: ask.o, n: count, c: crc32(data) }, data);
  }
  if (kind === 23 && ask.d === 0) return say({ ok: 1, d: 0, o: ask.o, n: ask.n, c: crc32(glasses.nor.subarray(ask.o, ask.o + ask.n), ask.c), e: 0 });
  if (kind === 23) {
    let sum = ask.c, worst = 0;
    for (let at = ask.o; at < ask.o + ask.n; ) {
      const page = Math.floor(at / PAGE), col = at % PAGE;
      const take = Math.min(PAGE - col, ask.o + ask.n - at);
      if (!readable(page)) return say({ ok: 0, err: "timeout" });
      sum = crc32(raw(page).raw.subarray(col, col + take), sum);
      worst = Math.max(worst, (raw(page).status >> 4) & 3);
      at += take;
    }
    return say({ ok: 1, d: 1, o: ask.o, n: ask.n, c: sum, e: worst });
  }
  return say({ ok: 0, err: "unsupported" });
}

/** Answers packed the way the phone posts them. */
export function pack(answers) {
  return Buffer.concat(answers.flatMap(([kind, json, data]) => {
    const head = Buffer.alloc(5);
    const text = Buffer.from(json);
    head[0] = kind;
    head.writeUInt16LE(text.length, 1);
    head.writeUInt16LE(data.length, 3);
    return [head, text, data];
  }));
}

/** The chips as the Rust stand-in reads them (IO_LOCAL_SIM_STORE): only what is not blank. */
export function writeSimStore(glasses, dir) {
  fs.mkdirSync(dir, { recursive: true });
  const parts = [];
  for (let offset = 0; offset < glasses.nor.length; offset += 4096) {
    const piece = glasses.nor.subarray(offset, offset + 4096);
    if (piece.every((byte) => byte === 0xff)) continue;
    const head = Buffer.alloc(8);
    head.writeUInt32LE(offset, 0);
    head.writeUInt32LE(piece.length, 4);
    parts.push(head, piece);
  }
  fs.writeFileSync(path.join(dir, "nor.parts"), Buffer.concat(parts));
  const records = [];
  for (const [page, { status, raw }] of glasses.pages) {
    const head = Buffer.alloc(5);
    head.writeUInt32LE(page, 0);
    head[4] = status;
    records.push(head, raw);
  }
  fs.writeFileSync(path.join(dir, "nand.pages"), Buffer.concat(records));
}
