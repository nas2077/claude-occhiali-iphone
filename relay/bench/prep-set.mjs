// Turns the downloaded clips into 16 kHz mono 16-bit WAVs at one loudness, and makes a "hard room" copy of
// some: a second talker a little quieter over the top, and room noise. Usage: node prep.mjs <datadir> <outdir>
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
const [dir, out] = process.argv.slice(2);
const manifest = JSON.parse(fs.readFileSync(path.join(dir, "manifest.json"), "utf8"));
fs.mkdirSync(path.join(out, "wav"), { recursive: true });
const ff = (args) => { const r = spawnSync("ffmpeg", ["-nostdin", "-loglevel", "error", "-y", ...args]); if (r.status) throw new Error(String(r.stderr)); };
const set = [];
const hard = { de: 10, hi: 3, mr: 3, en: 0 };
for (const lang of ["de", "hi", "mr", "en"]) {
  const clips = manifest.filter((one) => one.lang === lang);
  clips.forEach((clip, index) => {
    const clean = path.join(out, "wav", `${lang}-${clip.id}-clean.wav`);
    ff(["-i", path.join(dir, clip.file), "-af", "loudnorm=I=-26:TP=-3", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", clean]);
    const base = { lang, id: clip.id, seconds: clip.seconds, source: clip.source, reference: clip.reference };
    set.push({ ...base, room: "clean", wav: path.relative(out, clean) });
    if (index < hard[lang]) {
      // The other talker is a clip from the far end of the list, so never one that is itself under test here.
      const other = clips[clips.length - 1 - index];
      const mixed = path.join(out, "wav", `${lang}-${clip.id}-hard.wav`);
      ff(["-i", clean, "-stream_loop", "-1", "-i", path.join(dir, other.file),
        "-f", "lavfi", "-i", "anoisesrc=color=pink:amplitude=0.012:seed=7:sample_rate=16000",
        "-filter_complex", "[1]loudnorm=I=-26:TP=-3,aresample=16000,volume=-7dB[b];[0][b][2]amix=inputs=3:duration=first:normalize=0[m]",
        "-map", "[m]", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", mixed]);
      set.push({ ...base, room: "hard", wav: path.relative(out, mixed) });
    }
  });
}
fs.writeFileSync(path.join(out, "set.json"), JSON.stringify(set, null, 1));
console.log(set.length, "clips", set.reduce((sum, one) => sum + one.seconds, 0).toFixed(0), "s");
