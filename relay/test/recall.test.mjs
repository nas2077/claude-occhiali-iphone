import assert from "node:assert/strict";
import { test } from "node:test";
import { ANSWER_MAX, withoutAsides, digestText, dueSaid, findLines, fitAnswer, isCapture, lastLines, nowWords, shortWhen, whenOf, wordsOf } from "../recall.mjs";

// A fixed "now" in local time: Friday 25 December 2026, 14:05.
const now = new Date(2026, 11, 25, 14, 5).getTime();
const at = (day, hour, minute = 0) => new Date(2026, 11, day, hour, minute).toISOString();

test("only plain telling-to-keep is a capture; a question about the past is not", () => {
  for (const said of [
    "Note buy stamps", "note: the gate code is 4719", "Make a note that Dana prefers mornings", "Remember to call mom",
    "remember the milk", "Remind me to call the front desk at 4", "remind me on Friday to send the invoice",
    "Add call the front desk to my list", "put milk on the list", "To-do renew the passport", "todo: book the flights",
    "Don't let me forget the charger", "Set a reminder to stretch at three", "Hey, please remind me to stand up",
    "Can you remind me to call Sam tomorrow?", "Add a to-do to email Priya",
  ]) assert.equal(isCapture(said), true, said);
  for (const said of [
    "Remember when we talked about the pilot?", "remember when we agreed the price", "Remember what Dana said about the deadline",
    "Do you remember the gate code?", "What did I ask you to remember?", "What's on my list?", "Remember the time we went to Lisbon?",
    "What did Dana note about the contract?", "Who wrote Middlemarch?", "Remember that time Sam was late?", "Note?", "remember",
    "Is there a note about the plumber?", "Did I add milk to the list?",
  ]) assert.equal(isCapture(said), false, said);
});

test("a time is written short: a weekday within the week, a date before that", () => {
  assert.equal(shortWhen(at(22, 14, 14), now), "Tue 2:14 PM");
  assert.equal(shortWhen(at(25, 8, 30), now), "Fri 8:30 AM");
  assert.equal(shortWhen(at(12, 9, 5), now), "Dec 12 9:05 AM");
  assert.equal(dueSaid(at(25, 16), now), "today 4:00 PM");
  assert.equal(dueSaid(at(26, 9), now), "tomorrow 9:00 AM");
  assert.equal(dueSaid(at(29, 9), now), "Tue 9:00 AM");
  assert.equal(dueSaid(new Date(2027, 0, 9, 9).toISOString(), now), "Jan 9 9:00 AM");
  assert.match(nowWords(new Date(now)), /^It is 2:05 PM on Fri 2026-12-25, local time\. The days before: Thu 2026-12-24, Wed 2026-12-23, .*Fri 2026-12-18\. The days ahead: Sat 2026-12-26, .*Fri 2027-01-01\.$/);
});

test("an answer is cut to what the glasses hold and keeps the time it ends with", () => {
  assert.equal(fitAnswer("  Canberra.\n"), "Canberra.");
  const long = fitAnswer("Dana said " + "the contract must be signed and ".repeat(12) + "done. (Tue 2:14 PM)");
  assert.ok(Buffer.byteLength(long) <= ANSWER_MAX);
  assert.ok(long.endsWith("… (Tue 2:14 PM)"));
  assert.ok(!/ \S*…\S/.test(long.slice(0, -14)));
  // Thinking aloud between tags is not part of the answer.
  assert.equal(withoutAsides("<analysis>The line at 2:05 is unmarked.</analysis>The capacity numbers. (Tue 2:05 PM)"), "The capacity numbers. (Tue 2:05 PM)");
  assert.equal(withoutAsides("<note>Twelve units."), "Twelve units.");
  assert.equal(withoutAsides("Fewer than 12 and more than 3 > 2."), "Fewer than 12 and more than 3 > 2.");
  const accents = fitAnswer("é".repeat(300));
  assert.ok(Buffer.byteLength(accents) <= ANSWER_MAX);
  assert.ok(!accents.includes("\ufffd"));
});

const sessions = [
  { title: "A meeting the wearer recorded, \"Launch planning\", Tue, Dec 22", lines: [
    { at: at(22, 14, 0), text: "Dana: Okay, so the vendor contract." },
    { at: at(22, 14, 2), text: "Dana: The deadline for the signed contract is the ninth of January." },
    { at: at(22, 14, 3), text: "Sam: The quote was forty-two thousand six hundred." },
    { at: at(22, 14, 5), text: "I'll send Sam the capacity numbers." },
    { at: at(22, 14, 9), text: "Dana: We agreed the pilot starts with twelve units." },
    { at: at(22, 14, 30), text: "Sam: Often the tent is the problem." },
  ] },
  { title: "Heard through the day, Fri, Dec 25", lines: [
    { at: at(25, 8, 30), text: "Priya: The gate code is four seven one nine." },
    { at: at(25, 8, 50), text: "Priya: The plumber comes Thursday." },
  ] },
];

test("lines are found by word, with the lines around them, who spoke and when", () => {
  const whens = new Map();
  const { text, hits } = findLines(sessions, ["deadline"], { now, whens });
  assert.equal(hits, 1);
  assert.equal(text, [
    "-- A meeting the wearer recorded, \"Launch planning\", Tue, Dec 22 --",
    "[Tue 2:00 PM] Dana: Okay, so the vendor contract.",
    "[Tue 2:02 PM] Dana: The deadline for the signed contract is the ninth of January.",
    "[Tue 2:03 PM] Sam: The quote was forty-two thousand six hundred.",
  ].join("\n"));
  assert.equal(whens.get("Tue 2:02 PM"), at(22, 14, 2).replace(".000Z", "Z"));
  // A name finds what that person said; a short word must stand alone ("ten" is not in "often" or "tent").
  assert.equal(findLines(sessions, ["Priya", "gate"], { now }).hits, 2);
  assert.match(findLines(sessions, ["priya", "gate"], { now }).text, /^-- Heard through the day, Fri, Dec 25 --\n\[Fri 8:30 AM\] Priya: The gate code/);
  assert.equal(findLines(sessions, ["ten"], { now }).hits, 0);
  assert.equal(findLines(sessions, ["plumb"], { now }).hits, 1);
  assert.deepEqual(findLines(sessions, [], { now }), { text: "", hits: 0 });
  // Stretches that are not next to each other are marked as apart.
  assert.match(findLines(sessions, ["vendor", "tent"], { now }).text, /\n…\n/);
});

test("what is handed over stays within its room, best lines first", () => {
  const many = [{ title: "Heard through the day", lines: Array.from({ length: 600 }, (_unused, index) => ({
    at: at(24, 9, index % 60), text: `Line ${index} about the budget, ` + "and more words ".repeat(8),
  })) }];
  const { text, hits } = findLines(many, ["budget"], { now, max: 3000 });
  assert.ok(text.length <= 3200, String(text.length));
  assert.ok(hits > 0 && hits < 40);
  assert.ok(lastLines(many, { now, max: 2000 }).length <= 2200);
  assert.match(lastLines(many, { now, max: 2000 }), /Line 599 about the budget/);
});

test("a day's write-up is laid out as lines, with its moments given their times", () => {
  const whens = new Map();
  const text = digestText({
    day: "2026-12-22", headline: "Launch planning", brief: "You agreed the pilot size.",
    working: [{ what: "Launch pilot", state: "twelve units agreed" }], necessary: [{ what: "Sign the contract", why: "legal blocks shipping", when: "January 9" }],
    mine: [{ task: "Send Sam the capacity numbers", due: "Monday", from: "Sam" }], others: [{ who: "Sam", task: "Get the quote", due: "" }],
    highlights: [{ kind: "decision", text: "Twelve units, not twenty" }], people: [{ name: "Dana", note: "Driving the contract" }],
    threads: [{ title: "Vendor contract", state: "unsigned" }], moments: [{ time: "14:00", title: "Planning", gist: "Sizes settled." }],
  }, "Tue, Dec 22", { now, whens });
  assert.match(text, /^== Tue, Dec 22 \(2026-12-22\): Launch planning ==\nYou agreed the pilot size\.\n/);
  assert.match(text, /The wearer's to do: Send Sam the capacity numbers \(due Monday; from Sam\)/);
  assert.match(text, /Others said they would: Sam: Get the quote\n/);
  assert.match(text, /Moments: \[Tue 2:00 PM\] Planning: Sizes settled\.$/);
  assert.equal(whens.get("Tue 2:00 PM"), at(22, 14).replace(".000Z", "Z"));
  // Nothing written for a list that is empty, and a long day is cut.
  assert.equal(digestText({ day: "2026-12-21" }, "Mon, Dec 21", { now }), "== Mon, Dec 21 (2026-12-21) ==");
  assert.ok(digestText({ day: "2026-12-21", brief: "x".repeat(9000) }, "Mon", { now, max: 500 }).length <= 500);
});

test("the moment an answer names is found again, and words worth looking for are picked from a question", () => {
  const whens = new Map([["Tue 2:02 PM", "2026-12-22T22:02:00Z"], ["Fri 8:30 AM", "2026-12-25T16:30:00Z"]]);
  assert.equal(whenOf("The ninth of January. (Tue 2:02 PM)", whens), "2026-12-22T22:02:00Z");
  assert.equal(whenOf("Not in what I heard.", whens), "");
  assert.deepEqual(wordsOf("What did Dana say about the deadline yesterday?"), ["dana", "deadline"]);
});
