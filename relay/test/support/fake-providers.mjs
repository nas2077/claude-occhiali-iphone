// Stand-ins for OpenAI, Gemini and an OpenAI-compatible server. Each checks that a request has the shape the
// provider's documentation gives (the pages are named in llm-openai.mjs and llm-gemini.mjs) and answers in the
// shape it gives. They are written from those pages: none of this has been set against the real thing.
import assert from "node:assert/strict";
import { json, listen, modelAnswer } from "./every-call.mjs";

export const KEY = "sk-test-0123456789abcdefNEVERSHOWN";

const only = (given, allowed, what) => {
  for (const name of Object.keys(given)) assert.ok(allowed.includes(name), `${what} has "${name}"`);
};
const text = (value, what) => assert.ok(typeof value === "string" && value.length, `${what} is not text`);

// Strict schemas: every object closed, with all of its fields required.
function closed(schema) {
  if (schema.type === "array") return closed(schema.items);
  if (schema.type !== "object") return assert.ok(["string", "object"].includes(schema.type));
  assert.equal(schema.additionalProperties, false);
  assert.deepEqual(schema.required, Object.keys(schema.properties));
  for (const inner of Object.values(schema.properties)) closed(inner);
}

function events(response, list, { done = false, cut = false, named = "type" } = {}) {
  response.writeHead(200, { "content-type": "text/event-stream" });
  // In pieces that end in the middle of a line, as they do on a network.
  const whole = list.map((event) => (named ? `event: ${event[named]}\n` : "") + `data: ${JSON.stringify(event)}\n\n`).join("") + (done ? "data: [DONE]\n\n" : "");
  for (let at = 0; at < whole.length; at += 37) response.write(whole.slice(at, at + 37));
  // Once what was written has gone out.
  if (cut) setTimeout(() => response.destroy(), 50);
  else response.end();
}
const halves = (whole) => [whole.slice(0, Math.ceil(whole.length / 2)), whole.slice(Math.ceil(whole.length / 2))];

export const PROVIDERS = {
  openai: {
    ai: { provider: "openai", models: { smart: "test-smart", fast: "test-fast" }, search: true },
    env: (url) => ({ GLASSES_OPENAI_URL: url + "/v1", OPENAI_API_KEY: KEY }),
    check(request, body) {
      assert.equal(request.url, "/v1/responses");
      assert.equal(request.headers.authorization, "Bearer " + KEY);
      only(body, ["model", "instructions", "input", "max_output_tokens", "store", "reasoning", "tools", "max_tool_calls", "text", "stream"], "the body");
      assert.equal(body.store, false);
      text(body.instructions, "instructions");
      text(body.input, "input");
      assert.ok(Number.isInteger(body.max_output_tokens) && body.max_output_tokens >= 16);
      if (body.reasoning) assert.ok(["low", "medium", "high"].includes(body.reasoning.effort));
      for (const tool of body.tools ?? []) {
        if (tool.type === "web_search") { only(tool, ["type"], "web search"); continue; }
        only(tool, ["type", "name", "description", "parameters", "strict"], "a tool");
        assert.equal(tool.type, "function");
        assert.equal(tool.strict, true);
        closed(tool.parameters);
      }
      if (body.text) {
        only(body.text.format, ["type", "name", "schema", "strict"], "text.format");
        assert.equal(body.text.format.type, "json_schema");
        assert.match(body.text.format.name, /^[\w-]{1,64}$/);
        closed(body.text.format.schema);
      }
      return { system: body.instructions, user: body.input, web: body.tools?.[0].type === "web_search", tools: body.tools?.map((tool) => tool.name) };
    },
    answer(body, made) {
      const output = [{ type: "reasoning", id: "rs_1", summary: [] }];
      if (body.tools?.[0].type === "web_search") {
        output.push({ type: "message", id: "msg_0", role: "assistant", status: "completed", content: [{ type: "output_text", text: "Let me look.", annotations: [] }] },
          { type: "web_search_call", id: "ws_1", status: "completed", action: { type: "search", queries: ["x"] } });
        made = { text: made.text + " ([example.com](https://example.com/a?b=c))" };
      }
      if (made.call) output.push({ type: "function_call", id: "fc_1", call_id: "call_1", name: made.call.name, arguments: JSON.stringify(made.call.input), status: "completed" });
      else output.push({ type: "message", id: "msg_1", role: "assistant", status: "completed", content: [made.refusal ? { type: "refusal", refusal: "No." } : { type: "output_text", text: made.text, annotations: [] }] });
      return {
        id: "resp_1", object: "response", status: made.max ? "incomplete" : "completed", error: null, incomplete_details: made.max ? { reason: "max_output_tokens" } : null,
        output, usage: { input_tokens: 9, input_tokens_details: { cached_tokens: 5 }, output_tokens: 9 },
      };
    },
    stream(response, body, made, cut) {
      const whole = this.answer(body, made);
      const list = [{ type: "response.created", response: { ...whole, status: "in_progress", output: [] } },
        ...halves(made.text ?? "").map((delta) => ({ type: "response.output_text.delta", item_id: "msg_1", output_index: 1, content_index: 0, delta })),
        { type: whole.status === "incomplete" ? "response.incomplete" : "response.completed", response: whole }];
      events(response, cut ? list.slice(0, 2) : list, { cut });
    },
    error: (code, message, param = null) => ({ error: { message, type: "invalid_request_error", param, code } }),
  },
  gemini: {
    ai: { provider: "gemini", models: { smart: "test-smart", fast: "test-fast" }, search: true },
    env: (url) => ({ GLASSES_GEMINI_URL: url + "/v1beta", GEMINI_API_KEY: KEY }),
    check(request, body) {
      assert.equal(request.url, "/v1beta/interactions" + (body.stream ? "?alt=sse" : ""));
      assert.equal(request.headers["x-goog-api-key"], KEY);
      assert.equal(request.headers.authorization, undefined);
      only(body, ["model", "system_instruction", "input", "store", "generation_config", "tools", "response_format", "stream"], "the body");
      assert.equal(body.store, false);
      text(body.system_instruction, "system_instruction");
      text(body.input, "input");
      only(body.generation_config, ["max_output_tokens", "thinking_level"], "generation_config");
      if (body.generation_config.thinking_level) assert.ok(["minimal", "low", "medium", "high"].includes(body.generation_config.thinking_level));
      for (const tool of body.tools ?? []) {
        if (tool.type === "google_search") { only(tool, ["type"], "search"); continue; }
        only(tool, ["type", "name", "description", "parameters"], "a tool");
        assert.equal(tool.type, "function");
        assert.equal(tool.parameters.type, "object");
      }
      if (body.response_format) {
        only(body.response_format, ["type", "mime_type", "schema"], "response_format");
        assert.equal(body.response_format.type, "text");
        assert.equal(body.response_format.mime_type, "application/json");
        assert.equal(body.response_format.schema.type, "object");
      }
      return { system: body.system_instruction, user: body.input, web: body.tools?.[0].type === "google_search", tools: body.tools?.map((tool) => tool.name) };
    },
    answer(body, made) {
      const steps = [{ type: "thought", signature: "c2ln" }];
      if (body.tools?.[0].type === "google_search") {
        steps.push({ type: "google_search_call", id: "search_001", arguments: { queries: ["x"] } }, { type: "google_search_result", call_id: "search_001", result: [{ search_suggestions: "<div></div>" }] });
      }
      if (made.call) steps.push({ type: "function_call", id: "call_1", name: made.call.name, arguments: made.call.input });
      else steps.push({ type: "model_output", content: [{ type: "text", text: made.text ?? "" }] });
      return {
        id: "v1_1", object: "interaction", model: body.model, status: made.call ? "requires_action" : made.max ? "incomplete" : "completed", steps,
        usage: { total_input_tokens: 9, total_cached_tokens: 5, total_output_tokens: 9 },
      };
    },
    stream(response, body, made, cut) {
      const { steps: _steps, ...interaction } = this.answer(body, made);
      const list = [{ event_type: "interaction.created", interaction: { ...interaction, status: "in_progress" } },
        { event_type: "step.start", index: 0, step: { type: "thought" } }, { event_type: "step.delta", index: 0, delta: { type: "thought_summary", content: { type: "text", text: "Hmm" } } }, { event_type: "step.stop", index: 0 },
        { event_type: "step.start", index: 1, step: { type: "model_output" } },
        ...halves(made.text ?? "").map((part) => ({ event_type: "step.delta", index: 1, delta: { type: "text", text: part } })),
        { event_type: "step.stop", index: 1 }, { event_type: "interaction.completed", interaction }];
      events(response, cut ? list.slice(0, 6) : list, { cut, named: "event_type" });
    },
    error: (code, message) => ({ error: { code, message } }),
  },
  compatible: {
    ai: { provider: "compatible", models: { smart: "test-smart", fast: "test-fast" } },
    env: (url) => ({ GLASSES_AI_BASE_URL: url + "/v1/" }),
    check(request, body) {
      assert.equal(request.url, "/v1/chat/completions");
      assert.equal(request.headers.authorization, undefined);
      only(body, ["model", "messages", "max_tokens", "tools", "response_format", "stream", "reasoning_effort"], "the body");
      assert.deepEqual(body.messages.map((message) => message.role), ["system", "user"]);
      for (const message of body.messages) text(message.content, message.role);
      assert.ok(body.max_tokens <= 8192);
      for (const tool of body.tools ?? []) {
        assert.equal(tool.type, "function");
        only(tool.function, ["name", "description", "parameters"], "a tool");
      }
      if (body.response_format?.type === "json_schema") only(body.response_format.json_schema, ["name", "strict", "schema"], "json_schema");
      return { system: body.messages[0].content, user: body.messages[1].content, tools: body.tools?.map((tool) => tool.function.name) };
    },
    answer(body, made) {
      const message = { role: "assistant", content: made.call ? null : `<think>\nHmm { }\n</think>\n\n${made.text ?? ""}` };
      if (made.refusal) Object.assign(message, { content: null, refusal: "No." });
      if (made.call) message.tool_calls = [{ id: "call_1", type: "function", function: { name: made.call.name, arguments: JSON.stringify(made.call.input) } }];
      return { id: "chatcmpl-1", object: "chat.completion", model: body.model, choices: [{ index: 0, message, finish_reason: made.call ? "tool_calls" : made.max ? "length" : "stop" }], usage: { prompt_tokens: 9, completion_tokens: 9 } };
    },
    stream(response, body, made, cut) {
      const { message, finish_reason } = this.answer(body, made).choices[0];
      const chunk = (delta, reason = null) => ({ id: "chatcmpl-1", object: "chat.completion.chunk", choices: [{ index: 0, delta, finish_reason: reason }] });
      const list = [chunk({ role: "assistant", content: "" }), ...(message.refusal ? [chunk({ refusal: message.refusal })] : halves(message.content).map((content) => chunk({ content }))), chunk({}, finish_reason)];
      events(response, cut ? list.slice(0, 2) : list, { cut, done: !cut, named: "" });
    },
    error: (code, message, param = null) => ({ error: { message, type: "invalid_request_error", param, code } }),
  },
};

// One provider on a port of its own. `act(body, seen)` may answer a request by itself: a function of the
// response, or { status, body, headers }, or what the model says ({ text }, { call }, { refusal }, { max },
// { cut }); with nothing it answers as `modelAnswer` does. Shapes that are wrong are kept in `wrong`.
export async function fakeProvider(name, act = () => undefined) {
  const spec = PROVIDERS[name];
  const seen = [];
  const wrong = [];
  const server = await listen((request, raw, response) => {
    const body = JSON.parse(raw);
    seen.push(body);
    let made;
    try {
      const asked = spec.check(request, body);
      made = act(body, seen, asked) ?? modelAnswer(asked);
    } catch (error) {
      wrong.push(error);
      return json(response, 400, spec.error("bad", "the stand-in did not like it"));
    }
    if (typeof made === "function") return made(response);
    if (made.status) return json(response, made.status, made.body, made.headers);
    if (body.stream) return spec.stream(response, body, made, made.cut);
    return json(response, 200, spec.answer(body, made));
  });
  // A test that fails before it closes this does not keep the rest waiting.
  server.unref();
  const url = `http://127.0.0.1:${server.address().port}`;
  return { spec, seen, wrong, env: spec.env(url), url, close: () => { server.closeAllConnections(); server.close(); } };
}
