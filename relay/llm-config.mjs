// Which language model the relay asks, from the `ai` part of local.json and the environment. With nothing set it
// is Claude, as it always was. A setting that is wrong turns the model off with a plain reason: the relay never
// falls back to another provider, because that would send what was heard somewhere nobody chose.
import fs from "node:fs";

// What the relay asks a model for, by the name a person can give a provider of its own under `use`.
export const PURPOSES = {
  cards: "cards from what is overheard, and what they look up",
  ask: "questions asked aloud",
  translate: "live translation",
  notes: "short notes during a meeting or a day of listening",
  summaries: "meeting write-ups, to-dos and reminders",
  memory: "days and weeks written up, the briefing, nudges and lines before a meeting",
  agents: "what a coding agent last said",
};

export const LABELS = { anthropic: "Claude", openai: "OpenAI", gemini: "Gemini", compatible: "The AI server" };
const KEYS = { openai: "OPENAI_API_KEY", gemini: "GEMINI_API_KEY", compatible: "GLASSES_AI_API_KEY" };
const CLAUDE_MODELS = { smart: "claude-opus-5-5", fast: "claude-haiku-5-5", draft: "claude-sonnet-5-6" };
const CLAUDE_ENV = { smart: "GLASSES_MODEL", fast: "GLASSES_QUICK_MODEL", draft: "GLASSES_DRAFT_MODEL" };
const FIELDS = ["provider", "models", "baseUrl", "search", "quickEffort", "quickSeconds", "maxOutput", "maxInput"];
const NUMBERS = { quickSeconds: [1, 120], maxOutput: [256, 1000000], maxInput: [2000, 10000000] };

class Wrong extends Error {}
const wrong = (text) => { throw new Wrong(text); };
const plainObject = (value) => Boolean(value) && typeof value === "object" && !Array.isArray(value);

// Plain http is for this machine and one's own network. What was heard does not cross the internet in the clear.
function nearby(host) {
  const name = host.replace(/^\[|\]$/g, "").toLowerCase();
  if (name === "localhost" || /\.(localhost|local|lan|internal|ts\.net)$/.test(name) || /^[a-z0-9-]+$/.test(name)) return true;
  if (name === "::1" || /^f[cd][0-9a-f]{2}:/.test(name) || /^fe80:/.test(name)) return true;
  const four = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(name);
  if (!four) return false;
  const [a, b] = [Number(four[1]), Number(four[2])];
  return a === 127 || a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254);
}

export function checkUrl(given, name) {
  let url;
  try {
    url = new URL(given);
  } catch {
    wrong(`${name} is not a web address. It looks like http://127.0.0.1:11434/v1.`);
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") wrong(`${name} must start with http:// or https://.`);
  if (url.username || url.password || url.search || url.hash) wrong(`${name} must be the address alone, with no sign-in, "?" or "#" in it.`);
  if (url.protocol === "http:" && !nearby(url.hostname)) wrong(`${name} must use https://, because it is not on your own network.`);
  return url.href.replace(/\/+$/, "");
}

function checkFields(given, where, more = []) {
  if (!plainObject(given)) wrong(`"${where}" must be a group of settings in { }.`);
  for (const name of Object.keys(given)) {
    if (/key|token|secret|password/i.test(name)) wrong(`Keys do not go in local.json. Take "${name}" out of "${where}" and put the key in ~/.config/glasses-relay/env.`);
    if (![...FIELDS, ...more].includes(name)) wrong(`"${where}" has a setting the relay does not know: "${name}".`);
  }
}

// One provider with everything needed to ask it. `given` has been through checkFields.
function choice(given, where, env) {
  const provider = given.provider ?? "anthropic";
  if (!Object.hasOwn(LABELS, provider)) wrong(`"provider" in "${where}" must be one of: ${Object.keys(LABELS).join(", ")}.`);
  const models = given.models ?? {};
  if (!plainObject(models)) wrong(`"models" in "${where}" must be a group such as { "smart": "...", "fast": "..." }.`);
  for (const [tier, name] of Object.entries(models)) {
    if (!["smart", "fast", "draft"].includes(tier)) wrong(`"models" in "${where}" has "${tier}". It takes smart, fast and draft.`);
    if (typeof name !== "string" || !name.trim() || /[<>\s]/.test(name.trim())) wrong(`The "${tier}" model in "${where}" is not a model name yet. Put in the name your provider gives it.`);
  }
  const named = Object.fromEntries(Object.entries(models).map(([tier, name]) => [tier, name.trim()]));
  for (const [name, [least, most]] of Object.entries(NUMBERS)) {
    if (given[name] !== undefined && !(Number.isInteger(given[name]) && given[name] >= least && given[name] <= most)) wrong(`"${name}" in "${where}" must be a whole number from ${least} to ${most}.`);
  }
  if (given.search !== undefined && typeof given.search !== "boolean") wrong(`"search" in "${where}" must be true or false.`);
  if (given.quickEffort !== undefined && !/^[a-z]{2,12}$/.test(given.quickEffort)) wrong(`"quickEffort" in "${where}" must be one word, such as "low".`);
  if (given.baseUrl !== undefined && provider !== "compatible") wrong(`"baseUrl" in "${where}" is only for the provider "compatible".`);

  if (provider === "anthropic") {
    for (const name of FIELDS.slice(3)) if (given[name] !== undefined) wrong(`"${name}" in "${where}" does nothing with Claude. Take it out.`);
    // No key is looked for here: the SDK finds ANTHROPIC_API_KEY or an `ant auth login` sign-in by itself.
    const model = (tier) => env[CLAUDE_ENV[tier]] || named[tier] || CLAUDE_MODELS[tier];
    return { provider, label: LABELS.anthropic, models: { smart: model("smart"), fast: model("fast"), draft: model("draft") }, search: true };
  }

  if (!named.smart) wrong(`"${where}" needs a model name: "models": { "smart": "..." }.`);
  const key = (env[KEYS[provider]] || "").trim();
  if (!key && provider !== "compatible") wrong(`${LABELS[provider]} is chosen, but ${KEYS[provider]} is not set. Put it in ~/.config/glasses-relay/env.`);
  if (/[^\x21-\x7e]/.test(key)) wrong(`${KEYS[provider]} has a space or a character that cannot be in a key.`);
  if (provider === "compatible" && given.search) wrong(`"search" in "${where}" is not possible with "compatible": there is no web search the relay can ask it for.`);
  let base;
  if (provider === "compatible") {
    const at = given.baseUrl ?? env.GLASSES_AI_BASE_URL;
    if (!at) wrong(`"${where}" needs the address of the AI server: "baseUrl", or GLASSES_AI_BASE_URL in the environment.`);
    base = checkUrl(at, given.baseUrl ? `"baseUrl" in "${where}"` : "GLASSES_AI_BASE_URL");
  } else {
    // The addresses can be changed for the tests only.
    const [name, usual] = provider === "openai" ? ["GLASSES_OPENAI_URL", "https://api.openai.com/v1"] : ["GLASSES_GEMINI_URL", "https://generativelanguage.googleapis.com/v1beta"];
    base = env[name] ? checkUrl(env[name], name) : usual;
  }
  const fast = named.fast || named.smart;
  const made = {
    provider, label: LABELS[provider], base, models: { smart: named.smart, fast, draft: named.draft || fast },
    search: given.search === true, quickEffort: given.quickEffort ?? { openai: "low", gemini: "minimal" }[provider] ?? "",
    quickSeconds: given.quickSeconds ?? (provider === "compatible" ? 20 : 8),
    maxOutput: given.maxOutput ?? (provider === "compatible" ? 8192 : 32000), maxInput: given.maxInput ?? 0,
  };
  // Not listed with the rest, so that writing the settings out never writes the key out.
  Object.defineProperty(made, "key", { value: key, enumerable: false });
  return made;
}

// `text` is local.json as it stands, or null when there is none. Gives { main, uses, name, problem }.
export function aiSettings(text, env = process.env) {
  try {
    let file = {};
    if (text !== null) {
      try {
        file = JSON.parse(text);
      } catch {
        wrong("local.json is not valid JSON.");
      }
    }
    const given = file?.ai ?? {};
    checkFields(given, "ai", ["use", "assistant"]);
    const { use = {}, assistant, ...own } = given;
    if (!plainObject(use)) wrong('"use" in "ai" must be a group such as { "translate": { ... } }.');
    const main = choice(own, "ai", env);
    const uses = {};
    for (const [purpose, one] of Object.entries(use)) {
      const where = `ai.use.${purpose}`;
      if (!Object.hasOwn(PURPOSES, purpose)) wrong(`"use" has "${purpose}". It takes: ${Object.keys(PURPOSES).join(", ")}.`);
      checkFields(one, where);
      // With the same provider only what is different need be said.
      const same = !one.provider || one.provider === main.provider;
      uses[purpose] = choice(same ? { ...own, ...one, models: { ...own.models, ...one.models } } : one, where, env);
    }
    if (assistant !== undefined && !(typeof assistant === "string" && /^[\p{L}][\p{L} ]{0,23}$/u.test(assistant.trim()))) wrong('"assistant" must be a name of letters only, at most 24.');
    // The name goes with who answers the questions.
    const name = assistant?.trim() || ((uses.ask ?? main).provider === "anthropic" ? "Claude" : "Assistant");
    return { main, uses, name, problem: "" };
  } catch (error) {
    if (!(error instanceof Wrong)) throw error;
    return { main: null, uses: {}, name: "Assistant", problem: error.message };
  }
}

export function readAiSettings(file, env = process.env) {
  let text = null;
  try {
    text = fs.readFileSync(file, "utf8");
  } catch (error) {
    if (error.code !== "ENOENT") return { main: null, uses: {}, name: "Assistant", problem: "local.json could not be read." };
  }
  return aiSettings(text, env);
}
