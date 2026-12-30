import assert from "node:assert/strict";
import { test } from "node:test";
import { CARD_MAX, cardKind, fitCard } from "../cards.mjs";

test("a card says what kind it is by how it starts", () => {
  assert.equal(cardKind("To do: send Sam the report by Friday"), "task");
  assert.equal(cardKind("to-do: call the plumber"), "task");
  assert.equal(cardKind("Task: book the room"), "task");
  assert.equal(cardKind("Remember: dinner with Priya, Thursday 7 pm"), "reminder");
  assert.equal(cardKind("  reminder: bins go out tonight"), "reminder");
  for (const card of ["384,400 km on average", "Actually: Canberra is the capital", "Ask: who owns the rollout?", "Remembering names is hard", ""]) {
    assert.equal(cardKind(card), "card");
  }
});

test("a card that fits is left as it is, but for stray spaces", () => {
  assert.equal(fitCard("  384,400 km\n on average. "), "384,400 km on average.");
  const exact = "x".repeat(CARD_MAX - 5) + " ends";
  assert.equal(fitCard(exact), exact);
});

test("a long card is cut after its last whole sentence", () => {
  const card = "Actually: the Great Wall is not visible from the Moon with the naked eye. Astronauts have said so repeatedly since the Apollo missions flew.";
  assert.ok(card.length > CARD_MAX);
  assert.equal(fitCard(card), "Actually: the Great Wall is not visible from the Moon with the naked eye.");
});

test("with no sentence to end on, it is cut at a clause, and failing that between words", () => {
  const clause = "To do: send Sam the quarterly report with the revised figures for the northern region, and copy in Dana and the whole finance team";
  assert.equal(fitCard(clause), "To do: send Sam the quarterly report with the revised figures for the northern region");
  const words = "Remember " + "that the meeting moved ".repeat(8);
  const cut = fitCard(words);
  assert.ok(cut.length <= CARD_MAX);
  assert.ok(words.startsWith(cut + " "), "ends on a whole word");
  assert.ok(!/[\s,;:-]$/.test(cut));
});

test("a figure with a point in it is not taken for the end of a sentence", () => {
  const card = "The total comes to 1,204.50 euros which split four ways is 301.13 each before the tip and about 346.29 each with fifteen percent added on";
  const cut = fitCard(card);
  assert.ok(cut.length <= CARD_MAX);
  assert.ok(card.startsWith(cut + " "));
});

test("one unbroken run longer than the limit is still brought down to it", () => {
  assert.equal(fitCard("x".repeat(300)).length, CARD_MAX);
  assert.equal(fitCard("abc def", 5), "abc");
});
