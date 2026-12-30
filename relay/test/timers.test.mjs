import assert from "node:assert/strict";
import { test } from "node:test";

import { lengthSaid, timerSaid } from "../timers.mjs";

const seconds = (said) => timerSaid(said)?.timer?.seconds;
const label = (said) => timerSaid(said)?.timer?.label;

test("a length of time is read from figures and from words", () => {
  for (const [said, wanted] of [
    ["set a timer for ten minutes", 600],
    ["Set a timer for 10 minutes.", 600],
    ["set a 10-minute timer", 600],
    ["ten minute timer", 600],
    ["timer 3 minutes pasta", 180],
    ["timer for forty five seconds", 45],
    ["set a timer for forty-five seconds", 45],
    ["set a timer for sixty minutes", 3600],
    ["set a timer for fifty nine seconds", 59],
    ["set a timer for nineteen minutes", 1140],
    ["set a timer for one second", 1],
    ["set a timer for an hour", 3600],
    ["set a timer for half an hour", 1800],
    ["set a half hour timer", 1800],
    ["set a timer for a quarter of an hour", 900],
    ["start a timer for a minute and a half", 90],
    ["set a timer for an hour and a half", 5400],
    ["set a timer for two and a half hours", 9000],
    ["set a timer for 1.5 hours", 5400],
    ["set a timer for 1 hour and 30 minutes", 5400],
    ["set a timer for one hour, twenty minutes and five seconds", 4805],
    ["set a timer for 1h30m", 5400],
    ["set a timer for 90s", 90],
    ["set a timer for 5 min", 300],
    ["Hey, can you set a timer for 5 minutes, please?", 300],
    ["please start a twenty five minute timer", 1500],
    ["another timer for 2 minutes", 120],
    ["give me a timer for 2 hours", 7200],
  ]) assert.equal(seconds(said), wanted, said);
  // Every number up to sixty, said in words.
  const ones = ["", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen",
    "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
  const tens = ["", "", "twenty", "thirty", "forty", "fifty", "sixty"];
  for (let n = 1; n <= 60; n++) {
    const words = n < 20 ? ones[n] : [tens[Math.floor(n / 10)], ones[n % 10]].filter(Boolean).join(" ");
    assert.equal(seconds(`set a timer for ${words} minutes`), n * 60, words);
    assert.equal(seconds(`timer ${n} seconds`), n, String(n));
  }
});

test("what a timer is for is kept apart from how long it runs, and said back", () => {
  assert.deepEqual(timerSaid("timer 3 minutes pasta"), { answer: "Pasta timer set for 3 minutes.", timer: { seconds: 180, label: "pasta" } });
  assert.equal(label("set a pasta timer for twelve minutes"), "pasta");
  assert.equal(label("set a timer for 1 hour and 30 minutes for the laundry"), "laundry");
  assert.equal(label("set a timer for twenty-five minutes called soft eggs"), "soft eggs");
  assert.equal(label("set a timer for ten minutes"), "");
  assert.ok(label("set a timer for five minutes for " + "a very long thing to be doing ".repeat(4)).length <= 24);
  assert.equal(timerSaid("set a timer for a minute and a half").answer, "Timer set for 1 minute 30 seconds.");
  assert.equal(lengthSaid(3600), "1 hour");
  assert.equal(lengthSaid(3661), "1 hour 1 minute 1 second");
});

test("a timer is cancelled by name, alone, or all at once", () => {
  assert.deepEqual(timerSaid("cancel the timer"), { answer: "Timer cancelled.", timer: { cancel: true, label: "", all: false } });
  assert.deepEqual(timerSaid("Stop the pasta timer."), { answer: "Pasta timer cancelled.", timer: { cancel: true, label: "pasta", all: false } });
  assert.deepEqual(timerSaid("cancel all the timers"), { answer: "Timers cancelled.", timer: { cancel: true, label: "", all: true } });
  assert.equal(timerSaid("can you cancel my timers")?.timer.all, true);
});

test("a timer that cannot be set says why, and starts nothing", () => {
  assert.deepEqual(timerSaid("set a timer"), { answer: "For how long? Say: set a timer for ten minutes." });
  assert.deepEqual(timerSaid("set a timer for 25 hours"), { answer: "A timer can run for up to a day." });
  assert.deepEqual(timerSaid("set a timer for zero seconds"), { answer: "A timer can run for up to a day." });
  assert.equal(seconds("set a timer for 23 hours 59 minutes and 59 seconds"), 86399);
});

test("talk about timers, and things to keep, are not timers", () => {
  for (const said of [
    "how long is left on the timer?", "what is a timer", "when does the timer end", "I set a timer for ten minutes earlier",
    "remind me to set a timer", "remind me in ten minutes to call Sam", "what did Dana say about the timer for ten minutes",
    "is ten minutes long enough for pasta", "set a reminder for ten minutes", "", null,
  ]) assert.equal(timerSaid(said), null, String(said));
});
