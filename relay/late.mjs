// Audio that says when it was recorded, and audio that arrives late.
//
// The glasses keep what they hear while the phone is away and hand it over afterwards, so a piece of audio can
// reach the desktop minutes or hours after it was said. Such a piece carries `at`, the time its first sample
// was recorded, and `late=1`. It goes into the day's transcript where it belongs in time; nothing is shown,
// answered or reminded on account of it, because the moment for that has passed.
//
// Kept apart from the relay so the rules can be tested by themselves.

/** The oldest a recorded time may be, and how far ahead of this machine's clock: older or later is not believed. */
export const OLDEST_MS = 30 * 86400000;
export const AHEAD_MS = 2 * 60000;

/**
 * The time a piece says it was recorded, as ISO 8601, or null when it says nothing believable: then the time
 * it arrived is used, as it always was.
 */
export function recordedAt(value, now = Date.now()) {
  if (typeof value !== "string" || !/^\d{4}-\d\d-\d\dT\d\d:\d\d/.test(value)) return null;
  const time = Date.parse(value);
  if (!Number.isFinite(time) || time > now + AHEAD_MS || time < now - OLDEST_MS) return null;
  return new Date(time).toISOString();
}

const when = (segment) => Date.parse(segment.at) || 0;

/** Lines in the order they were said: by time, and by the phone's own piece number where the times are the same. */
export function byTime(a, b) {
  return when(a) - when(b) || (a.seq ?? 0) - (b.seq ?? 0);
}

/**
 * Where the write-ups have got to in a day's lines: the index of the first line not yet looked at.
 * `writtenTo` is the time of the last line that was; `written` is the count from before lines could arrive
 * late, used until a time has been kept.
 */
export function unwrittenFrom(segments, { written = 0, writtenTo = null } = {}) {
  if (!writtenTo) return Math.min(Math.max(written || 0, 0), segments.length);
  const mark = Date.parse(writtenTo);
  let index = 0;
  while (index < segments.length && when(segments[index]) <= mark) index += 1;
  return index;
}

/** Whether a line recorded at `at` falls where the write-ups have already been. */
export function alreadyPassed(at, { writtenTo = null } = {}) {
  return Boolean(writtenTo) && Date.parse(at) <= Date.parse(writtenTo);
}

/**
 * The all-day session a late piece belongs to: the one that was running at `at`, else the last one begun
 * before it within a day, else the one the phone named. `sessions` are `{ id, started, ended, kind }`.
 */
export function sessionAt(at, sessions, named) {
  const time = Date.parse(at);
  const ambient = sessions.filter((m) => m.kind === "ambient" && Number.isFinite(Date.parse(m.started)));
  const began = (m) => Date.parse(m.started);
  const running = ambient.filter((m) => began(m) <= time && (!m.ended || Date.parse(m.ended) >= time))
    .sort((a, b) => began(b) - began(a))[0];
  if (running) return running.id;
  const before = ambient.filter((m) => began(m) <= time && time - began(m) < 86400000).sort((a, b) => began(b) - began(a))[0];
  return before ? before.id : named;
}

/**
 * The written-up conversation a late line belongs in: one cut from the same all-day session whose lines
 * begin and end within `gap` of it. `records` are `{ id, started, ended, heardBy }`. Null when there is none.
 */
export function conversationAt(at, records, session, gap) {
  const time = Date.parse(at);
  const found = records.find((m) => m.heardBy === session && m.ended
    && time >= Date.parse(m.started) - gap && time <= Date.parse(m.ended) + gap);
  return found ? found.id : null;
}
