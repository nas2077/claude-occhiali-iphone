// Google's Gemini, through the Interactions API, which its documentation gives as the one to use (generateContent
// is called legacy there). Field names are from aistudio.google.com/api-reference/interactions-api and
// aistudio.google.com/docs/api-errors, read in December 2026.
import { failed } from "./llm-http.mjs";

const STOPS = { completed: "end", requires_action: "tool", incomplete: "max" };

export function interactions(choice, model) {
  const read = (value) => {
    if (value.error || value.status === "failed") throw failed(choice.label, model, 0, value.error ?? {});
    if (!Array.isArray(value.steps)) return null;
    const last = value.steps.findLastIndex((step) => /^google_search_/.test(step.type));
    const calls = value.steps.filter((step) => step.type === "function_call").map(({ name, arguments: input }) => ({ name, input: input ?? {} }));
    return {
      text: value.steps.slice(last + 1).filter((step) => step.type === "model_output").flatMap((step) => step.content ?? [])
        .filter((part) => part.type === "text").map((part) => part.text).join("").trim(),
      calls, stop: calls.length ? "tool" : STOPS[value.status] ?? "other", cached: value.usage?.total_cached_tokens || 0,
    };
  };
  return {
    build({ system, user, limit, effort, tools, web, schema, json, stream }) {
      return {
        url: `${choice.base}/interactions${stream ? "?alt=sse" : ""}`,
        headers: { "x-goog-api-key": choice.key, "api-revision": "2026-05-20" },
        body: {
          model, system_instruction: system, input: user,
          // Otherwise Google keeps each exchange for later requests to refer to.
          store: false,
          generation_config: { max_output_tokens: limit, ...(effort ? { thinking_level: effort } : {}) },
          ...(web ? { tools: [{ type: "google_search" }] } : {}),
          ...(tools ? { tools: tools.map(({ name, description, input_schema }) => ({ type: "function", name, description, parameters: input_schema })) } : {}),
          ...(schema || json ? { response_format: { type: "text", mime_type: "application/json", ...(schema ? { schema } : {}) } } : {}),
          ...(stream ? { stream: true } : {}),
        },
      };
    },
    read,
    async gather(events) {
      let text = "";
      for await (const event of events) {
        if (event.event_type === "error") throw failed(choice.label, model, 0, event.error ?? {});
        // The deltas of its thinking are of another type.
        if (event.event_type === "step.delta" && event.delta?.type === "text") text += event.delta.text ?? "";
        if (event.event_type === "interaction.completed") {
          if (event.interaction?.status === "failed") throw failed(choice.label, model, 0, event.interaction.error ?? {});
          return { text: text.trim(), calls: [], stop: STOPS[event.interaction?.status] ?? "other", cached: event.interaction?.usage?.total_cached_tokens || 0 };
        }
      }
      return undefined;
    },
  };
}
