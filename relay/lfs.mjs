// A read-only reader for LittleFS v2 images, for checking a copy of the glasses' storage on the
// desktop. It reads through a `device` that hands out bytes of a numbered block, so it works the
// same on a whole image and on one that is still arriving: a device that does not have the bytes
// yet throws `Missing`, the caller fetches them and walks again.
//
// Written from the on-disk format (SPEC.md of littlefs): metadata pairs of commit logs, entries
// by id with create and delete splices, inline and CTZ skip-list files, hard tails for split
// directories. Tested against images made by the reference implementation (test/fixtures/lfs-*).

export class Missing extends Error {
  /** `whole`: the caller will want the rest of this block too (a metadata block). */
  constructor(block, offset, length, whole) {
    super(`block ${block} bytes ${offset}..${offset + length} not read yet`);
    this.block = block;
    this.offset = offset;
    this.length = length;
    this.whole = whole;
  }
}

export class Corrupt extends Error {}

const crcTable = (() => {
  const table = new Uint32Array(16);
  for (let i = 0; i < 16; i++) {
    let c = i;
    for (let bit = 0; bit < 4; bit++) c = c & 1 ? (c >>> 1) ^ 0xedb88320 : c >>> 1;
    table[i] = c >>> 0;
  }
  return table;
})();

/** LittleFS's checksum: CRC-32 with no inversion at either end. */
export function lfsCrc(crc, bytes) {
  for (const byte of bytes) {
    crc = (crc >>> 4) ^ crcTable[(crc ^ byte) & 15];
    crc = (crc >>> 4) ^ crcTable[(crc ^ (byte >>> 4)) & 15];
  }
  return crc >>> 0;
}

const TYPE = { reg: 0x001, dir: 0x002, superblock: 0x0ff, dirStruct: 0x200, inline: 0x201, ctz: 0x202 };

function popcount(value) {
  let count = 0;
  for (; value; value &= value - 1) count++;
  return count;
}

function trailingZeros(value) {
  let count = 0;
  while (!(value & 1)) { value >>>= 1; count++; }
  return count;
}

/** How many bytes of pointers start data block `index` of a file. */
export function ctzHeader(index) {
  return index === 0 ? 0 : 4 * (trailingZeros(index) + 1);
}

/** Which block of a file byte `offset` is in, and where in that block. */
export function ctzIndex(blockSize, offset) {
  const b = blockSize - 8;
  let i = Math.floor(offset / b);
  if (i === 0) return [0, offset];
  i = Math.floor((offset - 4 * (popcount(i - 1) + 2)) / b);
  return [i, offset - b * i - 4 * popcount(i)];
}

export class Lfs {
  /** `device`: `{ blockSize, blockCount, read(block, offset, length, whole) -> Buffer }`. */
  constructor(device) {
    this.device = device;
    this.blockSize = device.blockSize;
    this.pairs = new Map();
  }

  /** One block of a metadata pair: its revision and the tags of every commit that checks out. */
  #log(block) {
    const size = this.blockSize;
    const read = (offset, length) => this.device.read(block, offset, length, true);
    const rev = read(0, 4);
    let crc = lfsCrc(0xffffffff, rev);
    let ptag = 0xffffffff;
    let offset = 4;
    const tags = [];
    let pending = [];
    let commits = 0;
    while (offset + 4 <= size) {
      const raw = read(offset, 4);
      const tag = (raw.readUInt32BE(0) ^ ptag) >>> 0;
      if (tag & 0x80000000) break;
      const type = (tag >>> 20) & 0x7ff;
      const id = (tag >>> 10) & 0x3ff;
      const length = tag & 0x3ff;
      const dataLength = length === 0x3ff ? 0 : length;
      if (offset + 4 + dataLength > size) break;
      crc = lfsCrc(crc, raw);
      if (type >> 8 === 5 && type !== 0x5ff) {
        // The end of a commit: a checksum of everything since the last one, then padding.
        if (dataLength < 4 || read(offset + 4, 4).readUInt32LE(0) !== crc) break;
        tags.push(...pending);
        pending = [];
        commits++;
        ptag = (tag ^ ((type & 1) << 31)) >>> 0;
        crc = 0xffffffff;
        offset += 4 + dataLength;
        continue;
      }
      const data = dataLength ? read(offset + 4, dataLength) : Buffer.alloc(0);
      crc = lfsCrc(crc, data);
      pending.push({ type, id, deleted: length === 0x3ff, data });
      ptag = tag;
      offset += 4 + dataLength;
    }
    return { block, rev: rev.readUInt32LE(0), tags, commits, end: offset };
  }

  /** The block of a pair that is in force, and the directory entries its log adds up to. */
  pair(blocks) {
    const key = `${blocks[0]},${blocks[1]}`;
    if (this.pairs.has(key)) return this.pairs.get(key);
    for (const block of blocks) {
      if (!(block < this.device.blockCount)) throw new Corrupt(`metadata block ${block} is outside the filesystem`);
    }
    // The newer revision wins (compared as a sequence number, so a wrap is survived), unless it
    // holds no commit that checks out: then the other is what was last written whole.
    const revOf = (block) => this.device.read(block, 0, 4, false).readUInt32LE(0);
    const order = ((revOf(blocks[1]) - revOf(blocks[0])) | 0) > 0 ? [blocks[1], blocks[0]] : [blocks[0], blocks[1]];
    let log = this.#log(order[0]);
    if (!log.commits) log = this.#log(order[1]);
    if (!log.commits) throw new Corrupt(`metadata pair ${key} has no valid commit`);

    const entries = [];
    let tail = null;
    for (const { type, id, deleted, data } of log.tags) {
      if (type === 0x401) {
        entries.splice(id, 0, {});
      } else if (type === 0x4ff) {
        entries.splice(id, 1);
      } else if (type >> 8 === 0 && !deleted) {
        (entries[id] ??= {}).type = type;
        entries[id].name = data.toString("utf8");
      } else if (type >> 8 === 2 && !deleted) {
        (entries[id] ??= {}).struct = { type, data };
      } else if (type >> 8 === 6) {
        tail = { hard: (type & 1) === 1, pair: [data.readUInt32LE(0), data.readUInt32LE(4)] };
      }
    }
    const result = { blocks, block: log.block, rev: log.rev, commits: log.commits, end: log.end, tail, entries: [] };
    for (const entry of entries) {
      if (!entry || entry.type === undefined || !entry.struct) continue;
      const { type, data } = entry.struct;
      const out = { name: entry.name, type: entry.type };
      if (type === TYPE.dirStruct) out.pair = [data.readUInt32LE(0), data.readUInt32LE(4)];
      else if (type === TYPE.inline) { out.inline = data; out.size = data.length; }
      else if (type === TYPE.ctz) { out.head = data.readUInt32LE(0); out.size = data.readUInt32LE(4); }
      else continue;
      result.entries.push(out);
    }
    this.pairs.set(key, result);
    return result;
  }

  superblock() {
    const root = this.pair([0, 1]);
    const entry = root.entries.find((item) => item.type === TYPE.superblock && item.name === "littlefs");
    if (!entry?.inline || entry.inline.length < 24) throw new Corrupt("no LittleFS superblock");
    const word = (at) => entry.inline.readUInt32LE(at);
    return {
      version: `${word(0) >>> 16}.${word(0) & 0xffff}`, blockSize: word(4), blockCount: word(8),
      nameMax: word(12), fileMax: word(16), attrMax: word(20), rootRevision: root.rev, rootBlock: root.block,
    };
  }

  /** Every entry of the directory that starts at `pair`, and the metadata blocks it occupies. */
  directory(pair) {
    const entries = [];
    const blocks = [];
    const seen = new Set();
    let at = pair;
    while (at) {
      const key = `${at[0]},${at[1]}`;
      if (seen.has(key)) throw new Corrupt("a directory's tail loops");
      seen.add(key);
      const part = this.pair(at);
      blocks.push(...at);
      entries.push(...part.entries.filter((entry) => entry.type !== TYPE.superblock));
      at = part.tail?.hard ? part.tail.pair : null;
    }
    return { entries, blocks };
  }

  /** The blocks of a file in order, each with where its data starts and how much it holds. */
  extents(file) {
    if (file.inline || !file.size) return [];
    const size = this.blockSize;
    const [last] = ctzIndex(size, file.size - 1);
    const blocks = new Array(last + 1);
    let block = file.head;
    for (let index = last; ; index--) {
      if (!(block < this.device.blockCount)) throw new Corrupt(`file block ${block} is outside the filesystem`);
      blocks[index] = block;
      if (index === 0) break;
      // The first pointer of every block names the one before it.
      block = this.device.read(block, 0, 4, false).readUInt32LE(0);
    }
    const extents = [];
    let left = file.size;
    for (let index = 0; index <= last; index++) {
      const offset = ctzHeader(index);
      const length = Math.min(left, size - offset);
      extents.push({ block: blocks[index], offset, length });
      left -= length;
    }
    return extents;
  }

  read(file) {
    if (file.inline) return file.inline;
    return Buffer.concat(this.extents(file).map(({ block, offset, length }) => this.device.read(block, offset, length, false)));
  }

  /**
   * Every file and directory, and every block in use. May throw `Missing` like any read.
   * With `problems`, a damaged directory or file is noted there and walked past.
   */
  walk({ extents = true, problems = null, missing = null } = {}) {
    const files = [];
    const meta = new Set();
    const data = new Set();
    const visit = (pair, prefix, depth) => {
      if (depth > 32) throw new Corrupt("directories nest too deep");
      let listing;
      try {
        listing = this.directory(pair);
      } catch (error) {
        pair.forEach((block) => meta.add(block));
        // With `missing`, what has not arrived is collected and walked past, so one walk finds
        // everything that can be fetched next rather than one thing.
        if (error instanceof Missing && missing) return void missing.push(error);
        if (!(error instanceof Corrupt) || !problems) throw error;
        problems.push(`${prefix || "/"}: ${error.message}`);
        return;
      }
      listing.blocks.forEach((block) => meta.add(block));
      for (const entry of listing.entries) {
        const path = prefix + entry.name;
        if (entry.type === TYPE.dir) {
          files.push({ path: path + "/", dir: true });
          if (entry.pair) visit(entry.pair, path + "/", depth + 1);
          continue;
        }
        const file = { path, size: entry.size, entry };
        if (extents && !entry.inline) {
          try {
            file.extents = this.extents(entry);
            file.extents.forEach(({ block }) => data.add(block));
          } catch (error) {
            if (error instanceof Missing && missing) missing.push(error);
            else if (!(error instanceof Corrupt) || !problems) throw error;
            else problems.push(`${path}: ${error.message}`);
          }
        }
        files.push(file);
      }
    };
    visit([0, 1], "", 0);
    return { files, meta, data };
  }
}

/** A whole image in memory as a device. */
export function imageDevice(image, blockSize) {
  return {
    blockSize,
    blockCount: Math.floor(image.length / blockSize),
    read: (block, offset, length) => image.subarray(block * blockSize + offset, block * blockSize + offset + length),
  };
}

// ---------------------------------------------------------------------------------------------
// A small writer, for making test images the size of the glasses' partitions. Not used on real
// data. Each directory is written once, in one commit, the way a freshly compacted one looks.
// ---------------------------------------------------------------------------------------------

/**
 * `tree`: `{ name: Buffer | { ...subtree } }`. Returns the image. Files of `inlineMax` bytes or
 * fewer are stored inline. Blocks are handed out in order from 2, or by `allocate()` if given.
 */
export function makeImage(tree, { blockSize, blockCount, inlineMax = 64, version = 0x00020001, nameMax = 255, allocate = null }) {
  const image = Buffer.alloc(blockSize * blockCount, 0xff);
  let next = 2;
  const take = allocate ?? (() => {
    if (next >= blockCount) throw new Error("the test image is full");
    return next++;
  });

  const writeFile = (content) => {
    const blocks = [];
    let at = 0;
    for (let index = 0; at < content.length || index === 0; index++) {
      const block = take();
      const header = ctzHeader(index);
      const base = block * blockSize;
      for (let pointer = 0; pointer < header / 4; pointer++) {
        image.writeUInt32LE(blocks[index - (1 << pointer)], base + 4 * pointer);
      }
      const length = Math.min(content.length - at, blockSize - header);
      content.copy(image, base + header, at, at + length);
      at += length;
      blocks.push(block);
    }
    return blocks.at(-1);
  };

  const writeDirectory = (pair, items, isRoot) => {
    const tags = [];
    let id = 0;
    const add = (type, tagId, data) => tags.push({ type, id: tagId, data });
    if (isRoot) {
      const superblock = Buffer.alloc(24);
      [version, blockSize, blockCount, nameMax, 0x7fffffff, 1022].forEach((word, index) => superblock.writeUInt32LE(word, index * 4));
      add(TYPE.superblock, 0, Buffer.from("littlefs"));
      add(TYPE.inline, 0, superblock);
      id = 1;
    }
    for (const [name, value] of Object.entries(items)) {
      if (Buffer.isBuffer(value)) {
        add(TYPE.reg, id, Buffer.from(name));
        if (value.length <= inlineMax) {
          add(TYPE.inline, id, value);
        } else {
          const struct = Buffer.alloc(8);
          struct.writeUInt32LE(writeFile(value), 0);
          struct.writeUInt32LE(value.length, 4);
          add(TYPE.ctz, id, struct);
        }
      } else {
        const child = [take(), take()];
        writeDirectory(child, value, false);
        const struct = Buffer.alloc(8);
        struct.writeUInt32LE(child[0], 0);
        struct.writeUInt32LE(child[1], 4);
        add(TYPE.dir, id, Buffer.from(name));
        add(TYPE.dirStruct, id, struct);
      }
      id++;
    }
    const parts = [Buffer.alloc(4)];
    parts[0].writeUInt32LE(1, 0);
    let ptag = 0xffffffff;
    const push = (type, tagId, data, length = data.length) => {
      const tag = ((type << 20) | (tagId << 10) | length) >>> 0;
      const raw = Buffer.alloc(4);
      raw.writeUInt32BE((tag ^ ptag) >>> 0, 0);
      parts.push(raw, data);
      ptag = tag;
    };
    for (const tag of tags) push(tag.type, tag.id, tag.data);
    const body = Buffer.concat(parts);
    if (body.length + 8 > blockSize) throw new Error("too many entries for one directory block of a test image");
    // The checksum tag, then the checksum of everything up to and including that tag.
    const crcTag = Buffer.alloc(4);
    crcTag.writeUInt32BE((((0x500 << 20) | (0x3ff << 10) | 4) ^ ptag) >>> 0, 0);
    const crc = Buffer.alloc(4);
    crc.writeUInt32LE(lfsCrc(0xffffffff, Buffer.concat([body, crcTag])), 0);
    Buffer.concat([body, crcTag, crc]).copy(image, pair[0] * blockSize);
  };

  writeDirectory([0, 1], tree, true);
  return image;
}
