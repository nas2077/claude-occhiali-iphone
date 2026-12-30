#!/usr/bin/env node
// Packs each app folder here into an .rpk (a plain ZIP), for Lens to open.
//   node examples/hosted/pack.mjs [output folder] [app folder ...]
// The output folder is build/hosted unless named; that is also where the relay looks for apps.
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

export function pack(folder) {
  const files = fs.readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && !entry.name.startsWith("."))
    .map((entry) => path.relative(folder, path.join(entry.parentPath, entry.name)).split(path.sep).join("/")).sort();
  const parts = [], index = [];
  let at = 0;
  for (const name of files) {
    const data = fs.readFileSync(path.join(folder, name)), packed = zlib.deflateRawSync(data), title = Buffer.from(name);
    const common = Buffer.alloc(26);
    common.writeUInt16LE(20, 0);
    common.writeUInt16LE(0x0800, 2); // names are UTF-8
    common.writeUInt16LE(8, 4);
    common.writeUInt16LE(0x21, 8); // 1 January 1980: the same files always give the same package
    common.writeUInt32LE(zlib.crc32(data), 10);
    common.writeUInt32LE(packed.length, 14);
    common.writeUInt32LE(data.length, 18);
    common.writeUInt16LE(title.length, 22);
    const place = Buffer.alloc(14);
    place.writeUInt32LE(at, 10);
    parts.push(Buffer.from("PK\x03\x04", "latin1"), common, title, packed);
    index.push(Buffer.from("PK\x01\x02\x14\x03", "latin1"), common, place, title);
    at += 30 + title.length + packed.length;
  }
  const list = Buffer.concat(index), end = Buffer.alloc(22);
  end.write("PK\x05\x06", "latin1");
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(list.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, list, end]);
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === import.meta.filename) {
  const [out = path.join(import.meta.dirname, "../../build/hosted"), ...named] = process.argv.slice(2);
  const folders = named.length ? named : fs.readdirSync(import.meta.dirname, { withFileTypes: true })
    .filter((entry) => entry.isDirectory()).map((entry) => path.join(import.meta.dirname, entry.name));
  fs.mkdirSync(out, { recursive: true });
  for (const folder of folders) {
    const file = path.join(out, path.basename(path.resolve(folder)) + ".rpk"), data = pack(folder);
    fs.writeFileSync(file, data);
    console.log(`${file}  ${data.length} bytes`);
  }
}
