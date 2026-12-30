// OpenAI, through its Responses API, and any server that speaks OpenAI's Chat Completions: Ollama, LM Studio,
// llama.cpp and many hosted ones. Field names are from developers.openai.com/api/reference, docs.ollama.com and
// the llama.cpp server's README, read in December 2026.
import { failed } from "./llm-http.mjs";

const bearer = (choice) => (choice.key ? { authorization: `Bearer ${choice.key}` } : {});
const parse = (text) => {
  try {
    const value = JSON.parse(text);
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
};

export function responses(choice, model) {
  const read = (value) => {
    if (value.status === "failed" || value.error) throw failed(choice.label, model, 0, value.error ?? {});
    if (!Array.isArray(value.output)) return null;
    // After a search, what it wrote last.
    const last = value.output.findLastIndex((item) => item.type === "web_search_call");
    const said = value.output.slice(last + 1).filter((item) => item.type === "message").flatMap((item) => item.content ?? []);
    const calls = value.output.filter((item) => item.type === "function_call").map((item) => ({ name: item.name, input: parse(item.arguments) }));
    const why = value.incomplete_details?.reason;
    const refused = said.some((part) => part.type === "refusal") || why === "content_filter";
    return {
      text: said.filter((part) => part.type === "output_text").map((part) => part.text).join("").trim(), calls,
      stop: refused ? "refusal" : value.status === "incomplete" ? (why === "max_output_tokens" ? "max" : "other") : calls.length ? "tool" : "end",
      cached: value.usage?.input_tokens_details?.cached_tokens || 0,
    };
  };
  return {
    build({ system, user, limit, effort, tools, web, schema, json, stream }) {
      return {
        url: `${choice.base}/responses`,
        headers: bearer(choice),
        body: {
          model, instructions: system, input: user, max_output_tokens: limit,
          // Otherwise OpenAI keeps each answer for a month.
          store: false,
          ...(effort ? { reasoning: { effort } } : {}),
          ...(web ? { tools: [{ type: "web_search" }], max_tool_calls: web } : {}),
          ...(tools ? { tools: tools.map(({ name, description, input_schema }) => ({ type: "function", name, description, parameters: input_schema, strict: true })) } : {}),
          ...(schema ? { text: { format: { type: "json_schema", name: "reply", schema, strict: true } } } : json ? { text: { format: { type: "json_object" } } } : {}),
          ...(stream ? { stream: true } : {}),
        },
      };
    },
    read,
    async gather(events) {
      let text = "";
      for await (const event of events) {
        if (event.type === "response.output_text.delta") text += event.delta ?? "";
        else if (event.type === "error") throw failed(choice.label, model, 0, event.error ?? event);
        else if (event.type === "response.failed") throw failed(choice.label, model, 0, event.response?.error ?? {});
        else if (event.type === "response.completed" || event.type === "response.incomplete") {
          const made = read(event.response ?? {});
          return made && { ...made, text: made.text || text.trim() };
        }
      }
      return undefined;
    },
  };
}

// Some models on a server of one's own write their thinking in front of the answer. An answer that never came
// out of its thinking is no answer.
export function withoutThinking(text) {
  const end = text.lastIndexOf("</think>");
  if (end >= 0) return text.slice(end + 8).trim();
  return /^\s*<think>/.test(text) ? "" : text.trim();
}

export function completions(choice, model) {
  const stops = (reason, calls) => (reason === "content_filter" ? "refusal" : reason === "length" ? "max" : calls.length ? "tool" : "end");
  return {
    build({ system, user, limit, effort, tools, schema, json, stream }) {
      return {
        url: `${choice.base}/chat/completions`,
        headers: bearer(choice),
        body: {
          model, messages: [{ role: "system", content: system }, { role: "user", content: user }],
          // The newer max_completion_tokens is not known to every such server.
          max_tokens: limit,
          ...(effort ? { reasoning_effort: effort } : {}),
          ...(tools ? { tools: tools.map(({ name, description, input_schema }) => ({ type: "function", function: { name, description, parameters: input_schema } })) } : {}),
          ...(schema ? { response_format: { type: "json_schema", json_schema: { name: "reply", strict: true, schema } } } : json ? { response_format: { type: "json_object" } } : {}),
          stream: Boolean(stream),
        },
      };
    },
    read(value) {
      if (value.error) throw failed(choice.label, model, 0, typeof value.error === "string" ? { message: value.error } : value.error);
      const first = value.choices?.[0];
      if (!first?.message) return null;
      const calls = (first.message.tool_calls ?? []).filter((call) => call.function).map(({ function: { name, arguments: given } }) => ({ name, input: typeof given === "string" ? parse(given) : given ?? {} }));
      return {
        text: withoutThinking(first.message.content ?? ""), calls,
        stop: first.message.refusal ? "refusal" : stops(first.finish_reason, calls), cached: value.usage?.prompt_tokens_details?.cached_tokens || 0,
      };
    },
    async gather(events) {
      let text = "";
      let refused = false;
      let reason = "";
      for await (const event of events) {
        if (event.error) throw failed(choice.label, model, 0, typeof event.error === "string" ? { message: event.error } : event.error);
        const first = event.choices?.[0];
        text += first?.delta?.content ?? "";
        if (first?.delta?.refusal) refused = true;
        if (first?.finish_reason) reason = first.finish_reason;
      }
      return reason ? { text: withoutThinking(text), calls: [], stop: refused ? "refusal" : stops(reason, []), cached: 0 } : undefined;
    },
  };
}
