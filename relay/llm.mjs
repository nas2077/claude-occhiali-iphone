// The one way the relay asks a language model anything. The callers say what for, how good and how long; which
// provider answers is in llm-config.mjs, and how each is spoken to in llm-claude.mjs, llm-openai.mjs and
// llm-gemini.mjs. What a provider or a model cannot do is worked around here, so no caller has to know.
import { askClaude, claudeFailure, fromClaude } from "./llm-claude.mjs";
import { interactions } from "./llm-gemini.mjs";
import { AiError, post } from "./llm-http.mjs";
import { completions, responses } from "./llm-openai.mjs";

const WIRES = { openai: responses, gemini: interactions, compatible: completions };
const TEN_MINUTES = 600000;

// --- JSON of a given form ---------------------------------------------------------------------------------------

// What is wrong with `value` for `schema`, or "". Knows the parts of JSON Schema the relay uses. Fields nobody
// asked for are taken out; the reason names places, never what stood there.
export function misfit(schema, value, at = "the answer") {
  if (schema.type === "string") {
    if (typeof value !== "string") return `${at} must be a string`;
    return schema.enum && !schema.enum.includes(value) ? `${at} must be one of ${schema.enum.join(", ")}` : "";
  }
  if (schema.type === "array") {
    if (!Array.isArray(value)) return `${at} must be a list`;
    for (const [index, item] of value.entries()) {
      const wrong = misfit(schema.items, item, `${at}[${index}]`);
      if (wrong) return wrong;
    }
    return "";
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) return `${at} must be an object`;
  for (const name of Object.keys(value)) if (!Object.hasOwn(schema.properties, name)) delete value[name];
  for (const [name, inner] of Object.entries(schema.properties)) {
    if (!Object.hasOwn(value, name)) return `"${name}" is missing from ${at}`;
    const wrong = misfit(inner, value[name], `"${name}"`);
    if (wrong) return wrong;
  }
  return "";
}

// The object in `text`, whatever stands around it (a code fence, a word of greeting): { data } or { wrong }.
export function objectIn(text, schema) {
  const from = text.indexOf("{");
  const to = text.lastIndexOf("}");
  let data;
  try {
    data = JSON.parse(from < 0 ? text : text.slice(from, to + 1));
  } catch {
    return { wrong: "it was not valid JSON" };
  }
  const wrong = misfit(schema, data);
  return wrong ? { wrong } : { data };
}

const inWords = (schema) => `\n\nReply with one JSON object and nothing else: no code fence, no words around it. It must fit this JSON Schema:\n${JSON.stringify(schema)}`;

// The tools put in words, for a model that has no way to call them.
const toolsInWords = (tools) =>
  "\n\nYou cannot call tools directly. Instead of anything else you were told to reply, reply with one JSON object: " +
  `{"tool": the name of the tool you would call or "none", "input": its input as an object}. The tools:\n` +
  tools.map((tool) => `- ${tool.name}: ${tool.description} Its input fits ${JSON.stringify(tool.input_schema)}`).join("\n");

function toolIn(text, tools) {
  try {
    const { tool, input } = JSON.parse(text.slice(text.indexOf("{"), text.lastIndexOf("}") + 1));
    return tools.some((one) => one.name === tool) ? [{ name: tool, input: input && typeof input === "object" ? input : {} }] : [];
  } catch {
    return [];
  }
}

// Links to where something was found, which the lens has no use for and no room for.
const LINK = String.raw`\[([^\]]*)\]\([^)\s]*\)`;
const withoutLinks = (text) => text
  .replace(new RegExp(String.raw`\s*\(${LINK}(?:[,;]?\s*${LINK})*\)`, "g"), "")
  .replace(new RegExp(LINK, "g"), (_link, title) => (/^[\w-]+(\.[\w-]+)+$/.test(title) ? "" : title)).trim();

// --- what a model turns out not to do -----------------------------------------------------------------------------

// Which of the extras in a request a provider's refusal is about, or "". Read from the field it names or, when it
// names none, from its words, which go no further than this.
export function blamed(error, used) {
  if (error.kind !== "request") return "";
  const about = `${error.param} ${error.code} ${error.detail}`.toLowerCase();
  if (used.has("web") && /web_search|google_search|search/.test(about)) return "web";
  if (used.has("effort") && /reasoning|thinking|effort/.test(about)) return "effort";
  if (used.has("schema") && /response_format|json_schema|schema|structured|text\.format/.test(about)) return "schema";
  if (used.has("json") && /response_format|json_object|json mode|text\.format|mime/.test(about)) return "json";
  if (used.has("tools") && /tool|function/.test(about)) return "tools";
  return "";
}

export function languageModel(settings, { log = console.log } = {}) {
  const { main, uses, name, problem } = settings;
  const chosen = (purpose) => uses[purpose] ?? main;
  // What each model has refused, so it is found out once and not at every request.
  const gaps = new Map();
  const missing = (choice, model) => {
    const id = `${choice.provider} ${choice.base} ${model}`;
    if (!gaps.has(id)) gaps.set(id, new Set());
    return gaps.get(id);
  };

  async function overHttp(choice, asked) {
    const { tier, quickly, effort, tools, web, schema, maxTokens, timeout, retries } = asked;
    const model = choice.models[tier];
    const without = missing(choice, model);
    const wire = WIRES[choice.provider](choice, model);
    // What a model thinks before it answers counts towards the most it may write, so there is room for that too.
    const limit = Math.min(maxTokens + (quickly ? 4000 : 25000), choice.maxOutput);
    let user = asked.user;
    if (choice.maxInput && user.length > choice.maxInput) {
      const head = Math.floor(choice.maxInput / 5);
      log(`ai: ${user.length - choice.maxInput} characters left out, over maxInput`);
      user = `${user.slice(0, head)}\n[... some of it left out ...]\n${user.slice(head - choice.maxInput)}`;
    }
    for (;;) {
      const words = tools && without.has("tools");
      const strict = schema && !without.has("schema");
      const loose = ((schema && !strict) || words) && !without.has("json");
      // The names for how hard to think differ from server to server, so one of one's own is told only what is in quickEffort.
      const hard = without.has("effort") ? "" : choice.provider === "compatible" ? (quickly ? choice.quickEffort : "") : quickly ? choice.quickEffort : effort || "low";
      if (web && without.has("web")) throw new AiError("no-web", 501, `${choice.label} cannot search the web with this model.`);
      // A server that takes the schema and quietly ignores it is common enough to say it in words there as well.
      const system = asked.system + (schema && (!strict || choice.provider === "compatible") ? inWords(schema) : "") + (words ? toolsInWords(tools) : "");
      const stream = !tools && !web && (asked.stream || maxTokens >= 4000);
      const { url, headers, body } = wire.build({ system, user, limit, effort: hard, web, tools: words ? null : tools, schema: strict ? schema : null, json: loose, stream });
      const used = new Set([web && "web", hard && "effort", strict && "schema", loose && "json", tools && !words && "tools"].filter(Boolean));
      try {
        const made = await post({
          url, headers, body, label: choice.label, model, read: wire.read, gather: stream ? wire.gather : null,
          timeout: timeout === undefined ? TEN_MINUTES : choice.quickSeconds * 1000, retries: retries ?? 2,
        });
        return { data: null, ...made, ...(words ? { calls: toolIn(made.text, tools) } : {}), ...(web ? { text: withoutLinks(made.text) } : {}) };
      } catch (error) {
        const gap = error instanceof AiError ? blamed(error, used) : "";
        if (!gap) throw error;
        without.add(gap);
        log(`ai: "${model}" does not take ${{ web: "web search", effort: "a thinking setting", schema: "a JSON schema", json: "JSON mode", tools: "tools" }[gap]}; going on without`);
      }
    }
  }

  // Asks for `purpose` (see PURPOSES in llm-config.mjs) and gives { text, data, calls, stop, cached }: `data` is the
  // object asked for with `schema`, or null; `calls` the tools reached for, as { name, input }; `stop` is "end",
  // "max" (ran out of room), "refusal", "tool" or "other".
  //   tier       "smart", "fast" or "draft"
  //   effort     "low", "medium" or "high": how hard to think. `quickly` is not at all, or as little as it can
  //   cache      the system text is the same every time and worth keeping ready
  //   tools      [{ name, description, input_schema }]; web: how many searches it may make
  //   timeout    in ms, for what is worth nothing late; with other providers their own quickSeconds counts instead
  //   fallbacks  Claude only: another Claude model answers when this one cannot
  async function complete(asked) {
    if (problem) throw new AiError("settings", 503, `The relay's AI settings need fixing: ${problem}`);
    const choice = chosen(asked.purpose);
    if (choice.provider === "anthropic") return askClaude(choice, asked);
    if (asked.web && !choice.search) throw new AiError("no-web", 501, `Web search is not turned on for ${choice.label}.`);
    let made;
    try {
      made = await overHttp(choice, asked);
    } catch (error) {
      if (error.kind === "blocked") return { text: "", data: null, calls: [], stop: "refusal", cached: 0 };
      throw error;
    }
    if (!asked.schema || made.stop !== "end") return made;
    let { data, wrong } = objectIn(made.text, asked.schema);
    if (wrong) {
      // Asked once more, told what was the matter. A second bad answer is given up on.
      log(`ai: the JSON for ${asked.purpose} did not fit; asked again`);
      made = await overHttp(choice, { ...asked, user: `${asked.user}\n\nYour last answer could not be used: ${wrong}. It was:\n${made.text.slice(0, 4000)}\n\nAnswer again, with only the JSON object asked for.` });
      ({ data } = objectIn(made.text, asked.schema));
    }
    return { ...made, data: made.stop === "end" ? data ?? null : null };
  }

  return {
    complete, name, problem,
    label: (purpose) => (problem ? "The AI" : chosen(purpose).label),
    model: problem ? "" : main.models.smart,
    isClaude: !problem && main.provider === "anthropic",
    canSearch: (purpose) => {
      if (problem) return false;
      const choice = chosen(purpose);
      return choice.search && !gaps.get(`${choice.provider} ${choice.base} ${choice.models.fast}`)?.has("web");
    },
    // An error as { status, message } for the phone, or null when it already is one.
    failure: (error) => (error?.status && !fromClaude(error) ? null : claudeFailure(error)),
    // The same in a few words for the log.
    brief: (error) => (fromClaude(error) ? `Claude API error ${error.status ?? ""}` : error instanceof AiError ? error.message : error.name),
    // One line on what is set, for the log at the start. Empty for Claude alone, which needs no telling.
    summary: () => {
      if (problem) return `AI is off: ${problem}`;
      if (main.provider === "anthropic" && !Object.keys(uses).length) return "";
      const one = (choice) => `${choice.provider} (${[...new Set(Object.values(choice.models))].join(", ")})`;
      return `AI: ${one(main)}${Object.entries(uses).map(([purpose, choice]) => `; ${purpose}: ${one(choice)}`).join("")}`;
    },
  };
}
