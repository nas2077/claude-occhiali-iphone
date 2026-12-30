import assert from "node:assert/strict";
import test from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { OWN, ownMarks, ownSaid, ownShare, ownTeaches, ownVerdict, ownWho, owned } from "../own.mjs";
import { Voices, attribute, MAX_CENTROIDS, OWN_CLIPS, OWN_NAME } from "../voices.mjs";

test("what the phone sends is a bit for each 20 ms, the earliest highest", () => {
  const marks = ownMarks("5.88");
  assert.deepEqual([marks.frames, [...marks.bits]], [5, [1, 0, 0, 0, 1]]);
  assert.deepEqual([...ownMarks("9.0f8").bits], [0, 0, 0, 0, 1, 1, 1, 1, 1]);
});

test("anything else is not marks", () => {
  for (const bad of [null, undefined, "", "5", "5.8", "5.888", "0.", "5.8g", "-5.88", "99999999.0", "5.88;drop"]) {
    assert.equal(ownMarks(bad), null, String(bad));
  }
});

test("a sentence's share is the frames it covers, and those of them marked", () => {
  // Two seconds: the wearer in the second half second and the last half second.
  const bits = Array.from({ length: 100 }, (_, n) => ((n >= 25 && n < 50) || n >= 75 ? 1 : 0));
  let hex = "";
  for (let at = 0; at < 100; at += 4) hex += (bits[at] * 8 + bits[at + 1] * 4 + bits[at + 2] * 2 + bits[at + 3]).toString(16);
  const marks = ownMarks("100." + hex);
  assert.deepEqual(ownShare(marks), { frames: 100, own: 50 });
  assert.deepEqual(ownShare(marks, 0.5, 1), { frames: 25, own: 25 });
  assert.deepEqual(ownShare(marks, 0, 0.48), { frames: 24, own: 0 });
  assert.deepEqual(ownShare(marks, 1.49, 2.5), { frames: 26, own: 25 });
  // Outside what was marked there is nothing to say.
  assert.equal(ownShare(marks, 2, 3), null);
  assert.equal(ownShare(null, 0, 1), null);
  assert.deepEqual(owned(ownShare(marks, 0.5, 1)), { own: 1, ownOf: 25 });
  assert.deepEqual(owned(ownShare(marks)), { own: 0.5, ownOf: 100 });
  assert.deepEqual(owned(ownShare(marks, 0.4, 0.7)), { own: 0.67, ownOf: 15 });
  assert.deepEqual(owned(null), {});
});

test("the log line has counts and what the voiceprint said, and no words", () => {
  const parts = [
    { text: "secret words", who: { id: "a", name: "Sam", known: true, me: true }, own: { frames: 50, own: 45 } },
    { text: "more of them", who: { id: "b", name: "Kim", known: true }, own: { frames: 40, own: 2 } },
    { text: "and more", who: { id: "c", name: "Voice 3" }, own: null },
    { text: "the last", who: null, own: { frames: 10, own: 0 } },
  ];
  const line = ownSaid(parts);
  assert.equal(line, "45/50(0.90):wearer>wearer 2/40(0.05):named>unsure none:unnamed 0/10(0.00):nobody>unsure");
  for (const word of ["secret", "Sam", "Kim", "Voice"]) assert.ok(!line.includes(word));
});

test("a piece's parts say where in it they lie when asked, and are as before when not", () => {
  const sam = { id: "a", name: "Sam" };
  const turns = [{ start: 0, end: 1, who: sam }, { start: 1, end: 2, who: null }];
  const segments = [{
    start: 0, end: 2, text: " one two three four",
    words: [
      { start: 0.1, end: 0.4, text: " one" }, { start: 0.5, end: 0.9, text: " two" },
      { start: 1.1, end: 1.4, text: " three" }, { start: 1.5, end: 1.9, text: " four" },
    ],
  }];
  assert.deepEqual(attribute("one two three four", segments, turns), [{ text: "one two", who: sam }, { text: "three four", who: null }]);
  assert.deepEqual(attribute("one two three four", segments, turns, { timed: true }), [
    { text: "one two", who: sam, start: 0.1, end: 0.9 }, { text: "three four", who: null, start: 1.1, end: 1.9 },
  ]);
  // Nothing timed to go by: the whole piece.
  assert.deepEqual(attribute("all of it", [], turns, { timed: true }), [{ text: "all of it", who: null, start: 0, end: Infinity }]);
  // The wearer in the first second by the glasses, as by the voices.
  const marks = ownMarks("100." + "f".repeat(12) + "8" + "0".repeat(12));
  const shares = attribute("one two three four", segments, turns, { timed: true }).map((part) => owned(ownShare(marks, part.start, part.end)));
  assert.deepEqual(shares, [{ own: 1, ownOf: 40 }, { own: 0, ownOf: 40 }]);
});

test("a sentence is the wearer's when half of it is marked, somebody else's when hardly any is, and only from a second up", () => {
  const share = (own, frames) => ({ own, frames });
  assert.equal(ownVerdict(share(25, 50)), "wearer");
  assert.equal(ownVerdict(share(120, 146)), "wearer");
  assert.equal(ownVerdict(share(24, 50)), "unsure");
  assert.equal(ownVerdict(share(0, 146)), "other");
  assert.equal(ownVerdict(share(4, 50)), "other");
  assert.equal(ownVerdict(share(5, 50)), "unsure");
  assert.equal(ownVerdict(share(40, 100)), "unsure");
  // Under a second says nothing either way.
  assert.equal(ownVerdict(share(49, 49)), "unsure");
  assert.equal(ownVerdict(share(0, 49)), "unsure");
  assert.equal(ownVerdict(null), "unsure");
  assert.equal(ownVerdict(undefined), "unsure");
  assert.deepEqual([OWN.wearer, OWN.other, OWN.frames, OWN.teach, OWN.teachFrames], [0.5, 0.08, 50, 0.6, 150]);
  // Learnt from only when longer and plainer still.
  assert.equal(ownTeaches(share(90, 150)), true);
  assert.equal(ownTeaches(share(89, 150)), false);
  assert.equal(ownTeaches(share(149, 149)), false);
  assert.equal(ownTeaches(share(0, 300)), false);
  assert.equal(ownTeaches(null), false);
});

test("the marks decide who spoke only when they are plain", () => {
  const me = { id: "aaaaaaaa", name: "Me", known: true, me: true };
  const kim = { id: "bbbbbbbb", name: "Kim", known: true, me: false };
  // The wearer's, whatever the voiceprint made of it.
  for (const said of [null, kim, me]) assert.equal(ownWho("wearer", said, me), me);
  // Not the wearer's: the voiceprint's other answer stands, and its "the wearer" is left without a name.
  assert.equal(ownWho("other", me, me), null);
  assert.equal(ownWho("other", kim, me), kim);
  assert.equal(ownWho("other", null, me), null);
  // Unsure is as it was before there were marks.
  for (const said of [null, kim, me]) assert.equal(ownWho("unsure", said, me), said);
  // With no wearer's voice yet there is nobody to give it to.
  assert.equal(ownWho("wearer", kim, null), kim);
  assert.equal(ownWho("wearer", null, null), null);
});

test("the wearer's voice is learnt from their plainest sentences, up to a limit and never from somebody else's", () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-own-test-"));
  try {
    const print = (who, like = 1, off = 0) => {
      const vector = new Array(64).fill(0);
      vector[who] = like;
      vector[32 + who + off] = Math.sqrt(1 - like * like);
      return vector;
    };
    const voices = new Voices(path.join(folder, "voices.json"));
    assert.equal(voices.wearer(), null);
    assert.equal(voices.learnOwn(print(1), 1), "short");
    assert.equal(voices.wearer(), null);
    // The first sentence makes the voice; it is then known by its voiceprint alone.
    assert.equal(voices.learnOwn(print(1), 4), "");
    const me = voices.wearer();
    assert.deepEqual([me.name, me.known, me.me], [OWN_NAME, true, true]);
    assert.equal(voices.identify(print(1, 0.8, 3), 4, { learn: false }).id, me.id);
    // Nothing like the voice so far is somebody loud and close, not the wearer.
    assert.equal(voices.learnOwn(print(2), 4), "unlike");
    // Nor is a voice that is plainly another named person's.
    voices.enrol({ name: "Kim" }, [print(3), print(3, 0.95)], 12);
    assert.equal(voices.learnOwn(print(3, 0.9, 1), 4), "another");
    assert.equal(voices.wearer().id, me.id);
    // Only so many sentences, however many come, and never more centroids than anyone has.
    const taken = [];
    for (let n = 0; n < OWN_CLIPS + 20; n += 1) taken.push(voices.learnOwn(print(1, 0.5 + (n % 5) / 10, n % 7), 4));
    assert.equal(taken.filter((why) => why === "").length, OWN_CLIPS - 1);
    assert.deepEqual([...new Set(taken.slice(OWN_CLIPS - 1))], ["full"]);
    const kept = voices.people.find((one) => one.id === me.id);
    assert.equal(kept.own, OWN_CLIPS);
    assert.equal(kept.clips, OWN_CLIPS);
    assert.ok(kept.centroids.length <= MAX_CENTROIDS);
    assert.equal(kept.centroids.length, kept.weights.length);
    const before = JSON.stringify(kept.centroids);
    assert.equal(voices.learnOwn(print(1), 4), "full");
    assert.equal(JSON.stringify(kept.centroids), before);
    // What the phone is shown has no voiceprint in it, and the count is kept across a restart.
    assert.deepEqual(Object.keys(voices.list()[0]).sort(), ["clips", "id", "known", "lastHeard", "me", "name", "seconds"]);
    voices.save();
    assert.equal(new Voices(voices.file).learnOwn(print(1), 4), "full");
    // A wearer who already has a voice keeps its name, and a voice called the same is left alone.
    const named = new Voices(path.join(folder, "named.json"));
    named.enrol({ name: "Sam", me: true }, [print(1), print(1, 0.95)], 12);
    assert.equal(named.learnOwn(print(1, 0.9, 2), 4), "");
    assert.equal(named.wearer().name, "Sam");
    assert.equal(named.people.length, 1);
    // A wearer's voice made from loudness alone was named by nobody, so what is remembered does not narrow
    // to named voices; once the wearer names it, it counts as named. Kept across a restart.
    const alone = new Voices(path.join(folder, "alone.json"));
    assert.equal(alone.learnOwn(print(1), 4), "");
    assert.equal(alone.anyKnown(), false);
    alone.save();
    const again = new Voices(alone.file);
    assert.equal(again.anyKnown(), false);
    assert.equal(again.wearer().name, OWN_NAME);
    again.rename(again.people[0], "Sam");
    assert.equal(again.anyKnown(), true);
    const taken2 = new Voices(path.join(folder, "taken.json"));
    taken2.enrol({ name: OWN_NAME }, [print(4), print(4, 0.95)], 12);
    assert.equal(taken2.learnOwn(print(1), 4), "name");
    assert.equal(taken2.wearer(), null);
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
