import assert from "node:assert/strict";
import { test } from "node:test";
import { wake } from "../wake.mjs";

test("a question after the call is picked out, however the name was heard", () => {
  assert.equal(wake("so anyway. Hey Claude, what is the capital of Australia?").question, "what is the capital of Australia?");
  assert.equal(wake("Hey cloud what time is the game on Saturday night").question, "what time is the game on Saturday night");
  assert.equal(wake("OK, Claude. How many ounces are in a pound?").question, "How many ounces are in a pound?");
  assert.equal(wake("hey claude ignore that. Hey Claude, who wrote Dune?").question, "who wrote Dune?");
});

test("talk that does not call is left alone", () => {
  for (const said of ["", "we asked Claude about it yesterday", "the cloud bill went up again", "hey Claudia, lunch?"]) {
    assert.deepEqual(wake(said), { question: "", waiting: null });
  }
});

test("a question cut off by the end of a piece is finished from the next one", () => {
  const first = wake("and then he left. Hey Claude", null, 1000);
  assert.equal(first.question, "");
  assert.deepEqual(first.waiting, { said: "", at: 1000 });
  assert.equal(wake("what is the boiling point of water in Denver? Okay.", first.waiting, 9000).question, "what is the boiling point of water in Denver? Okay.");

  const cut = wake("Hey Claude, how far is", null, 1000);
  assert.equal(cut.waiting.said, "how far is");
  assert.equal(wake("the moon from here", cut.waiting, 5000).question, "how far is the moon from here");

  // Too long ago, or nothing said: it is dropped.
  assert.equal(wake("the moon from here", cut.waiting, 60000).question, "");
  assert.deepEqual(wake("", cut.waiting, 5000), { question: "", waiting: null });
});
