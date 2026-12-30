import assert from "node:assert/strict";
import { test } from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  Voices, attribute, chunks, cosine, listener, turnsIn, unit, windows,
  JOIN, MATCH, MAX_CENTROIDS, MAX_UNKNOWN, MIN_SPEECH, NEW_BELOW, RECUR,
} from "../voices.mjs";

const folder = fs.mkdtempSync(path.join(os.tmpdir(), "glasses-voices-test-"));
let files = 0;
const store = () => new Voices(path.join(folder, `voices-${(files += 1)}.json`));
test.after(() => fs.rmSync(folder, { recursive: true, force: true }));

// A voiceprint that is `like` (a cosine) the one for person `who`, and unlike everybody else's.
function print(who, like = 1, off = 0) {
  const vector = new Array(64).fill(0);
  vector[who] = like;
  vector[32 + who + off] = Math.sqrt(1 - like * like);
  return vector;
}
const sam = () => [print(1), print(1, 0.95)];

test("someone enrolled is recognised, and what is kept never shows the voiceprint", () => {
  const voices = store();
  const { person } = voices.enrol({ name: "Sam" }, sam(), 12);
  assert.equal(person.known, true);
  const who = voices.identify(print(1, 0.8, 3), 4);
  assert.equal(who.name, "Sam");
  assert.ok(who.score > 0.75);
  const shown = voices.list();
  assert.deepEqual(Object.keys(shown[0]).sort(), ["clips", "id", "known", "lastHeard", "me", "name", "seconds"]);
  assert.equal(shown[0].clips, 2);
  assert.equal(shown[0].seconds, 16);
});

test("a voice is named only when it is clearly that person: not below the line, not between two people, not from a moment of speech", () => {
  const voices = store();
  voices.enrol({ name: "Sam" }, sam(), 12);
  voices.enrol({ name: "Dana" }, [print(2)], 12);
  assert.equal(voices.identify(print(1, MATCH - 0.03, 3), 5), null);
  assert.equal(voices.identify(print(1, MATCH + 0.03, 3), 5).name, "Sam");
  // As like Dana as like Sam: nobody.
  const between = unit(print(1).map((value, i) => value + print(2)[i]));
  assert.ok(cosine(between, unit(print(1))) > MATCH);
  assert.equal(voices.identify(between, 5), null);
  assert.equal(voices.identify(print(1), MIN_SPEECH - 0.2), null);
  assert.equal(voices.identify(null, 5), null);
  // None of those started an unnamed voice: each was too like somebody already here.
  assert.equal(voices.people.length, 2);
});

test("a voice nobody has named gets a number once it has come back, and keeps what it said when it is named", () => {
  const voices = store();
  voices.enrol({ name: "Sam" }, sam(), 12);
  assert.equal(voices.identify(print(5), 4), null);
  assert.equal(voices.identify(print(5, 0.9, 1), 4), null);
  assert.deepEqual(voices.list().map((voice) => voice.name), ["Sam"]);
  const third = voices.identify(print(5, 0.9, 2), 4);
  assert.equal(RECUR, 3);
  assert.equal(third.name, "Voice 1");
  assert.equal(third.known, false);
  // Somebody else, less like the first than it takes to be the same voice, is a second one.
  for (let i = 0; i < 3; i += 1) voices.identify(print(6, 0.95, i), 4);
  assert.deepEqual(voices.list().map((voice) => voice.name).sort(), ["Sam", "Voice 1", "Voice 2"]);
  assert.equal(voices.list()[0].name, "Sam");
  // Too short to start keeping track of, and too unsure to join: neither changes anything.
  voices.identify(print(7), 2);
  voices.identify(print(5, (JOIN + NEW_BELOW) / 2, 9), 4);
  assert.equal(voices.people.length, 3);
  const { person, relabel } = voices.update(third.id, { name: "Priya" });
  assert.equal(relabel, third.id);
  assert.equal(person.known, true);
  assert.equal(person.clips, 3);
  assert.equal(voices.identify(print(5), 4).name, "Priya");
});

test("only one voice is the wearer's, and names are not shared", () => {
  const voices = store();
  const first = voices.enrol({ name: "Andrew", me: true }, [print(1)], 10).person;
  const second = voices.enrol({ name: "Sam", me: true }, [print(2)], 10).person;
  assert.deepEqual(voices.list().filter((voice) => voice.me).map((voice) => voice.name), ["Sam"]);
  voices.update(first.id, { me: true });
  assert.deepEqual(voices.list().filter((voice) => voice.me).map((voice) => voice.name), ["Andrew"]);
  assert.equal(voices.label(first.id), "Andrew (the wearer)");
  assert.equal(voices.label(second.id), "Sam");
  assert.equal(voices.label("00000000", "Old name"), "Old name");
  assert.throws(() => voices.update(second.id, { name: "andrew" }), { status: 409 });
  assert.throws(() => voices.update(second.id, { name: "" }), { status: 400 });
  // Enrolling under a name already there adds to that person.
  assert.equal(voices.enrol({ name: "sam" }, [print(2, 0.9)], 10).person.id, second.id);
  assert.equal(voices.people.length, 2);
});

test("enrolling needs enough speech and one voice", () => {
  const voices = store();
  assert.throws(() => voices.enrol({ name: "Sam" }, [print(1)], 3), { status: 400 });
  assert.throws(() => voices.enrol({ name: "Sam" }, [], 30), { status: 400 });
  assert.throws(() => voices.enrol({ name: "Sam" }, [print(1), print(2)], 12), { status: 400, message: /more than one person/ });
  assert.throws(() => voices.enrol({}, [print(1)], 12), { status: 400 });
  assert.throws(() => voices.enrol({ id: "0123abcd" }, [print(1)], 12), { status: 404 });
  assert.equal(voices.people.length, 0);
});

test("enrolling somebody who was an unnamed voice takes that voice's history with it", () => {
  const voices = store();
  for (let i = 0; i < 3; i += 1) voices.identify(print(4, 0.95, i), 4);
  const unnamed = voices.list()[0];
  assert.equal(unnamed.name, "Voice 1");
  const { person, folded } = voices.enrol({ name: "Dana" }, [print(4)], 10);
  assert.deepEqual(folded, [unnamed.id]);
  assert.equal(person.clips, 4);
  assert.deepEqual(voices.list().map((voice) => voice.name), ["Dana"]);
});

test("folding one voice into another keeps both sets of clips, and a deleted voice is forgotten", () => {
  const voices = store();
  const sam = voices.enrol({ name: "Sam" }, [print(1)], 10).person;
  const also = voices.enrol({ name: "Sam on the phone", me: true }, [print(2)], 20).person;
  const { person, relabel } = voices.update(also.id, { mergeInto: sam.id });
  assert.equal(person.id, sam.id);
  assert.equal(relabel, also.id);
  assert.equal(person.seconds, 30);
  assert.equal(person.centroids.length, 2);
  assert.equal(person.me, true);
  assert.equal(voices.identify(print(2), 4).name, "Sam");
  assert.throws(() => voices.update(sam.id, { mergeInto: sam.id }), { status: 400 });
  assert.throws(() => voices.update(sam.id, { mergeInto: also.id }), { status: 404 });
  voices.remove(sam.id);
  assert.throws(() => voices.remove(sam.id), { status: 404 });
  assert.equal(voices.identify(print(1), 4, { learn: false }), null);
});

test("neither the unnamed voices nor one person's profile grow without end", () => {
  const voices = store();
  let tick = 0;
  voices.now = () => new Date(Date.UTC(2026, 0, 1, 0, 0, (tick += 1)));
  // A numbered voice, heard first of all.
  for (let i = 0; i < 3; i += 1) voices.identify(print(1, 0.95, i), 4);
  // 31 directions are free to be new voices in (2 to 31, and the far side of the first).
  const stranger = (n) => { const vector = new Array(200).fill(0); vector[70 + n] = 1; return vector; };
  for (let n = 0; n < MAX_UNKNOWN + 15; n += 1) voices.identify(stranger(n), 4);
  assert.equal(voices.people.length, MAX_UNKNOWN);
  // The numbered one outlives the ones heard once, old as it is.
  assert.deepEqual(voices.list().map((voice) => voice.name), ["Voice 1"]);
  const person = voices.enrol({ name: "Sam" }, [stranger(100)], 10).person;
  for (let n = 101; n < 101 + MAX_CENTROIDS + 4; n += 1) voices.enrol({ id: person.id }, [stranger(n)], 10);
  assert.equal(person.centroids.length, MAX_CENTROIDS);
  assert.equal(person.weights.length, MAX_CENTROIDS);
});

test("a sure match sharpens the profile, and an unsure one leaves it alone", () => {
  const voices = store();
  const person = voices.enrol({ name: "Sam" }, [print(1)], 10).person;
  const before = [...person.centroids[0]];
  voices.identify(print(1, 0.6, 2), 5);
  assert.deepEqual(person.centroids[0], before);
  voices.identify(print(1, 0.8, 2), 5);
  assert.notDeepEqual(person.centroids[0], before);
  assert.ok(Math.abs(cosine(person.centroids[0], person.centroids[0]) - 1) < 1e-9);
  // Asked without learning, nothing moves.
  const clips = person.clips;
  voices.identify(print(1), 5, { learn: false });
  assert.equal(person.clips, clips);
});

test("the file is private, written whole, and read back the same", () => {
  const voices = store();
  voices.enrol({ name: "Sam", me: true }, sam(), 12);
  for (let i = 0; i < 3; i += 1) voices.identify(print(5, 0.95, i), 4);
  voices.save();
  assert.equal(fs.statSync(voices.file).mode & 0o777, 0o600);
  assert.equal(fs.existsSync(voices.file + ".tmp"), false);
  const again = new Voices(voices.file);
  assert.deepEqual(again.list(), voices.list());
  assert.equal(again.identify(print(1), 4).name, "Sam");
  assert.equal(again.next, 2);
  // A file that cannot be read is an empty store, not a crash.
  fs.writeFileSync(voices.file, "{ not json");
  assert.deepEqual(new Voices(voices.file).list(), []);
});

test("speech is cut into pieces to enrol from, and long stretches into windows", () => {
  const groups = chunks([[0, 4], [5, 14], [16, 17]]);
  const seconds = (group) => group.reduce((sum, [from, to]) => sum + to - from, 0);
  assert.deepEqual(groups.map((group) => Math.round(seconds(group))), [6, 8]);
  assert.equal(chunks([[0, 2]]).length, 1);
  assert.deepEqual(chunks([]), []);
  assert.deepEqual(windows([[0, 3], [4, 13]]), [[0, 3], [4, 7], [7, 10], [10, 13]]);
  // Short phrases a breath apart are one turn; a long stretch is several; a real pause starts a new one.
  assert.deepEqual(turnsIn([[0, 1.4], [1.8, 2.9], [3.2, 4], [6, 7], [7.3, 16.3]]), [
    [[0, 1.4], [1.8, 2.9], [3.2, 4]], [[6, 7]], [[7.3, 11.8]], [[11.8, 16.3]],
  ]);
});

test("each stretch of words goes to the voice that was talking then", () => {
  const sam = { id: "aaaaaaaa", name: "Sam" };
  const dana = { id: "bbbbbbbb", name: "Dana" };
  const turns = [{ start: 0, end: 4, who: sam }, { start: 4, end: 8, who: sam }, { start: 8.5, end: 12, who: dana }, { start: 12, end: 14, who: null }];
  const segments = [
    { start: 0, end: 3, text: "one" }, { start: 3, end: 8.2, text: "two" }, { start: 8.2, end: 11.5, text: "three" },
    { start: 11.5, end: 14, text: "four" }, { start: 14.5, end: 15, text: "five" }, { start: 2, end: 3, text: "" },
    // Half one person and half the other: nobody's.
    { start: 6, end: 11, text: "six" },
  ];
  assert.deepEqual(attribute("one two three four five six", segments, turns), [
    { text: "one two", who: sam }, { text: "three", who: dana }, { text: "four five six", who: null },
  ]);
  // With the words timed, one long segment is divided where the voice changes, and a word in a pause goes
  // with the turn beside it.
  const word = (start, end, text) => ({ start, end, text });
  const long = [{
    start: 0, end: 14, text: "Shall we go? Yes, let's. Mm.",
    words: [word(0.2, 1, " Shall"), word(1, 2, " we"), word(2, 7.5, " go"), word(7.5, 7.5, "?"), word(8.2, 8.4, " Yes"), word(8.6, 9, ","),
      word(9, 10, " let"), word(10, 11, "'s"), word(11, 11, "."), word(12.5, 13, " Mm"), word(13, 13, ".")],
  }];
  assert.deepEqual(attribute("Shall we go? Yes, let's. Mm.", long, turns), [
    { text: "Shall we go?", who: sam }, { text: "Yes, let's.", who: dana }, { text: "Mm.", who: null },
  ]);
  // Without times: a name only when one voice did nearly all the talking.
  assert.deepEqual(attribute("all of it", [], turns), [{ text: "all of it", who: null }]);
  assert.deepEqual(attribute("all of it", undefined, turns.slice(0, 2)), [{ text: "all of it", who: sam }]);
  assert.deepEqual(attribute("", [], turns), []);
});

test("with no models installed the listener is off and says so once", async () => {
  const said = [];
  const ears = listener({ vad: path.join(folder, "missing.onnx"), speaker: path.join(folder, "missing-too.onnx"), log: (line) => said.push(line) });
  assert.equal(ears.ready, false);
  assert.equal(await ears.speech(Buffer.alloc(100)), null);
  assert.equal(said.length, 1);
  assert.match(said[0], /not installed/);
});
