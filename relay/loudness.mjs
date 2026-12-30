// How loud the loudest stretch of a recording is, in dB below full scale (0 is as loud as it gets,
// -91 is digital silence). Takes the 16 kHz mono 16-bit WAV that ffmpeg writes here.
export function loudest(wav, windowSeconds = 0.4, rate = 16000) {
  const start = wav.indexOf("data") + 8;
  if (start < 8) return -Infinity;
  const count = Math.floor((wav.length - start) / 2);
  const size = Math.max(1, Math.min(count, Math.round(windowSeconds * rate)));
  let best = 0;
  for (let at = 0; at + size <= count; at += size) {
    let sum = 0;
    for (let i = at; i < at + size; i++) {
      const sample = wav.readInt16LE(start + i * 2);
      sum += sample * sample;
    }
    best = Math.max(best, sum / size);
  }
  return best ? 10 * Math.log10(best / (32768 * 32768)) : -Infinity;
}
