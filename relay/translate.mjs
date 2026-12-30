// Small things live translation turns on, kept apart from the relay so they can be tested by themselves.
import { prompt, rules } from "./shared.mjs";

// Whether a recording is already what everything here works on: a WAV file of 16 kHz, one channel, 16-bit
// samples, with nothing between its header and its sound.
export function plainWav(audio) {
  return audio.length > 44
    && audio.toString("latin1", 0, 4) === "RIFF" && audio.toString("latin1", 8, 16) === "WAVEfmt "
    && audio.readUInt32LE(16) === 16 && audio.readUInt16LE(20) === 1 && audio.readUInt16LE(22) === 1
    && audio.readUInt32LE(24) === 16000 && audio.readUInt16LE(34) === 16
    && audio.toString("latin1", 36, 40) === "data";
}

// The likeliest language, by its two letters, from what Whisper gives as { de: 0.9, en: 0.01, ... }: of those
// in `among`, or of all of them. "" when it gave no such thing.
export function likeliest(probabilities, among = null) {
  let best = "";
  for (const [language, chance] of Object.entries(probabilities && typeof probabilities === "object" ? probabilities : {})) {
    if (among && !among.includes(language)) continue;
    if (typeof chance === "number" && (!best || chance > probabilities[best])) best = language;
  }
  return best;
}

const plain = (text) => String(text || "").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim().split(" ").filter(Boolean);

// Whether what Whisper wrote is mostly the lines it was handed beforehand: four words or more, and most of
// its runs of three words found there. Something really said again comes back the same without those lines.
export function echoes(text, earlier) {
  const words = plain(text);
  if (words.length < 4) return false;
  const before = " " + plain(earlier).join(" ") + " ";
  let found = 0;
  for (let i = 0; i + 3 <= words.length; i += 1) if (before.includes(" " + words.slice(i, i + 3).join(" ") + " ")) found += 1;
  return found >= 0.6 * (words.length - 2);
}

// How a translation is asked for, taken apart and laid out for the glasses, and which language a conversation is
// in, are shared with the phone: ../shared/prompts/rules.mjs.
export const {
  LENS, SAID, TONGUES, TONGUE_KEPT, autoRules, drawable, enoughSaid, pairOf, plainSay, sayCards, sayParsed, sayRules, seenTongue, toldTongue,
  translateMaterial, translateRest, translateRules, wrongTongue,
} = rules;
export const HINT = prompt("said.languageHint");
export const learnTongue = (state, seen, enough, now = Date.now()) => rules.learnTongue(state, seen, enough, now);
