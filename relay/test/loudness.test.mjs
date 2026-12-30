import assert from "node:assert/strict";
import test from "node:test";
import { loudest } from "../loudness.mjs";

function wav(seconds, amplitude, from = 0) {
  const samples = Math.round(seconds * 16000);
  const out = Buffer.alloc(44 + samples * 2);
  out.write("RIFF", 0);
  out.write("WAVEfmt ", 8);
  out.write("data", 36);
  out.writeUInt32LE(samples * 2, 40);
  for (let i = Math.round(from * 16000); i < samples; i++) {
    out.writeInt16LE(Math.round(amplitude * 32767 * Math.sin((2 * Math.PI * 440 * i) / 16000)), 44 + i * 2);
  }
  return out;
}

test("silence is as quiet as it gets and a full tone is near the top", () => {
  assert.equal(loudest(wav(2, 0)), -Infinity);
  assert.ok(Math.abs(loudest(wav(2, 1)) - -3) < 0.2);
});

test("a short burst of sound in a long quiet recording still counts", () => {
  const level = loudest(wav(10, 0.1, 9.2));
  assert.ok(level > -25 && level < -20, String(level));
});

test("room hiss is well below the level speech is kept at", () => {
  assert.ok(loudest(wav(3, 0.002)) < -50);
});

test("something that is not a recording has no level", () => {
  assert.equal(loudest(Buffer.from("nothing here")), -Infinity);
});
