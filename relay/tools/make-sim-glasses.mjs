#!/usr/bin/env node
// A made-up pair of glasses for the link test (io-local/tools/test_lens_link.sh).
//
//   make-sim-glasses.mjs <store dir> <package dir>     writes the chips for the Rust stand-in
//                                                      (IO_LOCAL_SIM_STORE) and a stock package
//   make-sim-glasses.mjs --check <backup folder>       checks a backup made from them
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { makeGlasses, writeSimStore } from "../test/support/synthetic-glasses.mjs";
import { verify } from "./verify-backup.mjs";

const args = process.argv.slice(2);
if (args[0] === "--check" && args[1]) {
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "sim-glasses-check-"));
  const glasses = makeGlasses({ packageDir: scratch });
  const folder = args[1];
  const faults = [];
  if (!fs.readFileSync(path.join(folder, "nor.bin")).equals(glasses.nor)) faults.push("nor.bin is not the made-up chip");
  const nand = fs.readFileSync(path.join(folder, "nand.bin"));
  const spare = fs.readFileSync(path.join(folder, "nand.spare.bin"));
  const font = new Set([0, ...glasses.tables.font]);
  let pages = 0;
  for (const [page, { raw }] of glasses.pages) {
    if (!font.has(Math.floor(page / 64))) continue;
    pages++;
    if (!nand.subarray(page * 2048, (page + 1) * 2048).equals(raw.subarray(0, 2048)) || !spare.subarray(page * 128, (page + 1) * 128).equals(raw.subarray(2048))) {
      faults.push(`page ${page} of the block map or font differs`);
    }
  }
  const checked = verify(folder, { packageDir: scratch });
  const expected = [`1 pages would not read: ${glasses.unreadable}`];
  if (JSON.stringify(checked.failures) !== JSON.stringify(expected)) faults.push(`the check found: ${checked.failures.join("; ") || "nothing, though one page cannot be read"}`);
  for (const name of fs.readdirSync(folder)) {
    if (fs.statSync(path.join(folder, name)).mode & 0o077) faults.push(`${name} is readable by others`);
  }
  fs.rmSync(scratch, { recursive: true, force: true });
  if (faults.length) {
    console.error(faults.slice(0, 10).join("\n"));
    process.exit(1);
  }
  console.log(`ok   the backup on disk is the made-up glasses: the whole NOR, ${pages} pages of block map and font with their spare bytes, and the check agrees`);
} else if (args.length === 2) {
  writeSimStore(makeGlasses({ packageDir: args[1] }), args[0]);
} else {
  console.error("usage: make-sim-glasses.mjs <store dir> <package dir> | --check <backup folder>");
  process.exit(2);
}
