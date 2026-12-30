// Looking back through what was heard, for a question the wearer asks about their own past. Nothing here reads
// a file or calls anyone: it is given days, lines and words and says what to hand Claude, so it can be tested
// with made-up days. What the phone does too (times in words, what is to be kept, an answer that fits) is in
// ../shared/prompts/rules.mjs.
import { rules } from "./shared.mjs";

export const { ANSWER_MAX, fitAnswer, isCapture, withoutAsides } = rules;
const { stamp } = rules;

// When something was said, when something falls due, and the time and the days around it, in words.
export const shortWhen = (iso, now = Date.now()) => rules.shortWhen(iso, now);
export const dueSaid = (iso, now = Date.now()) => rules.dueSaid(iso, now);
export const nowWords = (now = new Date()) => rules.nowWords(now);

const STOP = new Set(("a an and are as at be but by did do does for from had has have he her him his how i if in is it its me my " +
  "of on or our she so than that the their them then there they this to us was we were what when where which who whom why " +
  "will with would you your about said say says tell told again remember recall yesterday today tomorrow morning " +
  "afternoon evening night week last ago earlier just").split(" "));

// The words of a question worth looking for, for when Claude names none.
export function wordsOf(question) {
  return clip(String(question ?? "").split(/[^\p{L}\p{N}'-]+/u).filter((word) => !STOP.has(word.toLowerCase())));
}

function clip(words) {
  const seen = new Set();
  for (const raw of Array.isArray(words) ? words : []) {
    const word = String(raw ?? "").toLowerCase().replace(/[^\p{L}\p{N}'\- ]+/gu, " ").replace(/\s+/g, " ").trim();
    if (word.length >= 2 && word.length <= 40) seen.add(word);
    if (seen.size >= 12) break;
  }
  return [...seen];
}

const escaped = (word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

// One day's write-up as a few lines of text. `label` is the day as the wearer would say it; `whens` collects
// each time written out, against the moment it stands for.
export function digestText(digest, label, { max = 2600, now = Date.now(), whens = new Map() } = {}) {
  const row = (title, items, write) => {
    const made = (Array.isArray(items) ? items : []).map(write).filter(Boolean);
    return made.length ? `${title}: ${made.join("; ")}` : "";
  };
  const extra = (...parts) => {
    const said = parts.filter(Boolean).join("; ");
    return said ? ` (${said})` : "";
  };
  const lines = [
    `== ${label} (${digest.day})${digest.headline ? ": " + digest.headline : ""} ==`,
    digest.brief || "",
    row("Working on", digest.working, (one) => one.what && `${one.what}${one.state ? " — " + one.state : ""}`),
    row("Necessary next", digest.necessary, (one) => one.what && one.what + extra(one.why, one.when)),
    row("The wearer's to do", digest.mine, (one) => one.task && one.task + extra(one.due && "due " + one.due, one.from && "from " + one.from)),
    row("Others said they would", digest.others, (one) => one.task && `${one.who || "someone"}: ${one.task}` + extra(one.due && "due " + one.due)),
    row("Worth finding again", digest.highlights, (one) => one.text && `[${one.kind || "note"}] ${one.text}`),
    row("People", digest.people, (one) => one.name && `${one.name}${one.note ? " — " + one.note : ""}`),
    row("Threads", digest.threads, (one) => one.title && `${one.title}${one.state ? " — " + one.state : ""}`),
    row("Moments", digest.moments, (one) => {
      if (!one.title) return "";
      const at = /^\d\d:\d\d$/.test(one.time || "") ? new Date(`${digest.day}T${one.time}:00`) : null;
      const when = at && !Number.isNaN(at.getTime()) ? shortWhen(at, now) : "";
      if (when) whens.set(when, stamp(at));
      return `${when ? `[${when}] ` : ""}${one.title}${one.gist ? ": " + one.gist : ""}`;
    }),
  ].filter(Boolean).join("\n");
  return lines.length > max ? lines.slice(0, max - 1) + "…" : lines;
}

// The lines of `sessions` that carry any of `words`, best first, each with the two lines before it and the
// one after, written in the order they were said. A session is { title, lines: [{ at, text }] } with `text`
// already carrying who spoke. Returns the text, how many lines matched, and adds to `whens` as digestText does.
export function findLines(sessions, words, { max = 10000, now = Date.now(), whens = new Map(), most = 40 } = {}) {
  const wanted = clip(words).map((word) => ({
    word,
    // A short word must stand alone ("ten" is not in "often"); a longer one may be the start of another.
    test: new RegExp(word.length <= 3 ? `(?<![\\p{L}\\p{N}])${escaped(word)}(?![\\p{L}\\p{N}])` : `(?<![\\p{L}\\p{N}])${escaped(word)}`, "iu"),
  }));
  if (!wanted.length) return { text: "", hits: 0 };
  const found = [];
  sessions.forEach((session, s) => session.lines.forEach((line, l) => {
    const score = wanted.filter(({ test }) => test.test(line.text)).length;
    if (score) found.push({ s, l, score, at: Date.parse(line.at) || 0 });
  }));
  found.sort((a, b) => b.score - a.score || b.at - a.at);
  const show = sessions.map(() => new Set());
  let size = 0;
  let hits = 0;
  for (const hit of found.slice(0, most)) {
    const lines = sessions[hit.s].lines;
    const around = [];
    for (let l = Math.max(0, hit.l - 2); l <= Math.min(lines.length - 1, hit.l + 1); l += 1) if (!show[hit.s].has(l)) around.push(l);
    const cost = around.reduce((sum, l) => sum + lines[l].text.length + 16, 0);
    if (size + cost > max) break;
    for (const l of around) show[hit.s].add(l);
    size += cost;
    hits += 1;
  }
  return { text: written(sessions, show, now, whens), hits };
}

// The last of each session's lines, up to `max` characters in all, for a day nobody has written up yet.
export function lastLines(sessions, { max = 6000, now = Date.now(), whens = new Map() } = {}) {
  const show = sessions.map(() => new Set());
  let size = 0;
  for (let s = sessions.length - 1; s >= 0 && size < max; s -= 1) {
    for (let l = sessions[s].lines.length - 1; l >= 0; l -= 1) {
      const cost = sessions[s].lines[l].text.length + 16;
      if (size + cost > max) break;
      show[s].add(l);
      size += cost;
    }
  }
  return written(sessions, show, now, whens);
}

function written(sessions, show, now, whens) {
  const parts = [];
  sessions.forEach((session, s) => {
    const picked = [...show[s]].sort((a, b) => a - b);
    if (!picked.length) return;
    parts.push(`-- ${session.title} --`);
    picked.forEach((l, index) => {
      if (index && l !== picked[index - 1] + 1) parts.push("…");
      const line = session.lines[l];
      const when = shortWhen(line.at, now);
      whens.set(when, stamp(line.at));
      parts.push(`[${when}] ${line.text}`);
    });
  });
  return parts.join("\n");
}

// The moment an answer says it is from: the last time written in it that the material carried, or "".
export function whenOf(answer, whens) {
  let best = "";
  let at = -1;
  for (const [label, iso] of whens) {
    const found = answer.lastIndexOf(label);
    if (found > at) [best, at] = [iso, found];
  }
  return best;
}
