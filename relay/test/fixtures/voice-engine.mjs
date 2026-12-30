// A stand-in for the voice models, for the tests. A test recording is made of steady levels, a tenth of a
// second at a time: level 0 is silence, level 1000 times N is person N speaking, and 9000 or more is noise
// that is loud but is nobody. A person's voiceprint is a direction of their own.
const BLOCK = 1600;

function levels(wav) {
  const bytes = Buffer.from(wav.buffer, wav.byteOffset, wav.byteLength);
  const start = bytes.indexOf("data") + 8;
  const found = [];
  for (let at = start; at + BLOCK * 2 <= bytes.length; at += BLOCK * 2) found.push(Math.round(bytes.readInt16LE(at + BLOCK) / 1000));
  return found;
}

export function listener() {
  return {
    ready: true,
    async speech(wav) {
      const spans = [];
      levels(wav).forEach((level, i) => {
        if (level < 1 || level >= 9) return;
        const last = spans.at(-1);
        if (last && last.level === level && Math.abs(last.end - i / 10) < 0.01) last.end = (i + 1) / 10;
        else spans.push({ level, start: i / 10, end: (i + 1) / 10 });
      });
      return spans.map((span) => [span.start, span.end]);
    },
    async prints(wav, groups) {
      const heard = levels(wav);
      return groups.map((spans) => {
        const print = new Float32Array(8);
        // A stretch with two people in it comes out as a mixture of both, as it would.
        for (const [from, to] of spans) for (let i = Math.round(from * 10); i < Math.round(to * 10); i += 1) print[heard[i] % 8] += 1;
        return print;
      });
    },
  };
}
