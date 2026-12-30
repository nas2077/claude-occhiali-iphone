// Fetches a few FLEURS dev clips per language with their parallel sentences. Usage: node fetch.mjs <datadir>
import fs from "node:fs";
import path from "node:path";
const dir = process.argv[2];
const want = { de_de: 20, hi_in: 6, mr_in: 6, en_us: 6 };
const tsv = (lang) => new Map(fs.readFileSync(path.join(dir, "tsv", `${lang}.dev.tsv`), "utf8").split("\n").filter(Boolean)
  .map((line) => line.split("\t")).map((cols) => [Number(cols[0]), cols[2]]));
const english = tsv("en_us"), german = tsv("de_de");
const manifest = [];
for (const [lang, count] of Object.entries(want)) {
  const out = path.join(dir, "audio", lang);
  fs.mkdirSync(out, { recursive: true });
  const seen = new Set();
  let got = 0;
  for (let offset = 0; got < count && offset < 400; offset += 50) {
    const url = `https://datasets-server.huggingface.co/rows?dataset=google%2Ffleurs&config=${lang}&split=validation&offset=${offset}&length=50`;
    const reply = await fetch(url, { headers: { "user-agent": "bench-client" } });
    if (!reply.ok) { console.error(lang, offset, reply.status); await new Promise((r) => setTimeout(r, 3000)); continue; }
    const { rows } = await reply.json();
    for (const { row } of rows) {
      if (got >= count) break;
      const id = Number(row.id), seconds = row.num_samples / 16000;
      const reference = lang === "en_us" ? german.get(id) : english.get(id);
      if (seen.has(id) || !reference || seconds < 4 || seconds > 13) continue;
      const src = row.audio?.[0]?.src;
      if (!src) continue;
      const sound = await fetch(src, { headers: { "user-agent": "bench-client" } });
      if (!sound.ok) continue;
      const file = path.join(out, `${id}.wav`);
      fs.writeFileSync(file, Buffer.from(await sound.arrayBuffer()));
      seen.add(id); got += 1;
      manifest.push({ lang: lang.slice(0, 2), id, file: path.relative(dir, file), seconds: +seconds.toFixed(2), source: String(row.raw_transcription), reference });
    }
  }
  console.log(lang, got);
}
fs.writeFileSync(path.join(dir, "manifest.json"), JSON.stringify(manifest, null, 1));
