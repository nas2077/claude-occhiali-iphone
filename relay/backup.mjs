// A read-only backup of the glasses' two flash chips, kept on this desktop.
//
// The glasses answer four small questions (io-local-storage/src/backup.rs): what they are, the
// bytes at a place, whether a stretch is blank, and the checksum of a stretch. Everything else
// is decided here. The phone only carries: it posts the glasses' answers to `next` and is told
// what to ask. What has arrived is on disk, so a dropped link, a closed app or a restarted relay
// all continue from where they were.
//
// The copy holds the glasses' Bluetooth address, radio calibration, licence and pairing keys.
// Every file is written 0600 in a 0700 folder; nothing here logs or returns their contents.

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { Corrupt, Lfs, Missing } from "./lfs.mjs";

export const KIND = { report: 20, read: 21, scan: 22, crc: 23 };
const PAGE = 2048, SPARE = 128, QUARTER = 544, PAGES = 65536, BLOCK_PAGES = 64, BLOCKS = 1024, BLOCK = PAGE * BLOCK_PAGES;
const NOR_SIZE = 0x1000000, UNIT = 512, NOR_UNITS = NOR_SIZE / UNIT, NOR_BLANK_UNIT = 4096, NOR_CRC = 16384, NAND_CRC = 4096;
const FLAG = { blank: 1, marked: 8, unread: 16, whole: 32 };
// nand.have: one byte a page. The low four bits are the quarters of the raw page that were read.
const HAVE_ALL = 0x0f, HAVE_PACKAGE = 0x10, HAVE_BLANK = 0x20;
// nor.have: one byte for every 512 bytes.
const NOR_READ = 1, NOR_BLANK = 2, NOR_PACKAGE = 3;
const ECC_UNKNOWN = 0xff, ECC_UNREADABLE = 0xfe, ECC_FAILED = 2;
const TRIES = 3;

/** The NOR chip's partitions (stock 1.0.8.x layout). `unit`: nothing else can stand in for it. */
export const NOR_REGIONS = [
  { name: "bootloader", start: 0x000000, end: 0x040000, what: "first-stage boot code" },
  { name: "ota_b", start: 0x040000, end: 0x0e0000, what: "second copy of the updater" },
  { name: "ota", start: 0x0e0000, end: 0x180000, what: "the updater that starts the system" },
  { name: "ota_info", start: 0x180000, end: 0x188000, what: "which image to start", unit: true },
  { name: "ota_flag", start: 0x188000, end: 0x190000, what: "update in progress flags", unit: true },
  { name: "ap", start: 0x190000, end: 0xd50000, what: "stock system, io-local and its apps" },
  { name: "rn_log", start: 0xd50000, end: 0xd80000, what: "stock's log" },
  { name: "data", start: 0xd80000, end: 0xde0000, what: "stock's settings and Bluetooth bonds", unit: true },
  { name: "apc1", start: 0xde0000, end: 0xfe0000, what: "second processor's program" },
  { name: "misc", start: 0xfe0000, end: 0xff8000, what: "stock's small settings", unit: true },
  { name: "factory", start: 0xff8000, end: 0x1000000, what: "Bluetooth address, radio calibration, licence", unit: true },
];
// What is read first, in order: what exists nowhere else, then what the glasses start from.
const NOR_FIRST = [
  ["factory"], ["misc"], ["data"], ["ota_info"], ["ota_flag"],
  [null, 0xa9a000, 0xa9c000], [null, 0xbfa000, 0xbfe000],
  [null, 0x040000, 0x041000], [null, 0x0e0000, 0x0e1000], [null, 0x190000, 0x191000], [null, 0xde0000, 0xde1000],
  ["bootloader"],
].map(([name, start, end]) => (name ? NOR_REGIONS.find((region) => region.name === name) : { start, end }));

/** The NAND chip's partitions: where each starts when no block has been replaced, and its table in the map. */
export const NAND_PARTS = [
  { name: "font", first: 1, blocks: 160, table: 0x128, what: "the font the glasses draw with" },
  { name: "resource_a", first: 161, blocks: 80, table: 0x268, what: "stock's sounds, pictures and programs" },
  { name: "ota", first: 241, blocks: 144, table: 0x308, what: "where stock unpacks an update" },
  { name: "resource_b", first: 385, blocks: 80, table: 0x428, what: "second set of stock's resources" },
  { name: "data", first: 465, blocks: 539, table: 0x4c8, what: "stock's recordings, logs and lists" },
];
const SPARE_POOL = { first: 1004, blocks: 20 };
const PACKAGE_NOR = ["nuttx_ap.bin", "nuttx_ota.bin", "nuttx_apc1.bin", "nuttx_bth.bin"];
const DEFAULT_OPTIONS = { copyResources: false, copyOta: false, copyData: false };

const crc32 = (bytes, start = 0) => zlib.crc32(bytes, start) >>> 0;
const sha256 = (bytes) => crypto.createHash("sha256").update(bytes).digest("hex");
const eccClass = (status) => (status >> 4) & 3;
// Clean, corrected, corrected at the limit, failed: which of two is worse.
const ECC_RANK = [0, 1, 3, 2];
const worse = (a, b) => (a === ECC_UNKNOWN ? b : ECC_RANK[b] > ECC_RANK[a] ? b : a);

/** The winning record of block 0's map and what it says, from the copy of that block. */
export function parseBlockMap(readPage) {
  let best = null;
  let records = 0;
  for (let slot = 0; slot < 32; slot++) {
    const head = readPage(slot * 2);
    if (!head || head.readUInt32LE(0) !== 0x4e414e44 || head.readUInt32LE(4) !== 2) continue;
    records++;
    const seq = head.readUInt32LE(8);
    if (!best || seq > best.seq) best = { slot, seq };
  }
  const tables = {};
  const remaps = [];
  const problems = [];
  let record = null;
  if (best) {
    const second = readPage(best.slot * 2 + 1);
    if (second) record = Buffer.concat([readPage(best.slot * 2), second]);
    else problems.push("the second page of the block map's record was not read");
  } else problems.push("no valid record in the block map: partitions taken to be where they start");
  for (const part of NAND_PARTS) {
    let table = Array.from({ length: part.blocks }, (_, index) => part.first + index);
    if (record) {
      const read = table.map((_, index) => record.readUInt16LE(part.table + index * 2));
      if (read.every((block) => block < BLOCKS)) table = read;
      else problems.push(`the block map's table for ${part.name} names a block that does not exist: not used`);
    }
    table.forEach((block, index) => {
      if (block !== part.first + index) remaps.push({ partition: part.name, logical: index, from: part.first + index, to: block });
    });
    tables[part.name] = table;
  }
  return { slot: best?.slot ?? null, seq: best?.seq ?? null, records, tables, remaps, problems };
}

function packageFiles(packageDir) {
  const out = { nor: [], byPath: new Map(), dir: packageDir, found: false };
  if (!packageDir) return out;
  let rows;
  try {
    rows = JSON.parse(fs.readFileSync(path.join(packageDir, "OtaFileInfo.json"), "utf8"));
  } catch {
    return out;
  }
  out.found = true;
  const cache = new Map();
  const bytes = (name) => {
    if (!cache.has(name)) cache.set(name, fs.readFileSync(path.join(packageDir, path.basename(name))));
    return cache.get(name);
  };
  for (const row of rows) {
    const name = String(row.Name || "");
    if (!fs.existsSync(path.join(packageDir, path.basename(name)))) continue;
    const entry = { name, size: Number(row.Size), bytes: () => bytes(name) };
    if (PACKAGE_NOR.includes(name)) out.nor.push(entry);
    const match = /^\/mnt\/nand_[a-z_]+\/(.+)$/.exec(String(row.BurnPath || ""));
    if (match) out.byPath.set(match[1], entry);
  }
  return out;
}

/** One backup folder: the images, what has arrived, and what to ask for next. */
export class Backup {
  constructor(dir, { packageDir = null, options = {}, now = () => Date.now(), readOnly = false } = {}) {
    this.dir = dir;
    this.now = now;
    this.readOnly = readOnly;
    this.options = { ...DEFAULT_OPTIONS, ...options };
    this.pack = packageFiles(packageDir);
    if (!readOnly) fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
    const open = (name, size, fill) => {
      const file = path.join(dir, name);
      const fresh = !fs.existsSync(file);
      if (fresh && readOnly) throw new Error(`${name} is missing from the backup`);
      const fd = fs.openSync(file, readOnly ? "r" : fresh ? "w+" : "r+", 0o600);
      if (fresh) {
        if (fill === undefined) fs.ftruncateSync(fd, size);
        else fs.writeSync(fd, Buffer.alloc(size, fill), 0, size, 0);
      } else if (!readOnly) fs.fchmodSync(fd, 0o600);
      return fd;
    };
    const map = (name, size, fill) => {
      const file = path.join(dir, name);
      if (fs.existsSync(file)) {
        const bytes = fs.readFileSync(file);
        if (bytes.length === size) return bytes;
        if (readOnly) throw new Error(`${name} is the wrong size`);
      } else if (readOnly) throw new Error(`${name} is missing from the backup`);
      return Buffer.alloc(size, fill);
    };
    // A NOR byte never read is 0xFF in the image, as an erased one is; nor.have tells them apart.
    this.nor = open("nor.bin", NOR_SIZE, 0xff);
    // Holes in the NAND images are pages not copied; nand.have and nand.flags say which and why.
    this.nand = open("nand.bin", PAGES * PAGE);
    this.spare = open("nand.spare.bin", PAGES * SPARE);
    this.norHave = map("nor.have.bin", NOR_UNITS, 0);
    this.norBlank = map("nor.blank.bin", NOR_SIZE / NOR_BLANK_UNIT, 0xff);
    this.have = map("nand.have.bin", PAGES, 0);
    this.flags = map("nand.flags.bin", PAGES, 0xff);
    this.ecc = map("nand.ecc.bin", PAGES, ECC_UNKNOWN);
    this.state = { version: 1, startedAt: new Date(now()).toISOString(), firmware: [], report: null, mapReport: null, health: null, complete: false, unstable: [], notes: [], throughput: {} };
    try {
      Object.assign(this.state, JSON.parse(fs.readFileSync(path.join(dir, "state.json"), "utf8")));
    } catch {}
    this.dirty = false;
    this.tries = new Map();
    this.expect = new Map();
    this.confirmed = new Set();
    this.nandCopy = new Set();
    this.settled = new Set();
    this.refused = 0;
    this.blockMap = null;
    this.rate = null;
    this.lastAt = null;
  }

  close() {
    this.flush();
    for (const fd of [this.nor, this.nand, this.spare]) fs.closeSync(fd);
  }

  flush() {
    if (this.readOnly || !this.dirty) return;
    // The images are written before these, so a crash loses only the note that a piece arrived.
    for (const [name, bytes] of [["nor.have.bin", this.norHave], ["nor.blank.bin", this.norBlank], ["nand.have.bin", this.have], ["nand.flags.bin", this.flags], ["nand.ecc.bin", this.ecc]]) {
      fs.writeFileSync(path.join(this.dir, name), bytes, { mode: 0o600 });
    }
    fs.writeFileSync(path.join(this.dir, "state.json"), JSON.stringify(this.state), { mode: 0o600 });
    this.dirty = false;
  }

  // ---- what arrived -------------------------------------------------------------------------

  norBytes(offset, length) {
    const out = Buffer.alloc(length);
    fs.readSync(this.nor, out, 0, length, offset);
    return out;
  }

  /** The data bytes of a page as the image has them; a blank page reads as erased flash does. */
  pageData(page) {
    if (!(this.have[page] & (HAVE_ALL | HAVE_PACKAGE)) && this.pageBlank(page)) return Buffer.alloc(PAGE, 0xff);
    const out = Buffer.alloc(PAGE);
    fs.readSync(this.nand, out, 0, PAGE, page * PAGE);
    return out;
  }

  pageBlank(page) {
    return Boolean(this.have[page] & HAVE_BLANK) || (this.flags[page] !== 0xff && Boolean(this.flags[page] & FLAG.blank));
  }

  pageCopied(page) {
    return (this.have[page] & HAVE_ALL) === HAVE_ALL;
  }

  pageUnreadable(page) {
    return this.ecc[page] === ECC_UNREADABLE;
  }

  /** Takes one answer from the glasses. Returns false if it was refused. */
  ingest(kind, meta, data) {
    if (!meta || typeof meta !== "object") return false;
    this.dirty = true;
    if (kind === KIND.report) {
      if (meta.ok !== 1) return false;
      if (meta.s === 0) {
        this.state.report = { ...meta, at: new Date(this.now()).toISOString() };
        if (meta.fw && !this.state.firmware.includes(meta.fw)) this.state.firmware.push(meta.fw);
      } else if (meta.s === 1) this.state.mapReport = meta;
      else if (meta.s === 2) this.state.health = meta;
      else if (meta.s === 3) this.state.bth = meta;
      return true;
    }
    if (meta.ok !== 1) {
      // Only a read says which page it could not read; anything else is asked again and counted.
      if (kind === KIND.read && meta.d === 1 && Number.isInteger(meta.p) && meta.p >= 0 && meta.p < PAGES) {
        const count = (this.tries.get(`r${meta.p}`) || 0) + 1;
        this.tries.set(`r${meta.p}`, count);
        if (count >= TRIES) this.ecc[meta.p] = ECC_UNREADABLE;
      }
      return true;
    }
    if (kind !== KIND.crc && crc32(data) !== meta.c) {
      this.refused++;
      return false;
    }
    if (kind === KIND.read && meta.d === 0) return this.#norRead(meta, data);
    if (kind === KIND.read && meta.d === 1) return this.#nandRead(meta, data);
    if (kind === KIND.scan && meta.d === 0) return this.#norScan(meta, data);
    if (kind === KIND.scan && meta.d === 1) return this.#nandScan(meta, data);
    if (kind === KIND.crc) return this.#crc(meta);
    return false;
  }

  #norRead({ o, n }, data) {
    if (!Number.isInteger(o) || o % UNIT || n !== UNIT || data.length !== UNIT || o + n > NOR_SIZE) return false;
    fs.writeSync(this.nor, data, 0, UNIT, o);
    this.norHave[o / UNIT] = NOR_READ;
    return true;
  }

  #norScan({ o, n }, data) {
    if (!Number.isInteger(o) || o % NOR_BLANK_UNIT || data.length !== n || o + n * NOR_BLANK_UNIT > NOR_SIZE) return false;
    for (let index = 0; index < n; index++) {
      const unit = o / NOR_BLANK_UNIT + index;
      this.norBlank[unit] = data[index] ? 1 : 0;
      if (!data[index]) continue;
      fs.writeSync(this.nor, Buffer.alloc(NOR_BLANK_UNIT, 0xff), 0, NOR_BLANK_UNIT, unit * NOR_BLANK_UNIT);
      this.norHave.fill(NOR_BLANK, unit * 8, unit * 8 + 8);
    }
    return true;
  }

  #nandRead({ p, q, s }, data) {
    if (!Number.isInteger(p) || p < 0 || p >= PAGES || !(q >= 0 && q < 4) || data.length !== QUARTER) return false;
    const start = q * QUARTER;
    const dataLength = Math.max(0, Math.min(PAGE - start, QUARTER));
    if (dataLength) fs.writeSync(this.nand, data, 0, dataLength, p * PAGE + start);
    if (dataLength < QUARTER) fs.writeSync(this.spare, data, dataLength, QUARTER - dataLength, p * SPARE);
    this.have[p] |= 1 << q;
    this.ecc[p] = worse(this.ecc[p], eccClass(s));
    return true;
  }

  #nandScan({ p, n, f }, data) {
    if (!Number.isInteger(p) || p < 0 || data.length !== n || p + n > PAGES) return false;
    for (let index = 0; index < n; index++) {
      const page = p + index;
      const flag = data[index];
      if (flag & FLAG.unread) {
        // A page that cannot be looked at is kept for a read to try; three failures settle it.
        if (this.flags[page] === 0xff) this.flags[page] = flag;
        continue;
      }
      this.ecc[page] = worse(this.ecc[page], (flag >> 1) & 3);
      if (f) {
        if (flag & FLAG.blank) this.have[page] |= HAVE_BLANK;
        // Sampled, it looked blank; read whole, it is not. It is copied like any written page.
        this.flags[page] = flag;
      } else if (this.flags[page] === 0xff || this.flags[page] & FLAG.unread) this.flags[page] = flag;
    }
    return true;
  }

  #crc({ d, o, n, c, e }) {
    const key = `${d}:${o}:${n}`;
    const expected = this.expect.get(key);
    if (!expected) return true;
    this.expect.delete(key);
    const same = c === expected.crc;
    if (d === 1) {
      const first = Math.floor(o / PAGE), last = Math.floor((o + n - 1) / PAGE);
      for (let page = first; page <= last; page++) this.ecc[page] = worse(this.ecc[page], e & 3);
      if (expected.confirm) {
        const count = (this.tries.get(`c${key}`) || 0) + (same ? 0 : 1);
        this.tries.set(`c${key}`, count);
        if (same || count >= TRIES) this.confirmed.add(key);
        if (!same && count >= TRIES) this.#note(`block map pages ${first}-${last} read differently each time`);
        if (!same && count < TRIES) {
          for (let page = first; page <= last; page++) this.have[page] = 0;
          this.blockMap = null;
          this.settled.clear();
        }
      } else if (same && (e & 3) !== ECC_FAILED) {
        fs.writeSync(this.nand, expected.bytes(), 0, n, o);
        for (let page = first; page <= last; page++) this.have[page] |= HAVE_PACKAGE;
      } else for (let page = first; page <= last; page++) this.nandCopy.add(page);
      return true;
    }
    if (expected.confirm) {
      if (same) {
        this.confirmed.add(key);
        return true;
      }
      // The chip no longer holds what was copied: io-local or an update wrote here meanwhile.
      const count = (this.tries.get(`c${key}`) || 0) + 1;
      this.tries.set(`c${key}`, count);
      if (count >= TRIES) {
        this.confirmed.add(key);
        if (!this.state.unstable.includes(o)) this.state.unstable.push(o);
      } else {
        this.norHave.fill(0, o / UNIT, (o + n) / UNIT);
        this.norBlank.fill(0xff, o / NOR_BLANK_UNIT, (o + n) / NOR_BLANK_UNIT);
        this.settled.clear();
      }
      return true;
    }
    if (same) {
      fs.writeSync(this.nor, expected.bytes(), 0, n, o);
      this.norHave.fill(NOR_PACKAGE, o / UNIT, (o + n) / UNIT);
    } else this.tries.set(`k${key}`, TRIES);
    return true;
  }

  // ---- what to ask for ----------------------------------------------------------------------

  #ask(kind, fields) {
    return { k: kind, j: JSON.stringify(fields) };
  }

  /** Blank-scans and reads for stretches of the NOR. Returns how many requests are still owed. */
  #norCopy(ranges, out, limit, { reads = true } = {}) {
    let owed = 0;
    const push = (kind, fields) => {
      owed++;
      if (out.length < limit) out.push(this.#ask(kind, fields));
    };
    for (const { start, end } of ranges) {
      for (let unit = start / NOR_BLANK_UNIT; unit < end / NOR_BLANK_UNIT; ) {
        if (this.norBlank[unit] !== 0xff || this.#norUnitHad(unit)) { unit++; continue; }
        let run = 1;
        while (run < 16 && unit + run < end / NOR_BLANK_UNIT && this.norBlank[unit + run] === 0xff && !this.#norUnitHad(unit + run)) run++;
        push(KIND.scan, { d: 0, o: unit * NOR_BLANK_UNIT, n: run });
        // Until it is known which of these are blank, each is counted as needing to be read.
        if (reads) owed += run * 8;
        unit += run;
      }
      if (!reads) continue;
      for (let unit = start / UNIT; unit < end / UNIT; unit++) {
        if (this.norHave[unit] || this.norBlank[Math.floor(unit / 8)] === 0xff) continue;
        push(KIND.read, { d: 0, o: unit * UNIT, n: UNIT });
      }
    }
    return owed;
  }

  #norUnitHad(unit4k) {
    for (let unit = unit4k * 8; unit < unit4k * 8 + 8; unit++) if (!this.norHave[unit]) return false;
    return true;
  }

  /** Where in the NOR a file of the stock package sits, known once the start of each partition is read. */
  #norKnown() {
    const found = [];
    for (const file of this.pack.nor) {
      for (const at of [0x040000, 0x0e0000, 0x190000, 0xde0000]) {
        if (this.norHave[at / UNIT] !== NOR_READ && this.norHave[at / UNIT] !== NOR_PACKAGE) continue;
        const region = NOR_REGIONS.find((item) => item.start === at);
        if (file.size > region.end - at || file.size < UNIT) continue;
        if (this.norBytes(at, UNIT).equals(file.bytes().subarray(0, UNIT))) found.push({ file, at });
      }
    }
    return found;
  }

  /** Checksums that let stretches of the NOR be taken from the stock package instead of carried. */
  #norFromPackage(out, limit) {
    let owed = 0;
    for (const { file, at } of this.#norKnown()) {
      const bytes = file.bytes();
      for (let offset = 0; offset < file.size; offset += NOR_CRC) {
        const length = Math.min(NOR_CRC, file.size - offset);
        // Whole 512-byte pieces only, so what is taken lines up with what is read.
        const whole = length - (length % UNIT);
        if (!whole) continue;
        const o = at + offset;
        const key = `0:${o}:${whole}`;
        if ((this.tries.get(`k${key}`) || 0) >= TRIES) continue;
        let had = true;
        for (let unit = o / UNIT; unit < (o + whole) / UNIT; unit++) if (!this.norHave[unit]) { had = false; break; }
        if (had) continue;
        owed++;
        if (out.length >= limit) continue;
        const piece = bytes.subarray(offset, offset + whole);
        this.expect.set(key, { crc: crc32(piece), bytes: () => piece });
        this.tries.set(`k${key}`, (this.tries.get(`k${key}`) || 0) + 1);
        out.push(this.#ask(KIND.crc, { d: 0, o, n: whole, c: 0 }));
      }
    }
    return owed;
  }

  /** Scans, reads and blank checks for NAND pages. `copy` false: only look, do not carry. */
  #nandCopy(pages, out, limit, { copy = true } = {}) {
    let owed = 0;
    const push = (kind, fields) => {
      owed++;
      if (out.length < limit) out.push(this.#ask(kind, fields));
    };
    const run = (index, most, wanted) => {
      let count = 1;
      while (count < most && index + count < pages.length && pages[index + count] === pages[index] + count && wanted(pages[index + count])) count++;
      return count;
    };
    const unscanned = (page) => this.flags[page] === 0xff;
    const unproven = (page) => this.flags[page] !== 0xff && this.flags[page] & FLAG.blank && !(this.flags[page] & FLAG.unread) && !(this.have[page] & HAVE_BLANK) && !this.pageCopied(page);
    for (let index = 0; index < pages.length; ) {
      const page = pages[index];
      if (unscanned(page)) {
        const count = run(index, 32, unscanned);
        push(KIND.scan, { d: 1, p: page, n: count, f: 0 });
        if (copy) owed += count * 2;
        index += count;
        continue;
      }
      if (copy && unproven(page)) {
        // It looked blank from its ends and spare bytes. Before it is left out, every byte is compared.
        const count = run(index, 4, unproven);
        push(KIND.scan, { d: 1, p: page, n: count, f: 1 });
        index += count;
        continue;
      }
      if (copy && !this.pageBlank(page) && !this.pageCopied(page) && !this.pageUnreadable(page)) {
        for (let quarter = 0; quarter < 4; quarter++) {
          if (!(this.have[page] & (1 << quarter))) push(KIND.read, { d: 1, p: page, q: quarter });
        }
      }
      index++;
    }
    return owed;
  }

  #blockPages(blocks) {
    const pages = [];
    for (const block of blocks) for (let page = 0; page < BLOCK_PAGES; page++) pages.push(block * BLOCK_PAGES + page);
    return pages;
  }

  map() {
    if (!this.blockMap) {
      const parsed = parseBlockMap((page) => (this.pageCopied(page) || this.pageBlank(page) ? this.pageData(page) : null));
      // Kept only once block 0 is all here, so a half-read map is never acted on.
      if (this.#blockPages([0]).some((page) => !this.pageCopied(page) && !this.pageBlank(page) && !this.pageUnreadable(page))) return parsed;
      this.blockMap = parsed;
    }
    return this.blockMap;
  }

  /** A partition's filesystem, read through the block map from what has been copied. */
  device(part) {
    const table = this.map().tables[part.name];
    const self = this;
    return {
      blockSize: BLOCK,
      blockCount: part.blocks,
      read(block, offset, length, whole) {
        const first = Math.floor(offset / PAGE), last = Math.floor((offset + length - 1) / PAGE);
        const parts = [];
        for (let index = first; index <= last; index++) {
          const page = table[block] * BLOCK_PAGES + index;
          if (self.pageUnreadable(page)) throw new Corrupt(`page ${page} could not be read from the chip`);
          if (!self.pageCopied(page) && !(self.have[page] & HAVE_PACKAGE) && !self.pageBlank(page)) {
            const error = new Missing(block, offset, length, whole);
            // A directory is read to its end, so the pages after this one are fetched with it.
            error.pages = [];
            for (let more = index; more < BLOCK_PAGES && error.pages.length < (whole ? 8 : 1); more++) {
              const next = table[block] * BLOCK_PAGES + more;
              if (!self.pageCopied(next) && !self.pageBlank(next) && !self.pageUnreadable(next)) error.pages.push(next);
            }
            throw error;
          }
          parts.push(self.pageData(page));
        }
        const start = offset - first * PAGE;
        return Buffer.concat(parts).subarray(start, start + length);
      },
    };
  }

  /** The files of a partition, or the pages still needed to list them. */
  walk(part) {
    const missing = [];
    const problems = [];
    const lfs = new Lfs(this.device(part));
    let superblock = null, files = [], meta = new Set(), data = new Set();
    try {
      superblock = lfs.superblock();
      ({ files, meta, data } = lfs.walk({ problems, missing }));
    } catch (error) {
      if (error instanceof Missing) missing.push(error);
      else if (error instanceof Corrupt) problems.push(error.message);
      else throw error;
    }
    const pages = [...new Set(missing.flatMap((error) => error.pages))].sort((a, b) => a - b);
    return { superblock, files, meta, data, problems, pages, lfs };
  }

  #packageFile(file) {
    const entry = this.pack.byPath.get(file.path) || [...this.pack.byPath.entries()].find(([name]) => path.basename(name) === path.basename(file.path))?.[1];
    return entry && entry.size === file.size ? entry : null;
  }

  /** Lists a partition; with `verify`, checks its files against the stock package and copies the rest. */
  #filesystem(part, out, limit, { verify }) {
    const table = this.map().tables[part.name];
    const { files, meta, pages, superblock } = this.walk(part);
    if (pages.length) return this.#nandCopy(pages, out, limit) + (verify ? 400 : 20);
    // Resources that cannot be read as a filesystem are copied as they are.
    if (!superblock) return verify ? this.#nandCopy(this.#blockPages(table), out, limit) : 0;
    if (!verify) return 0;
    let owed = 0;
    const copy = new Set();
    // Directories are always copied whole: they are small and say where everything is.
    for (const block of meta) for (const page of this.#blockPages([table[block]])) copy.add(page);
    for (const file of files) {
      if (file.dir || !file.extents) continue;
      const known = this.#packageFile(file);
      let at = 0;
      for (const extent of file.extents) {
        const base = table[extent.block] * BLOCK + extent.offset;
        if (!known) {
          for (let page = Math.floor(base / PAGE); page <= Math.floor((base + extent.length - 1) / PAGE); page++) copy.add(page);
        } else {
          for (let done = 0; done < extent.length; ) {
            const o = base + done;
            const n = Math.min(NAND_CRC - (o % NAND_CRC), extent.length - done);
            const first = Math.floor(o / PAGE), last = Math.floor((o + n - 1) / PAGE);
            const fileAt = at + done;
            done += n;
            let settled = true, failed = false;
            for (let page = first; page <= last; page++) {
              if (this.nandCopy.has(page)) failed = true;
              if (!this.pageCopied(page) && !(this.have[page] & HAVE_PACKAGE)) settled = false;
            }
            const key = `1:${o}:${n}`;
            if (failed || (this.tries.get(`k${key}`) || 0) >= TRIES) {
              for (let page = first; page <= last; page++) copy.add(page);
              continue;
            }
            if (settled) continue;
            owed++;
            if (out.length >= limit) continue;
            const piece = () => known.bytes().subarray(fileAt, fileAt + n);
            this.expect.set(key, { crc: crc32(piece()), bytes: piece });
            this.tries.set(`k${key}`, (this.tries.get(`k${key}`) || 0) + 1);
            out.push(this.#ask(KIND.crc, { d: 1, o, n, c: 0 }));
          }
        }
        at += extent.length;
      }
    }
    return owed + this.#nandCopy([...copy].sort((a, b) => a - b), out, limit);
  }

  /** Asks the glasses to sum what was copied, so a stretch that changed meanwhile is read again. */
  #confirm(out, limit) {
    let owed = 0;
    const ask = (d, o, n, bytes) => {
      const key = `${d}:${o}:${n}`;
      if (this.confirmed.has(key)) return;
      owed++;
      if (out.length >= limit) return;
      this.expect.set(key, { crc: crc32(bytes()), confirm: true });
      out.push(this.#ask(KIND.crc, { d, o, n, c: 0 }));
    };
    for (let o = 0; o < NOR_SIZE; o += NOR_CRC) ask(0, o, NOR_CRC, () => this.norBytes(o, NOR_CRC));
    for (let page = 0; page < BLOCK_PAGES; page += 2) {
      if (this.pageUnreadable(page) || this.pageUnreadable(page + 1)) continue;
      ask(1, page * PAGE, NAND_CRC, () => Buffer.concat([this.pageData(page), this.pageData(page + 1)]));
    }
    return owed;
  }

  steps() {
    const parts = Object.fromEntries(NAND_PARTS.map((part) => [part.name, part]));
    const physical = (name) => this.#blockPages(this.map().tables[name]);
    const all = [{ start: 0, end: NOR_SIZE }];
    const pool = Array.from({ length: SPARE_POOL.blocks }, (_, index) => SPARE_POOL.first + index);
    const everyPage = () => this.everyPage ??= Array.from({ length: PAGES }, (_, page) => page);
    const steps = [
      { name: "report", line: "Asking the glasses what they are", run: (out) => {
        if (!this.fresh) out.push(this.#ask(KIND.report, { s: 0 }));
        // The Bluetooth chip's own flash (section 3) is never asked for here: if that chip does not
        // answer, the glasses hang until their watchdog restarts them into the stock firmware.
        // Lens has a row of its own for it.
        for (const [section, key] of [[1, "mapReport"], [2, "health"]]) {
          if (!this.fresh || this.state[key] || (this.tries.get(key) || 0) >= TRIES) continue;
          this.tries.set(key, (this.tries.get(key) || 0) + 1);
          out.push(this.#ask(KIND.report, { s: section }));
        }
        return out.length;
      } },
      { name: "nor-first", line: "Copying the calibration, keys and boot tables", run: (out, limit) => this.#norCopy(NOR_FIRST, out, limit) },
      { name: "block-map", line: "Copying the bad-block map", run: (out, limit) => this.#nandCopy(this.#blockPages([0, ...pool]), out, limit) },
      { name: "nor-scan", line: "Finding what is in use", run: (out, limit) => {
        // Only the looking: so that what is left to do, and how long it will take, is known early.
        return this.#norCopy(all, out, limit, { reads: false });
      } },
      { name: "nand-scan", line: "Checking every block of the storage chip", run: (out, limit) => this.#nandCopy(everyPage(), out, limit, { copy: false }) },
      { name: "font", line: "Copying the font", run: (out, limit) => this.#nandCopy(physical("font"), out, limit) },
      { name: "nor-package", line: "Checking the stock system against its package", run: (out, limit) => this.#norFromPackage(out, limit) },
      { name: "nor", line: "Copying the rest of the main chip", run: (out, limit) => this.#norCopy(all, out, limit) },
      ...["resource_a", "resource_b"].map((name) => ({ name, line: "Checking stock's resources against the package", run: (out, limit) => (this.options.copyResources ? this.#nandCopy(physical(name), out, limit) : this.#filesystem(parts[name], out, limit, { verify: true })) })),
      { name: "ota", line: "Listing the update area", run: (out, limit) => (this.options.copyOta ? this.#nandCopy(physical("ota"), out, limit) : this.#filesystem(parts.ota, out, limit, { verify: false })) },
      { name: "data", line: this.options.copyData ? "Copying stock's own data" : "Listing stock's own data", run: (out, limit) => (this.options.copyData ? this.#nandCopy(physical("data"), out, limit) : this.#filesystem(parts.data, out, limit, { verify: false })) },
      { name: "confirm", line: "Checking the copy against the glasses", run: (out, limit) => this.#confirm(out, limit) },
    ];
    return steps;
  }

  /** What to ask next. `fresh`: the glasses have said what they are since this run began. */
  plan(limit = 32, { fresh = true } = {}) {
    this.fresh = fresh;
    const requests = [];
    let current = null;
    let owed = 0;
    const needsMap = new Set(["font", "resource_a", "resource_b", "ota", "data"]);
    for (const step of this.steps()) {
      if (this.settled.has(step.name)) continue;
      if (current) {
        // Later steps are only weighed, for the estimate.
        owed += this.#weigh(step, needsMap);
        continue;
      }
      const left = step.run(requests, limit);
      if (requests.length) {
        current = step;
        owed += Math.max(left, requests.length);
      } else if (left === 0) {
        if (step.name !== "report") this.settled.add(step.name);
      } else {
        // Nothing can be asked though something is owed: a planning fault. Say so rather than spin.
        this.#note(`${step.name}: ${left} requests owed but none could be made`);
        this.settled.add(step.name);
      }
    }
    this.phase = current?.name ?? "done";
    return { requests, phase: this.phase, line: current?.line ?? "Finished", owed, done: !current };
  }

  #weigh(step, needsMap) {
    // Weighing walks filesystems; a figure a few rounds old is good enough for an estimate.
    this.round = (this.round || 0) + 1;
    const kept = (this.weights ??= new Map()).get(step.name);
    if (kept && this.round - kept.round < 200) return kept.value;
    const value = this.#weighNow(step, needsMap);
    this.weights.set(step.name, { value, round: this.round });
    return value;
  }

  #weighNow(step, needsMap) {
    const scratch = [];
    try {
      if (step.name === "confirm") return NOR_SIZE / NOR_CRC + 32 - this.confirmed.size;
      if (needsMap.has(step.name) && !this.blockMap) {
        // Before the map is read, guess from sizes: the font's own, and a typical set of resources.
        if (step.name === "font") return Math.ceil(((this.state.report?.font || 18e6) / PAGE) * 4.1) + 700;
        return step.name.startsWith("resource") ? 2200 : 150;
      }
      if (step.name === "nor" || step.name === "nor-package") {
        if (step.name === "nor") return Math.max(0, step.run(scratch, 0) - this.#packageSaving());
        return step.run(scratch, 0);
      }
      return step.run(scratch, 0);
    } catch {
      return 0;
    }
  }

  /** How many reads the stock package is expected to save, before its checksums have come back. */
  #packageSaving() {
    let saved = 0;
    for (const { file, at } of this.#norKnown()) {
      for (let unit = at / UNIT; unit < (at + file.size) / UNIT - 1; unit++) if (!this.norHave[unit]) saved++;
    }
    return saved;
  }

  #note(text) {
    if (!this.state.notes.includes(text)) this.state.notes.push(text);
    this.dirty = true;
  }

  /** Counts answers against the clock, for the estimate and for the record of what each step cost. */
  clock(answers, bytes, phase) {
    const now = this.now();
    if (this.lastAt !== null && answers) {
      const seconds = (now - this.lastAt) / 1000;
      // A gap is a dropped link or a pocketed phone, not the speed of the link.
      if (seconds > 0 && seconds < 20) {
        const rate = answers / seconds;
        this.rate = this.rate === null ? rate : this.rate * 0.8 + rate * 0.2;
        const entry = (this.state.throughput[phase] ??= { answers: 0, bytes: 0, seconds: 0 });
        entry.answers += answers;
        entry.bytes += bytes;
        entry.seconds = Math.round((entry.seconds + seconds) * 1000) / 1000;
      }
    }
    this.lastAt = now;
  }

  // ---- what was found -----------------------------------------------------------------------

  /** The record of the backup. `hashes`: also the SHA-256 of every region, which reads every image. */
  manifest({ hashes = true } = {}) {
    const map = this.map();
    const problems = [...map.problems, ...this.state.notes];
    const nor = NOR_REGIONS.map((region) => {
      const counts = [0, 0, 0, 0];
      for (let unit = region.start / UNIT; unit < region.end / UNIT; unit++) counts[this.norHave[unit]]++;
      const complete = counts[0] === 0;
      return {
        name: region.name, what: region.what, start: region.start, end: region.end, onlyOnThisUnit: Boolean(region.unit), complete,
        bytesRead: counts[NOR_READ] * UNIT, bytesBlank: counts[NOR_BLANK] * UNIT, bytesFromPackage: counts[NOR_PACKAGE] * UNIT, bytesMissing: counts[0] * UNIT,
        sha256: hashes && complete ? sha256(this.norBytes(region.start, region.end - region.start)) : null,
      };
    });
    const blockState = (block) => {
      let state = "E";
      for (let page = block * BLOCK_PAGES; page < (block + 1) * BLOCK_PAGES; page++) {
        const flag = this.flags[page];
        if (this.ecc[page] === ECC_UNREADABLE) return "U";
        if (flag === 0xff) return "?";
        if (flag & FLAG.unread) return "U";
        if (page % BLOCK_PAGES === 0 && flag & FLAG.marked) return "B";
        const ecc = this.ecc[page];
        if (ecc === ECC_FAILED) state = "F";
        else if (state !== "F" && (ecc === 1 || ecc === 3)) state = "C";
        else if (state === "E" && !(flag & FLAG.blank)) state = "D";
      }
      return state;
    };
    const blocks = Array.from({ length: BLOCKS }, (_, block) => blockState(block)).join("");
    const pagesWhere = (test) => {
      const out = [];
      for (let page = 0; page < PAGES; page++) if (test(page)) out.push(page);
      return out;
    };
    const region = (name, list, policy) => {
      const count = { copied: 0, blank: 0, fromPackage: 0, notCopied: 0, unreadable: 0 };
      const hash = crypto.createHash("sha256");
      for (const block of list) {
        for (let page = block * BLOCK_PAGES; page < (block + 1) * BLOCK_PAGES; page++) {
          if (this.pageUnreadable(page)) count.unreadable++;
          else if (this.pageCopied(page)) count.copied++;
          else if (this.have[page] & HAVE_PACKAGE) count.fromPackage++;
          else if (this.have[page] & HAVE_BLANK || (policy !== "copy" && this.pageBlank(page))) count.blank++;
          else count.notCopied++;
        }
        if (hashes) {
          const bytes = Buffer.alloc(BLOCK);
          fs.readSync(this.nand, bytes, 0, BLOCK, block * BLOCK);
          hash.update(bytes);
        }
      }
      return { name, policy, blocks: list.length, firstBlock: list[0], pages: count, sha256: hashes ? hash.digest("hex") : null };
    };
    const pool = Array.from({ length: SPARE_POOL.blocks }, (_, index) => SPARE_POOL.first + index);
    const regions = [
      { ...region("block_map", [0], "copy"), what: "which blocks stand in for bad ones", onlyOnThisUnit: true },
      { ...region("spare_pool", pool, "copy"), what: "blocks kept to replace bad ones", onlyOnThisUnit: true },
    ];
    const partitions = [];
    for (const part of NAND_PARTS) {
      const policy = part.name === "font" || this.options[{ resource_a: "copyResources", resource_b: "copyResources", ota: "copyOta", data: "copyData" }[part.name]] ? "copy"
        : part.name.startsWith("resource") ? "verify" : "list";
      const entry = { ...region(part.name, map.tables[part.name], policy), what: part.what };
      const { superblock, files, meta, data, problems: found, pages } = this.walk(part);
      const listed = files.map((file) => {
        if (file.dir) return { path: file.path };
        const known = this.#packageFile(file);
        const row = { path: file.path, size: file.size, inPackage: Boolean(known) };
        if (policy === "list" || !file.extents) return row;
        const table = map.tables[part.name];
        let here = file.entry.inline ? true : file.extents.every(({ block, offset, length }) => {
          for (let page = Math.floor((table[block] * BLOCK + offset) / PAGE); page <= Math.floor((table[block] * BLOCK + offset + length - 1) / PAGE); page++) {
            if (!this.pageCopied(page) && !(this.have[page] & HAVE_PACKAGE)) return false;
          }
          return true;
        });
        row.complete = here;
        if (here && hashes) {
          row.sha256 = sha256(new Lfs(this.device(part)).read(file.entry));
          if (known) row.sameAsPackage = row.sha256 === sha256(known.bytes());
        }
        return row;
      });
      entry.filesystem = {
        mounted: Boolean(superblock), superblock, listingComplete: Boolean(superblock) && pages.length === 0, problems: found,
        files: listed, usedBlocks: [...new Set([...meta, ...data])].sort((a, b) => a - b), blocksUsed: new Set([...meta, ...data]).size,
        bytesInFiles: files.reduce((sum, file) => sum + (file.size || 0), 0),
      };
      entry.complete = policy === "copy" ? entry.pages.notCopied === 0
        : policy === "verify" ? entry.filesystem.listingComplete && listed.every((file) => file.complete !== false) && found.length === 0
        : pages.length === 0;
      partitions.push(entry);
    }
    for (const entry of regions) entry.complete = entry.pages.notCopied === 0;
    const file = (name) => {
      const bytes = fs.readFileSync(path.join(this.dir, name));
      return { bytes: bytes.length, sha256: sha256(bytes) };
    };
    const report = { ...this.state.report, ...this.state.health };
    const everything = [...nor, ...regions, ...partitions];
    return {
      version: 1,
      complete: Boolean(this.state.complete) && everything.every((item) => item.complete),
      startedAt: this.state.startedAt, finishedAt: this.state.finishedAt || null, writtenAt: new Date(this.now()).toISOString(),
      glasses: { address: report.mac || null, addressFromFactoryRecord: report.macFactory === 1, firmware: this.state.firmware, battery: report.bat ?? null },
      chips: {
        nor: { id: report.nor || null, secondId: report.nor2 || null, bytes: report.norSize || NOR_SIZE, layout: report.layout || null },
        nand: { id: report.nand || null, protection: report.a0 ?? null, configuration: report.b0 ?? null, status: report.c0 ?? null, pages: PAGES, pageBytes: PAGE, spareBytes: SPARE, pagesPerBlock: BLOCK_PAGES },
        psramFreeBytes: report.psFree ?? null, fontBytes: report.font ?? null,
        // The Bluetooth-side flash at 0x28000000 is not copied. These are eight words of it read with
        // a fault-catching read (offsets 0, 4, 8, 12, 0x1000, 0x30B000, 0x3FF000, 0x7FF000); -1: no answer.
        bluetoothFlashProbe: this.state.bth?.bth ?? null,
      },
      options: this.options,
      stockPackage: this.pack.found ? this.pack.dir : null,
      nor: { regions: nor, changedWhileReading: this.state.unstable.map((o) => ({ start: o, end: o + NOR_CRC })) },
      nand: {
        blockMap: { slot: map.slot, sequence: map.seq, records: map.records, replaced: map.remaps, reportedByGlasses: this.state.mapReport },
        regions, partitions,
        // One letter a block: E erased, D data, C data the chip corrected, F data it could not correct, B marked bad, U unreadable, ? not looked at.
        blocks,
        markedBad: [...blocks].flatMap((state, block) => (state === "B" ? [block] : [])),
        pagesCorrected: pagesWhere((page) => this.ecc[page] === 1 || this.ecc[page] === 3),
        pagesFailed: pagesWhere((page) => this.ecc[page] === ECC_FAILED),
        pagesUnreadable: pagesWhere((page) => this.ecc[page] === ECC_UNREADABLE || (this.flags[page] !== 0xff && Boolean(this.flags[page] & FLAG.unread))),
      },
      throughput: this.state.throughput,
      problems,
      files: hashes ? Object.fromEntries(["nor.bin", "nand.bin", "nand.spare.bin", "nor.have.bin", "nand.have.bin", "nand.flags.bin", "nand.ecc.bin"].map((name) => [name, file(name)])) : null,
    };
  }

  writeManifest(options) {
    this.flush();
    const manifest = this.manifest(options);
    fs.writeFileSync(path.join(this.dir, "manifest.json"), JSON.stringify(manifest, null, 1), { mode: 0o600 });
    return manifest;
  }
}

/** Splits what the phone posts: answers as `[kind u8][json length u16][data length u16][json][data]`. */
export function parseAnswers(body) {
  const answers = [];
  let at = 0;
  while (at + 5 <= body.length) {
    const kind = body[at];
    const jsonLength = body.readUInt16LE(at + 1), dataLength = body.readUInt16LE(at + 3);
    if (at + 5 + jsonLength + dataLength > body.length) break;
    let meta = null;
    try {
      meta = JSON.parse(body.subarray(at + 5, at + 5 + jsonLength).toString("utf8"));
    } catch {}
    answers.push({ kind, meta, data: body.subarray(at + 5 + jsonLength, at + 5 + jsonLength + dataLength) });
    at += 5 + jsonLength + dataLength;
  }
  return answers;
}

/** The routes' state: one open backup at a time, found by the glasses' address. */
export function backupDesk({ dataDir, packageDir, now = () => Date.now() }) {
  const root = path.join(dataDir, "backup");
  let open = null;
  const options = () => {
    try {
      return JSON.parse(fs.readFileSync(path.join(root, "options.json"), "utf8"));
    } catch {
      return {};
    }
  };
  const stamp = () => new Date(now()).toISOString().replace(/[-:]/g, "").slice(0, 15);
  const use = (id) => {
    if (open?.id === id) return open;
    open?.backup.close();
    fs.mkdirSync(root, { recursive: true, mode: 0o700 });
    const dir = path.join(root, id);
    // A finished backup is kept under the time it finished; a new one starts in its place.
    try {
      const old = JSON.parse(fs.readFileSync(path.join(dir, "state.json"), "utf8"));
      if (old.complete) fs.renameSync(dir, path.join(root, `${id}.${String(old.finishedAt || stamp()).replace(/[-:]/g, "").slice(0, 15)}`));
    } catch {}
    open = { id, backup: new Backup(dir, { packageDir, options: options(), now }), fresh: false };
    return open;
  };

  return {
    root,
    /** `id`: what an earlier answer named. `body`: the glasses' answers since. */
    next({ id = null, limit = 32, body = Buffer.alloc(0) }) {
      const answers = parseAnswers(body);
      const report = answers.find(({ kind, meta }) => kind === KIND.report && meta?.ok === 1 && meta.s === 0);
      if (report) {
        const named = String(report.meta.mac || "").replace(/:/g, "").toLowerCase();
        const address = /^[0-9a-f]{12}$/.test(named) && !/^(0{12}|f{12})$/.test(named) ? named : `unknown-${stamp().slice(0, 8)}`;
        if (open?.id === address && open.backup.state.complete && !id) {
          // Asked for again after it finished: the finished one is put aside and a new one made.
          open.backup.close();
          open = null;
        }
        use(address).fresh = true;
      } else if (open && !id) open.fresh = false;
      // Every run begins by asking the glasses what they are: answers are only ever filed under
      // the address of the glasses that gave them, in this run.
      if (!report && answers.some(({ kind, meta }) => kind === KIND.report && meta?.ok !== 1)) {
        // Firmware from before this was added, or glasses whose storage chip did not answer at boot.
        return { id: null, requests: [], phase: "report", line: "These glasses cannot be backed up yet. Update io-local, then try again.", progress: 0, eta: null, done: false, failed: true, refused: 0 };
      }
      if (!open || !open.fresh || (id && open.id !== id)) {
        const ask = { k: KIND.report, j: JSON.stringify({ s: 0 }) };
        return { id: null, requests: [ask], phase: "report", line: "Asking the glasses what they are", progress: 0, eta: null, done: false, refused: 0 };
      }
      const { backup } = open;
      const before = backup.refused;
      let bytes = 0, taken = 0;
      for (const { kind, meta, data } of answers) {
        if (backup.ingest(kind, meta, data)) taken++;
        bytes += data.length;
      }
      backup.clock(taken, bytes, backup.phase || "report");
      const plan = backup.plan(Math.max(1, Math.min(64, limit)), { fresh: open.fresh });
      if (plan.done && !backup.state.complete) {
        backup.state.complete = true;
        backup.state.finishedAt = new Date(now()).toISOString();
        backup.dirty = true;
        backup.writeManifest();
      } else if (backup.phase !== open.lastPhase) backup.writeManifest({ hashes: false });
      else backup.flush();
      open.lastPhase = backup.phase;
      open.most = Math.max(open.most || 0, plan.owed);
      const result = {
        id: open.id, requests: plan.requests, phase: plan.phase, line: plan.line, done: plan.done,
        left: plan.owed,
        progress: plan.done ? 1 : open.most ? Math.max(0, Math.min(0.99, 1 - plan.owed / open.most)) : 0,
        eta: plan.done ? 0 : backup.rate ? Math.round(plan.owed / backup.rate) : null,
        refused: backup.refused - before,
      };
      if (plan.done) {
        const manifest = JSON.parse(fs.readFileSync(path.join(backup.dir, "manifest.json"), "utf8"));
        result.complete = manifest.complete;
        result.folder = backup.dir;
        result.line = manifest.complete ? "Backed up and checked" : "Finished, with gaps: run the check on the desktop";
      }
      return result;
    },
    close() {
      open?.backup.close();
      open = null;
    },
  };
}
