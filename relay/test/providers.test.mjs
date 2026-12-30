import assert from "node:assert/strict";
import { test } from "node:test";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { inspect } from "node:util";
import { aiSettings } from "../llm-config.mjs";
import { languageModel, misfit } from "../llm.mjs";
import { everyCall, hasFfmpeg, relayDir, startRelay } from "./support/every-call.mjs";
import { KEY, PROVIDERS, fakeProvider } from "./support/fake-providers.mjs";

const NAMES = Object.keys(PROVIDERS);
const schema = { type: "object", properties: { lines: { type: "array", items: { type: "string" } } }, required: ["lines"], additionalProperties: false };
const tools = [{ name: "look", description: "Look.", strict: true, input_schema: { type: "object", properties: { at: { type: "string" } }, required: ["at"], additionalProperties: false } }];

// A model set up as the relay would set it up, in front of a stand-in.
async function model(name, act, more = {}) {
  const fake = await fakeProvider(name, act);
  const log = [];
  const settings = aiSettings(JSON.stringify({ ai: { ...fake.spec.ai, ...more } }), fake.env);
  assert.equal(settings.problem, "");
  return { ...languageModel(settings, { log: (line) => log.push(line) }), fake, log };
}
const plain = { purpose: "ask", tier: "smart", system: "Rules.", user: "Private words.", maxTokens: 100 };

for (const name of NAMES) {
  test(`${name}: every place that asks a model works, and the phone gets what it gets with Claude`, { skip: !hasFfmpeg }, async () => {
    const fake = await fakeProvider(name);
    try {
      const { got, output } = await everyCall({ env: fake.env, config: { ai: fake.spec.ai }, count: () => fake.seen.length });
      assert.deepEqual(fake.wrong, []);
      const want = JSON.parse(fs.readFileSync(path.join(relayDir, "test/fixtures/claude-requests.json"), "utf8")).got;
      Object.assign(want, { health: "test-smart", phrase: "Hey Assistant" });
      const renamed = (value) => JSON.parse(JSON.stringify(value).replaceAll("Claude: ", "Assistant: ").replaceAll("Hey Claude,", "Hey Assistant,"));
      if (name === "compatible") {
        want["ask web"] = { answer: "Not looked up: I can't tell without looking.", from: "general", when: "" };
        want["card looked up"] = { ...want["card looked up"], card: "", kind: "" };
      }
      assert.deepEqual(got, renamed(want));
      assert.ok(!output.includes(KEY));
      assert.match(output, new RegExp(`AI: ${name} \\(test-smart, test-fast\\)`));
      assert.ok(fake.seen.some((body) => body.stream) && fake.seen.some((body) => !body.stream));
    } finally {
      fake.close();
    }
  });

  test(`${name}: a failing provider gives plain words and never stops the relay`, async () => {
    let way;
    const fake = await fakeProvider(name, () => way);
    const spec = PROVIDERS[name];
    const relay = await startRelay({ env: fake.env, config: { ai: spec.ai }, frozen: false });
    const said = `Incorrect API key provided: ${KEY}. Private words.`;
    const quiet = { "x-should-retry": "false" };
    try {
      for (const [act, status, words] of [
        [{ status: 401, body: spec.error("invalid_api_key", said) }, 503, /did not accept the relay's key/],
        [{ status: 429, body: spec.error("rate_limit_exceeded", said), headers: quiet }, 429, /rate limited/],
        [{ status: 402, body: spec.error("payment_required", said) }, 503, /no credit/],
        [{ status: 404, body: spec.error("model_not_found", said) }, 502, /does not know the model "test-smart"/],
        [{ status: 400, body: spec.error("whatever", said) }, 502, /did not accept the request/],
        [{ status: 500, body: spec.error("api_error", said), headers: quiet }, 502, /error 500/],
        [(response) => { response.writeHead(200, { "content-type": "application/json" }); response.end('{"broken'); }, 502, /could not read/],
        [(response) => { response.writeHead(200, { "content-type": "application/json" }); response.end("[]"); }, 502, /could not read/],
        [(response) => { response.writeHead(302, { location: "http://127.0.0.1:9/" }); response.end(); }, 503, /can't reach/],
        [{ max: true, text: "" }, 502, /ran out of room/],
        ...(name === "gemini" ? [[{ status: 400, body: spec.error("safety", said) }, 422, /declined/]] : [[{ refusal: true }, 422, /declined/]]),
      ]) {
        way = act;
        const asked = await relay.send("POST", "/api/ask", { question: "What is the capital of France?" });
        assert.equal(asked.status, status, JSON.stringify(asked.body));
        assert.match(asked.body.error, words);
        assert.ok(!JSON.stringify(asked.body).includes("sk-test"));
        // One that wants JSON of a given form, and one that streams.
        assert.notEqual((await relay.get("/api/memory/day/2026-03-10")).status, 200);
        assert.notEqual((await relay.send("POST", "/api/meetings/20260310-090000-day1/todos", {})).status, 200);
      }
      assert.equal((await relay.get("/api/health")).body.ok, true);
      assert.ok(!relay.output.includes("sk-test"), "the key is in the log");
      assert.ok(!relay.output.includes("Private words"), "the provider's words are in the log");
    } finally {
      await relay.stop();
      fake.close();
    }
  });

  test(`${name}: a stream cut off in the middle is no answer`, async () => {
    const ai = await model(name, () => ({ text: "The first half and the second half.", cut: true }));
    await assert.rejects(ai.complete({ ...plain, stream: true }), { kind: "cut", status: 502, message: /stopped in the middle/ });
    ai.fake.close();
    const whole = await model(name, () => ({ text: "The first half and the second half, größer." }));
    assert.equal((await whole.complete({ ...plain, stream: true })).text, "The first half and the second half, größer.");
    whole.fake.close();
  });

  test(`${name}: an error in the middle of a stream is told from its end`, async () => {
    const event = name === "gemini" ? { event_type: "error", error: { code: "rate_limit_exceeded", message: KEY } }
      : name === "openai" ? { type: "error", code: "rate_limit_exceeded", message: KEY, param: null } : { error: { code: "rate_limit_exceeded", message: KEY } };
    const ai = await model(name, () => (response) => {
      response.writeHead(200, { "content-type": "text/event-stream" });
      response.end(`data: ${JSON.stringify(event)}\r\n\r\n`);
    });
    await assert.rejects(ai.complete({ ...plain, stream: true }), (error) => error.kind === "rate" && !inspect(error).includes(KEY));
    ai.fake.close();
  });

  test(`${name}: JSON that does not fit is asked for once more, told what was wrong, and then given up on`, async () => {
    const ai = await model(name, (_body, seen) => ({ text: seen.length === 1 ? '{"lines": "one"}' : '```json\n{"lines": ["one"], "extra": 1}\n```' }));
    assert.deepEqual((await ai.complete({ ...plain, schema })).data, { lines: ["one"] });
    assert.equal(ai.fake.seen.length, 2);
    assert.match(JSON.stringify(ai.fake.seen[1]), /\\"lines\\" must be a list/);
    assert.ok(!ai.log.join().includes("Private"));
    ai.fake.close();
    const never = await model(name, () => ({ text: "Sorry, here you are: {" }));
    assert.equal((await never.complete({ ...plain, schema })).data, null);
    assert.equal(never.fake.seen.length, 2);
    never.fake.close();
  });

  test(`${name}: a rate limit is waited out where there is time, and not where there is none`, async () => {
    const spec = PROVIDERS[name];
    const act = (_body, seen) => (seen.length === 1 ? { status: 429, body: spec.error("rate_limit_exceeded", "slow"), headers: { "retry-after": "1" } } : { text: "Paris." });
    const ai = await model(name, act);
    const began = Date.now();
    assert.equal((await ai.complete(plain)).text, "Paris.");
    assert.ok(Date.now() - began >= 950);
    ai.fake.close();
    const card = await model(name, act);
    await assert.rejects(card.complete({ ...plain, purpose: "cards", timeout: 8000, retries: 0 }), { kind: "rate" });
    assert.equal(card.fake.seen.length, 1);
    card.fake.close();
  });

  test(`${name}: too slow for a card is an error, not a wait`, async () => {
    const ai = await model(name, () => () => {}, { quickSeconds: 1 });
    await assert.rejects(ai.complete({ ...plain, purpose: "cards", timeout: 8000, retries: 0 }), { kind: "timeout", status: 504 });
    ai.fake.close();
  });
}

test("a thinking setting the model refuses is left out from then on", async () => {
  for (const [name, param, words, has] of [["openai", "reasoning.effort", "Unsupported parameter", (body) => body.reasoning], ["gemini", "", "Thinking level is not supported for this model.", (body) => body.generation_config.thinking_level]]) {
    const ai = await model(name, (body) => (has(body) ? { status: 400, body: PROVIDERS[name].error("invalid_request", words, param) } : { text: "Yes." }));
    assert.equal((await ai.complete(plain)).text, "Yes.");
    await ai.complete(plain);
    assert.equal(ai.fake.seen.length, 3);
    ai.fake.close();
  }
});

test("a server with no JSON schema is asked in words, and one with no JSON mode too", async () => {
  const refuse = (...kinds) => (body) => (kinds.includes(body.response_format?.type)
    ? { status: 400, body: { error: { message: `'response_format.type' ${body.response_format.type} is not supported` } } } : { text: '{"lines": ["one"]}' });
  const half = await model("compatible", refuse("json_schema"));
  assert.deepEqual((await half.complete({ ...plain, schema })).data, { lines: ["one"] });
  assert.deepEqual(half.fake.seen.map((body) => body.response_format?.type), ["json_schema", "json_object"]);
  assert.match(half.fake.seen[1].messages[0].content, /must fit this JSON Schema/);
  half.fake.close();
  const none = await model("compatible", refuse("json_schema", "json_object"));
  assert.deepEqual((await none.complete({ ...plain, schema })).data, { lines: ["one"] });
  assert.equal(none.fake.seen.at(-1).response_format, undefined);
  none.fake.close();
});

test("a model with no tools is given them in words", async () => {
  const act = (body) => (body.tools ? { status: 400, body: { error: { message: "test-smart does not support tools" } } } : { text: '{"tool": "look", "input": {"at": "sea"}}' });
  const ai = await model("compatible", act);
  const made = await ai.complete({ ...plain, tools });
  assert.deepEqual(made.calls, [{ name: "look", input: { at: "sea" } }]);
  ai.fake.close();
  const talk = await model("compatible", (body) => (body.tools ? act(body) : { text: '{"tool": "none", "input": {}}' }));
  assert.deepEqual((await talk.complete({ ...plain, tools })).calls, []);
  talk.fake.close();
});

test("a model that turns out to have no web search is not asked to search again", async () => {
  const ai = await model("openai", (body) => (body.tools ? { status: 400, body: PROVIDERS.openai.error(null, "Hosted tool 'web_search' is not supported with this model.", "tools") } : undefined));
  assert.equal(ai.canSearch("ask"), true);
  await assert.rejects(ai.complete({ ...plain, tier: "fast", web: 2 }), { kind: "no-web" });
  assert.equal(ai.canSearch("ask"), false);
  ai.fake.close();
});

test("text over maxInput loses its middle, and the log says only how much", async () => {
  const ai = await model("compatible", () => ({ text: "Yes." }), { maxInput: 2000 });
  await ai.complete({ ...plain, user: "START" + "x".repeat(5000) + "END" });
  const { content } = ai.fake.seen[0].messages[1];
  assert.ok(content.startsWith("START") && content.endsWith("END") && content.length < 2100);
  assert.deepEqual(ai.log, ["ai: 3008 characters left out, over maxInput"]);
  ai.fake.close();
});

test("one purpose can go to another provider, and only that one", async () => {
  const main = await fakeProvider("openai", () => ({ text: "main" }));
  const local = await fakeProvider("compatible", () => ({ text: "local" }));
  const settings = aiSettings(JSON.stringify({ ai: { ...main.spec.ai, use: { cards: local.spec.ai, ask: { models: { smart: "other" } } } } }), { ...main.env, ...local.env });
  const ai = languageModel(settings, { log() {} });
  assert.equal((await ai.complete({ ...plain, purpose: "cards" })).text, "local");
  assert.equal((await ai.complete({ ...plain, purpose: "translate" })).text, "main");
  await ai.complete(plain);
  assert.deepEqual(main.seen.map((body) => body.model), ["test-smart", "other"]);
  assert.equal(ai.canSearch("cards"), false);
  assert.equal(ai.canSearch("ask"), true);
  main.close();
  local.close();
});

test("settings that are wrong are refused in plain words, and nothing falls back to Claude", () => {
  const env = { OPENAI_API_KEY: KEY, GEMINI_API_KEY: KEY };
  const models = { smart: "m" };
  for (const [ai, words, given = env] of [
    [{ provider: "opnai" }, /"provider" in "ai" must be one of: anthropic, openai, gemini, compatible/],
    [{ provider: "openai" }, /needs a model name/],
    [{ provider: "openai", models: { smart: "<model for answers>" } }, /not a model name yet/],
    [{ provider: "openai", models: { smart: "m", big: "x" } }, /takes smart, fast and draft/],
    [{ provider: "openai", models }, /OPENAI_API_KEY is not set/, {}],
    [{ provider: "gemini", models }, /GEMINI_API_KEY is not set/, {}],
    [{ provider: "gemini", models }, /character that cannot be in a key/, { GEMINI_API_KEY: "a b" }],
    [{ provider: "openai", models, apiKey: KEY }, /Keys do not go in local\.json/],
    [{ provider: "openai", models, serch: true }, /does not know: "serch"/],
    [{ provider: "openai", models, baseUrl: "https://x.example" }, /only for the provider "compatible"/],
    [{ provider: "compatible", models }, /needs the address/],
    [{ provider: "compatible", models, baseUrl: "http://ai.example.com/v1" }, /must use https/],
    [{ provider: "compatible", models, baseUrl: "https://me:pw@ai.example.com/v1" }, /address alone/],
    [{ provider: "compatible", models, baseUrl: "file:///etc/passwd" }, /must start with http/],
    [{ provider: "compatible", models, baseUrl: "http://127.0.0.1:1/v1", search: true }, /"search".*not possible/],
    [{ provider: "openai", models, maxOutput: "lots" }, /whole number/],
    [{ provider: "openai", models, use: { translation: {} } }, /"use" has "translation". It takes: cards, ask, translate/],
    [{ provider: "openai", models, use: { cards: { provider: "gemini" } } }, /"ai\.use\.cards" needs a model name/],
    [{ provider: "openai", models, assistant: "R2-D2" }, /letters only/],
    [[], /must be a group of settings/],
  ]) {
    const settings = aiSettings(JSON.stringify({ ai }), given);
    assert.match(settings.problem, words);
    assert.equal(settings.main, null);
    assert.ok(!settings.problem.includes(KEY));
  }
  assert.match(aiSettings("{ nope", env).problem, /not valid JSON/);
});

test("with nothing set it is Claude, with the models it always had", () => {
  for (const text of [null, "{}", '{"glassesName": "x"}']) {
    const settings = aiSettings(text, {});
    assert.deepEqual(settings.main.models, { smart: "claude-opus-5-5", fast: "claude-haiku-5-5", draft: "claude-sonnet-5-6" });
    assert.equal(settings.name, "Claude");
    assert.equal(languageModel(settings).summary(), "");
  }
  assert.equal(aiSettings(null, { GLASSES_QUICK_MODEL: "other" }).main.models.fast, "other");
});

test("the settings can be written out without the key", () => {
  const settings = aiSettings(JSON.stringify({ ai: PROVIDERS.openai.ai }), { OPENAI_API_KEY: KEY });
  assert.equal(settings.main.key, KEY);
  assert.ok(!JSON.stringify(settings).includes(KEY) && !inspect(settings, { depth: 9 }).includes(KEY));
});

test("a home server may be spoken to over http, by any of its usual names", () => {
  for (const at of ["http://localhost:11434/v1", "http://192.168.1.20:1234/v1", "http://100.101.102.103/v1", "http://desk:8080/v1", "http://desk.tail1234.ts.net/v1", "http://[::1]:8080/v1", "https://ai.example.com/v1"]) {
    assert.equal(aiSettings(JSON.stringify({ ai: { provider: "compatible", models: { smart: "m" }, baseUrl: at } }), {}).problem, "", at);
  }
});

test("the example file is valid as it is and leaves the relay on Claude; each example only wants its names", () => {
  const text = fs.readFileSync(path.join(relayDir, "local.example.json"), "utf8");
  assert.equal(aiSettings(text, {}).problem, "");
  const file = JSON.parse(text);
  const examples = Object.keys(file).filter((name) => name.startsWith("example ai"));
  assert.equal(examples.length, 4);
  for (const name of examples) {
    const filled = JSON.parse(JSON.stringify({ ai: file[name] }).replace(/<[^>]*>/g, "a-model"));
    assert.equal(aiSettings(JSON.stringify(filled), { OPENAI_API_KEY: KEY, GEMINI_API_KEY: KEY }).problem, "", name);
  }
});

test("a relay with settings that need fixing still runs, says so, and asks nobody", async () => {
  const relay = await startRelay({ config: { ai: { provider: "openai", models: { smart: "m" } } }, frozen: false, env: { ANTHROPIC_API_KEY: "test-key-not-real", ANTHROPIC_BASE_URL: "http://127.0.0.1:9" } });
  try {
    assert.match(relay.output, /AI is off: OpenAI is chosen, but OPENAI_API_KEY is not set/);
    const { status, body } = await relay.send("POST", "/api/ask", { question: "Hello?" });
    assert.equal(status, 503);
    assert.match(body.error, /AI settings need fixing: OpenAI is chosen/);
    assert.equal((await relay.get("/api/meetings")).status, 200);
  } finally {
    await relay.stop();
  }
});

test("a name of one's own is what it goes by and what it is called with", async () => {
  const relay = await startRelay({ config: { ai: { ...PROVIDERS.compatible.ai, baseUrl: "http://127.0.0.1:9/v1", assistant: "Jarvis" } }, frozen: false });
  try {
    assert.equal((await relay.get("/api/wake-phrase")).body.phrase, "Hey Jarvis");
    assert.equal((await relay.get("/api/health")).body.assistant, "Jarvis");
  } finally {
    await relay.stop();
  }
});

test("what is wrong with an answer is said by place, never by what stood there", () => {
  assert.equal(misfit(schema, { lines: ["a", 5] }), '"lines"[1] must be a string');
  assert.equal(misfit(schema, {}), '"lines" is missing from the answer');
  assert.equal(misfit({ type: "string", enum: ["a", "b"] }, "secret"), "the answer must be one of a, b");
});

test("check-ai asks each model once, says what the provider said, and never shows the key", async () => {
  const run = async (fake) => {
    const local = path.join(fs.mkdtempSync(path.join(process.env.TMPDIR || "/tmp", "glasses-check-ai-")), "local.json");
    fs.writeFileSync(local, JSON.stringify({ ai: fake.spec.ai }));
    const child = spawn(process.execPath, ["check-ai.mjs"], { cwd: relayDir, env: { PATH: process.env.PATH, HOME: "/nonexistent", GLASSES_LOCAL_CONFIG: local, ...fake.env } });
    let output = "";
    child.stdout.on("data", (chunk) => { output += chunk; });
    child.stderr.on("data", (chunk) => { output += chunk; });
    const code = await new Promise((resolve) => child.once("exit", resolve));
    fs.rmSync(path.dirname(local), { recursive: true });
    fake.close();
    return { code, output };
  };
  for (const name of NAMES) {
    const good = await fakeProvider(name, () => ({ text: "OK" }));
    const { code, output } = await run(good);
    assert.equal(code, 0, output);
    assert.equal(good.seen.length, 2);
    assert.match(output, /smart "test-smart": answers/);
    assert.match(output, /goes by the name Assistant/);
    const bad = await fakeProvider(name, () => ({ status: 401, body: PROVIDERS[name].error("invalid_api_key", `Incorrect API key provided: ${KEY} (sk-test-********OWN)`) }));
    const failed = await run(bad);
    assert.equal(failed.code, 1);
    assert.match(failed.output, /did not accept the relay's key.*Incorrect API key provided: \(key\)/);
    assert.ok(!failed.output.includes("sk-test"));
  }
});
