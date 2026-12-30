// Adds Marathi clips unpacked from the dev archive to the manifest. Usage: node add-mr.mjs <datadir>
import fs from "node:fs";
import path from "node:path";
const dir = process.argv[2];
const rows = (lang) => fs.readFileSync(path.join(dir, "tsv", `${lang}.dev.tsv`), "utf8").split("\n").filter(Boolean).map((l) => l.split("\t"));
const english = new Map(rows("en_us").map((c) => [Number(c[0]), c[2]]));
const manifest = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8")).filter((one) => one.lang !== "mr");
const seen = new Set();
let got = 0;
const files = fs.readdirSync(path.join(dir, "mr_tar/dev")).sort();
for (const cols of rows("mr_in")) {
  const id = Number(cols[0]), name = path.basename(cols[1]), seconds = Number(cols[5]) / 16000;
  if (got >= 6 || seen.has(id) || !files.includes(name) || !english.get(id) || !(seconds >= 4 && seconds <= 13)) continue;
  const size = fs.statSync(path.join(dir, "mr_tar/dev", name)).size;
  if (size < seconds * 64000) continue;   // cut short by the partial download
  seen.add(id); got += 1;
  manifest.push({ lang: "mr", id, file: path.join("mr_tar/dev", name), seconds: +seconds.toFixed(2), source: cols[2], reference: english.get(id) });
}
console.log("mr", got);
fs.writeFileSync(path.join(dir, "manifest.json"), JSON.stringify(manifest, null, 1));
