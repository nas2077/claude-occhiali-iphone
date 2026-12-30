import assert from "node:assert/strict";
import { test } from "node:test";
import fs from "node:fs";
import path from "node:path";
import { everyCall, hasFfmpeg, json, listen, modelAnswer, relayDir } from "./support/every-call.mjs";

// What Claude is sent, byte for byte, from every place that asks it something. The file was recorded from the
// relay as it was before other providers were added. After changing a prompt on purpose, record it again:
//   RECORD=1 node --test test/claude-requests.test.mjs
const kept = path.join(relayDir, "test/fixtures/claude-requests.json");
const HEADERS = ["anthropic-version", "anthropic-beta", "x-stainless-timeout", "x-stainless-helper", "x-stainless-helper-method", "x-stainless-retry-count"];

function claudeReply(sent) {
  const system = typeof sent.system === "string" ? sent.system : sent.system.map((block) => block.text).join("");
  const made = modelAnswer({
    system, user: sent.messages[0].content, web: Boolean(sent.tools?.some((tool) => tool.type?.startsWith("web_search"))),
    tools: sent.tools?.map((tool) => tool.name),
  });
  return {
    id: "msg_test", type: "message", role: "assistant", model: sent.model, stop_sequence: null,
    content: made.call ? [{ type: "tool_use", id: "toolu_1", ...made.call }] : [{ type: "text", text: made.text }],
    stop_reason: made.call ? "tool_use" : "end_turn",
    usage: { input_tokens: 10, output_tokens: 10, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 },
  };
}

function streamed(response, message) {
  response.writeHead(200, { "content-type": "text/event-stream" });
  const send = (event) => response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`);
  send({ type: "message_start", message: { ...message, content: [], stop_reason: null } });
  send({ type: "content_block_start", index: 0, content_block: { type: "text", text: "" } });
  send({ type: "content_block_delta", index: 0, delta: { type: "text_delta", text: message.content[0].text } });
  send({ type: "content_block_stop", index: 0 });
  send({ type: "message_delta", delta: { stop_reason: "end_turn", stop_sequence: null }, usage: { output_tokens: 10 } });
  send({ type: "message_stop" });
  response.end();
}

test("every request to Claude is what it was, to the byte", { skip: !hasFfmpeg }, async () => {
  const asked = [];
  const claude = await listen((request, body, response) => {
    asked.push({
      url: request.url, headers: Object.fromEntries(HEADERS.filter((name) => request.headers[name]).map((name) => [name, request.headers[name]])),
      body: body.toString("utf8"),
    });
    const sent = JSON.parse(body);
    if (sent.stream) streamed(response, claudeReply(sent));
    else json(response, 200, claudeReply(sent));
  });
  try {
    const { got } = await everyCall({
      count: () => asked.length,
      env: { ANTHROPIC_BASE_URL: `http://127.0.0.1:${claude.address().port}`, ANTHROPIC_API_KEY: "test-key-not-real" },
    });
    // Two questions are asked at once when something is said to the glasses, so the order is left out. Some
    // versions of Node put a narrow space in front of AM and PM.
    const lines = (list) => list.map((one) => JSON.stringify(one).replaceAll("\u202f", " ")).sort();
    const now = { asked, got };
    if (process.env.RECORD) fs.writeFileSync(kept, JSON.stringify(now, null, 1) + "\n");
    const before = JSON.parse(fs.readFileSync(kept, "utf8"));
    assert.equal(asked.length, before.asked.length);
    assert.deepEqual(lines(asked), lines(before.asked));
    assert.deepEqual(JSON.parse(lines([got])[0]), JSON.parse(lines([before.got])[0]));
  } finally {
    claude.close();
  }
});
