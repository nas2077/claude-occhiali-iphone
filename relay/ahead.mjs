// What is brought up before the wearer asks: the morning briefing, a nudge about something promised and not
// done, and a card before a meeting. Nothing here reads a file or calls anyone: it is given days, to-dos and
// write-ups and says what follows from them, so it can be tested with made-up days.

import crypto from "node:crypto";
import { fitCard } from "./cards.mjs";

export const LINE_MAX = 120; // bytes: one line of the glasses' Live page holds this many

// A line that fits the lens: at most `max` bytes, cut where a reader would pause.
export function fitLine(text, max = LINE_MAX) {
  let line = fitCard(text, max);
  for (let room = max - 1; Buffer.byteLength(line) > max && room > 0; room -= 1) line = fitCard(line, room);
  return line;
}

const SMALL = new Set(("the and for with from that this then them they their there have has had will would should could " +
  "can about into over back out off not you your his her our its are was were been being get got let need needs " +
  "must make sure some any all also just still more").split(" "));
// Words a calendar entry has whatever it is about.
const MEETING = new Set(("meeting meet sync weekly daily monthly call catch catchup check checkin review standup stand " +
  "session chat discussion discuss time block hold team zoom teams google video").split(" "));

// The words of a line that say what it is about, without endings that differ from one telling to the next.
export function wordsIn(text, skip = SMALL) {
  const words = String(text || "").toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "").match(/[a-z0-9]+/g) || [];
  return new Set(words.filter((word) => word.length > 2 && !skip.has(word)).map((word) => word.replace(/(?:es|s)$/, "")));
}

// Whether two lines are the same job told twice: most of the shorter one's words are in the other.
export function sameJob(a, b) {
  const one = wordsIn(a), other = wordsIn(b);
  if (!one.size || !other.size) return String(a || "").trim().toLowerCase() === String(b || "").trim().toLowerCase();
  const [few, many] = one.size <= other.size ? [one, other] : [other, one];
  const shared = [...few].filter((word) => many.has(word)).length;
  if (few.size === 1) return shared === 1 && many.size <= 2;
  return shared >= 2 && shared / few.size >= 0.6;
}

export const promiseId = (day, text) =>
  crypto.createHash("sha1").update(`${day}\n${String(text).trim().toLowerCase()}`).digest("hex").slice(0, 12);

const dayStart = (day) => new Date(day + "T00:00:00").getTime();

// What the wearer took on and has not done: from `days` (write-ups, newest first), whatever is theirs or
// necessary, said a whole day and 24 hours ago or more, with no to-do ticked off for it since and not
// answered already. `done` is [{ title, at }], `settled` is { id: { action, at, text } }. Something told
// again on a later day is one promise, open since the first telling.
export function openPromises(days, { done = [], settled = {}, now = Date.now(), most = 3 } = {}) {
  const answered = Object.values(settled).filter((one) =>
    one.action === "done" || one.action === "drop" || (one.action === "later" && now - Date.parse(one.at) < 86400000));
  const found = [];
  for (const memory of days) {
    const said = dayStart(memory.day);
    if (Number.isNaN(said) || now < said + 2 * 86400000) continue;
    const names = [...(memory.people || []).map((one) => one.name), ...(memory.others || []).map((one) => one.who)]
      .map((name) => String(name || "").trim()).filter(Boolean);
    const items = [
      ...(memory.mine || []).map((item) => ({ text: item.task, from: item.from })),
      ...(memory.necessary || []).map((item) => ({ text: item.what, from: "" })),
    ];
    for (const item of items) {
      const text = String(item.text || "").replace(/\s+/g, " ").trim();
      if (!text) continue;
      if (done.some((one) => Date.parse(one.at) >= said && sameJob(one.title, text))) continue;
      if (answered.some((one) => sameJob(one.text, text))) continue;
      const since = new Date(said).toISOString();
      const earlier = found.find((one) => sameJob(one.text, text));
      if (earlier) {
        if (since < earlier.since) earlier.since = since;
        continue;
      }
      const who = names.find((name) => name.toLowerCase() === String(item.from || "").trim().toLowerCase());
      found.push({ id: promiseId(memory.day, text), text, since, ...(who ? { who } : {}) });
    }
  }
  return found.slice(0, most);
}

const section = (text, name) =>
  ((String(text || "").split(new RegExp("^##\\s*" + name + "\\s*$", "mi"))[1] || "").split(/^##\s/m)[0] || "")
    .replace(/[*_`>#]/g, "").replace(/\s+/g, " ").trim();

// What was kept that bears on a meeting about to start: the lines of `days` (write-ups, newest first) and the
// write-ups of `meetings` ({ title, started, summary }, newest first) that name one of `people` or carry the
// words of `title`. A title that says nothing ("Weekly sync") is matched by its people alone. Returns the
// text and how many lines it has: none when nothing was kept about it.
export function prepMaterial(title, people, days, meetings, { max = 12000 } = {}) {
  const wanted = [...wordsIn(title, new Set([...SMALL, ...MEETING]))];
  const need = Math.min(2, wanted.length);
  const names = [...new Set((people || []).flatMap((name) => {
    const whole = String(name || "").replace(/\s+/g, " ").trim().toLowerCase();
    if (!whole || whole.includes("@")) return [];
    return [whole, whole.split(" ")[0]].filter((part) => part.length > 2);
  }))];
  const about = (text) => {
    const low = String(text || "").toLowerCase();
    if (names.some((name) => new RegExp(`(^|[^a-z])${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}([^a-z]|$)`).test(low))) return true;
    if (!need) return false;
    const words = wordsIn(text);
    return wanted.filter((word) => words.has(word)).length >= need;
  };
  const lines = [];
  for (const memory of days) {
    const rows = [
      ...(memory.highlights || []).map((item) => `${item.kind}: ${item.text}`),
      ...(memory.mine || []).map((item) => `the wearer took on: ${item.task}${item.due ? ` (due ${item.due})` : ""}${item.from ? `, from ${item.from}` : ""}`),
      ...(memory.necessary || []).map((item) => `necessary: ${item.what}${item.when ? ` (${item.when})` : ""}${item.why ? `, because ${item.why}` : ""}`),
      ...(memory.others || []).map((item) => `${item.who} said they would: ${item.task}${item.due ? ` (due ${item.due})` : ""}`),
      ...(memory.threads || []).map((item) => `subject: ${item.title}, ${item.state}`),
      ...(memory.people || []).map((item) => `${item.name}: ${item.note}`),
      ...(memory.moments || []).map((item) => `${item.time} ${item.title}: ${item.gist}`),
    ];
    for (const row of rows) if (about(row)) lines.push(`[${memory.day}] ${row}`);
  }
  let written = 0;
  for (const meeting of meetings) {
    if (written >= 3) break;
    if (!about(meeting.title) && !about(meeting.summary)) continue;
    const parts = ["Summary", "Decisions", "Action items"].map((name) => [name, section(meeting.summary, name).slice(0, 600)]).filter(([, body]) => body);
    if (!parts.length) continue;
    written += 1;
    lines.push(`[${String(meeting.started).slice(0, 10)}] a meeting written up, "${meeting.title}": ` + parts.map(([name, body]) => `${name}: ${body}`).join(" "));
  }
  return { text: lines.join("\n").slice(0, max), lines: lines.length };
}
