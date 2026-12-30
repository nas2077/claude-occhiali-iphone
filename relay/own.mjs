// Which of a piece of sound may be the wearer's own, by loudness: the glasses' microphone sits on the wearer's
// head, so the wearer's speech is many times louder there than anyone else's, and the glasses mark each 20 ms
// that is that loud. The phone sends the marks with the sound: how many 20 ms the sound runs to, a full stop,
// and a hex digit for each four of them, the earliest in the digit's highest bit, set where it was loud.
// It is a hint (someone close and loud is marked too), so only a sentence marked plainly one way or the other
// is taken on it: mostly marked is the wearer's, hardly marked is not, and anything between is left to the
// voiceprints as before. How much is plain (`OWN`, `ownVerdict`) is shared with the phone: ../shared/prompts/rules.mjs.
import { rules } from "./shared.mjs";

export const { OWN, ownVerdict } = rules;

const FRAME = 0.02;
// Ten minutes of sound; nothing the phone sends is longer.
const MOST = 30000;

// What the phone sent, as { frames, bits } (a byte a frame, 1 where the wearer was speaking), or null when it
// sent nothing or something else.
export function ownMarks(text) {
  const found = /^(\d{1,5})\.([0-9a-f]*)$/i.exec(String(text ?? ""));
  if (!found) return null;
  const frames = Number(found[1]);
  if (!frames || frames > MOST || found[2].length !== Math.ceil(frames / 4)) return null;
  const bits = new Uint8Array(frames);
  for (let at = 0; at < frames; at += 1) bits[at] = (parseInt(found[2][at >> 2], 16) >> (3 - (at & 3))) & 1;
  return { frames, bits };
}

// How much of the sound from `start` to `end` (seconds into it) the wearer said: the frames there, and those
// of them marked. Null without marks, or when none of it lies in what was marked.
export function ownShare(marks, start = 0, end = Infinity) {
  if (!marks) return null;
  const from = Math.max(0, Math.floor((Number.isFinite(start) ? start : 0) / FRAME + 1e-6));
  const to = Math.min(marks.frames, end === Infinity ? marks.frames : Math.ceil(end / FRAME - 1e-6));
  if (!(to > from)) return null;
  let own = 0;
  for (let at = from; at < to; at += 1) own += marks.bits[at];
  return { frames: to - from, own };
}

// What is kept with a sentence: the fraction of its frames marked the wearer's, and how many frames that is of.
export const owned = (share) => (share && share.frames ? { own: Math.round((share.own / share.frames) * 100) / 100, ownOf: share.frames } : {});

// Whether the wearer's voiceprint may be learnt from it: the wearer's, by a wider margin and longer.
export const ownTeaches = (share) =>
  ownVerdict(share) === "wearer" && share.frames >= OWN.teachFrames && share.own / share.frames >= OWN.teach;

// Who said it, given what the voiceprint said (`who`, or null) and the wearer's voice (`wearer`, or null while
// there is none). The wearer's when the marks say so; never the wearer's when they say not, which leaves it
// without a name; and what the voiceprint said when they do not say.
export function ownWho(verdict, who, wearer) {
  if (verdict === "wearer") return wearer || who || null;
  if (verdict === "other" && who?.me) return null;
  return who || null;
}

// For the log: counts, what the voiceprint made of the same stretch, and what the marks make of it. Never words.
export function ownSaid(parts) {
  return parts
    .map((part) => {
      const print = part.who ? (part.who.me ? "wearer" : part.who.known ? "named" : "unnamed") : "nobody";
      return part.own ? `${part.own.own}/${part.own.frames}(${(part.own.own / part.own.frames).toFixed(2)}):${print}>${ownVerdict(part.own)}` : `none:${print}`;
    })
    .join(" ");
}
