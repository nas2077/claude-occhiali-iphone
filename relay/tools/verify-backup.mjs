#!/usr/bin/env node
// Checks a backup of the glasses made through the relay, without the glasses.
//
//   node tools/verify-backup.mjs [backup folder] [--package <stock package folder>] [--files]
//
// With no folder, the newest under ~/.local/share/glasses-relay/backup. It hashes the images
// again and compares with the manifest, checks that every region the manifest promises is all
// there, reads each filesystem from the copy and lists it, compares stock's files with the
// package's, and reports every page the chip corrected, failed or would not read. It prints
// names, sizes, counts and hashes: never the contents (the copy holds pairing keys).

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { Backup } from "../backup.mjs";

const DEFAULT_PACKAGE = path.join(os.homedir(), ".hermes/work/rayneo-io-re/firmware/strix-1.0.8.22");
// SHA-256 of files of the 1.0.8.22 package, from the storage study.
const KNOWN = {
  "hifi.bin": "1b9c27e0", "bt_controller.bin": "180613fd", "harfbuzz_ucd.bin": "484993b9", "smf.json": "ab7bb134",
};

export function verify(dir, { packageDir = DEFAULT_PACKAGE, listFiles = false } = {}) {
  const lines = [];
  const failures = [];
  const fail = (text) => {
    failures.push(text);
    lines.push(`FAIL  ${text}`);
  };
  let recorded;
  try {
    recorded = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8"));
  } catch {
    return { ok: false, lines: [`FAIL  no manifest.json in ${dir}`], failures: ["no manifest"] };
  }
  for (const name of fs.readdirSync(dir)) {
    const mode = fs.statSync(path.join(dir, name)).mode & 0o777;
    if (mode & 0o077) fail(`${name} can be read by others (mode ${mode.toString(8)}): chmod 600`);
  }
  let backup;
  try {
    backup = new Backup(dir, { packageDir: fs.existsSync(packageDir) ? packageDir : null, options: recorded.options, readOnly: true });
  } catch (error) {
    return { ok: false, lines: [...lines, `FAIL  ${error.message}`], failures: [...failures, error.message] };
  }
  const now = backup.manifest({ hashes: true });
  backup.close();

  lines.push(`backup of ${recorded.glasses?.address ?? "?"}, firmware ${(recorded.glasses?.firmware ?? []).join(", ") || "?"}, ${recorded.startedAt} to ${recorded.finishedAt ?? "not finished"}`);
  lines.push(`chips: NOR ${recorded.chips?.nor?.id} (${recorded.chips?.nor?.layout}), NAND ${recorded.chips?.nand?.id}, protection ${recorded.chips?.nand?.protection}, configuration ${recorded.chips?.nand?.configuration}`);
  if (!recorded.complete) fail("the manifest says the backup did not finish");
  if (!recorded.stockPackage) lines.push("note  the stock package was not found when this was made: nothing was compared with it");

  for (const [name, was] of Object.entries(recorded.files || {})) {
    const is = now.files[name];
    if (!is || is.sha256 !== was.sha256 || is.bytes !== was.bytes) fail(`${name} is not what the manifest recorded`);
  }
  if (!recorded.files) fail("the manifest has no hashes of the images");
  else lines.push(`ok    ${Object.keys(recorded.files).length} image files hash as recorded`);

  lines.push("", "NOR");
  for (const region of now.nor.regions) {
    const was = recorded.nor.regions.find((item) => item.name === region.name);
    const mark = region.onlyOnThisUnit ? " [only on this unit]" : "";
    if (!region.complete) fail(`NOR ${region.name}: ${region.bytesMissing} bytes were never read`);
    else if (was?.sha256 !== region.sha256) fail(`NOR ${region.name}: hash differs from the manifest`);
    else lines.push(`ok    ${region.name.padEnd(10)} ${hex(region.start)}-${hex(region.end)} read ${region.bytesRead}, blank ${region.bytesBlank}, same as package ${region.bytesFromPackage}${mark}`);
  }
  for (const range of recorded.nor.changedWhileReading || []) fail(`NOR ${hex(range.start)}-${hex(range.end)} kept changing while it was read`);

  lines.push("", "NAND");
  const map = now.nand.blockMap;
  lines.push(`block map: record ${map.slot} of ${map.records}, sequence ${map.sequence}; replaced blocks: ${map.replaced.map((item) => `${item.partition}[${item.logical}] ${item.from}->${item.to}`).join(", ") || "none"}`);
  lines.push(`marked bad: ${now.nand.markedBad.join(", ") || "none"}`);
  const count = (letter) => [...now.nand.blocks].filter((state) => state === letter).length;
  lines.push(`blocks: ${count("E")} erased, ${count("D")} with data, ${count("C")} with corrected data, ${count("F")} with failed data, ${count("B")} marked bad, ${count("U")} unreadable, ${count("?")} not looked at`);
  if (count("?")) fail(`${count("?")} blocks were never looked at`);
  if (now.nand.pagesFailed.length) fail(`${now.nand.pagesFailed.length} pages the chip could not correct: ${ranges(now.nand.pagesFailed)}`);
  if (now.nand.pagesUnreadable.length) fail(`${now.nand.pagesUnreadable.length} pages would not read: ${ranges(now.nand.pagesUnreadable)}`);
  if (now.nand.pagesCorrected.length) lines.push(`note  ${now.nand.pagesCorrected.length} pages needed correcting (still good): ${ranges(now.nand.pagesCorrected)}`);

  for (const region of [...now.nand.regions, ...now.nand.partitions]) {
    const was = [...recorded.nand.regions, ...recorded.nand.partitions].find((item) => item.name === region.name);
    const pages = region.pages;
    const summary = `${region.policy}: copied ${pages.copied}, blank ${pages.blank}, same as package ${pages.fromPackage}, not copied ${pages.notCopied}, unreadable ${pages.unreadable}`;
    if (!region.complete) fail(`NAND ${region.name} is not complete (${summary})`);
    else if (was?.sha256 !== region.sha256) fail(`NAND ${region.name}: hash differs from the manifest`);
    else lines.push(`ok    ${region.name.padEnd(10)} ${summary}`);
    const filesystem = region.filesystem;
    if (!filesystem) continue;
    if (!filesystem.mounted) {
      lines.push(`      no filesystem: ${filesystem.problems.join("; ") || "not listed"}`);
      continue;
    }
    const files = filesystem.files.filter((file) => file.size !== undefined);
    lines.push(`      LittleFS ${filesystem.superblock.version}, ${files.length} files, ${filesystem.bytesInFiles} bytes, ${filesystem.blocksUsed} of ${filesystem.superblock.blockCount} blocks in use`);
    for (const problem of filesystem.problems) fail(`${region.name}: ${problem}`);
    for (const file of files) {
      const known = KNOWN[path.basename(file.path)];
      if (file.sameAsPackage === false) lines.push(`note  ${region.name}/${file.path} differs from the package's copy (it was copied)`);
      if (file.complete === false) fail(`${region.name}/${file.path} is not all here`);
      if (known && file.sha256 && recorded.stockPackage === DEFAULT_PACKAGE && !file.sha256.startsWith(known)) lines.push(`note  ${region.name}/${file.path} is not the 1.0.8.22 file (${file.sha256.slice(0, 8)})`);
      if (listFiles || region.policy !== "list") {
        lines.push(`      ${file.path}  ${file.size}${file.sha256 ? "  " + file.sha256.slice(0, 16) : ""}${file.sameAsPackage ? "  = package" : file.inPackage === false && region.policy !== "list" ? "  not in package" : ""}`);
      }
    }
    if (region.policy === "list") lines.push(`      blocks in use: ${ranges(filesystem.usedBlocks)}${listFiles ? "" : "  (--files lists the names)"}`);
  }
  for (const problem of now.problems) lines.push(`note  ${problem}`);
  lines.push("", "speed, by step: " + (Object.entries(recorded.throughput || {}).map(([phase, { answers, bytes, seconds }]) => `${phase} ${answers} answers ${bytes} B in ${Math.round(seconds)} s`).join("; ") || "not recorded"));
  lines.push("", failures.length ? `${failures.length} problems` : "All there, and as recorded.");
  return { ok: failures.length === 0, lines, failures, manifest: now };
}

const hex = (value) => "0x" + value.toString(16).padStart(6, "0");

function ranges(list) {
  const out = [];
  for (let index = 0; index < list.length; ) {
    let end = index;
    while (end + 1 < list.length && list[end + 1] === list[end] + 1) end++;
    out.push(end > index ? `${list[index]}-${list[end]}` : `${list[index]}`);
    index = end + 1;
  }
  return out.length > 40 ? out.slice(0, 40).join(", ") + ", ..." : out.join(", ");
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const args = process.argv.slice(2);
  const take = (flag) => {
    const at = args.indexOf(flag);
    return at < 0 ? null : args.splice(at, 2)[1];
  };
  const packageDir = take("--package") || DEFAULT_PACKAGE;
  const listFiles = args.includes("--files");
  let dir = args.find((arg) => !arg.startsWith("--"));
  if (!dir) {
    const root = path.join(process.env.GLASSES_DATA_DIR || path.join(os.homedir(), ".local/share/glasses-relay"), "backup");
    const found = fs.existsSync(root) ? fs.readdirSync(root).map((name) => path.join(root, name)).filter((item) => fs.existsSync(path.join(item, "manifest.json"))) : [];
    dir = found.sort((a, b) => fs.statSync(path.join(b, "manifest.json")).mtimeMs - fs.statSync(path.join(a, "manifest.json")).mtimeMs)[0];
    if (!dir) {
      console.error(`no backup under ${root}`);
      process.exit(2);
    }
  }
  const result = verify(dir, { packageDir, listFiles });
  console.log(dir);
  console.log(result.lines.join("\n"));
  process.exit(result.ok ? 0 : 1);
}
