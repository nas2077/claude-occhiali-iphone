// Claude, through Anthropic's SDK. test/claude-requests.test.mjs holds every request to what it was before other
// providers were added, byte for byte: the order of the fields is part of that.
import Anthropic from "@anthropic-ai/sdk";
import { jsonSchemaOutputFormat } from "@anthropic-ai/sdk/helpers/json-schema";

const FALLBACK_BETA = "server-side-fallback-2026-07-01";
const STOPS = { end_turn: "end", max_tokens: "max", refusal: "refusal", tool_use: "tool" };

// Credentials come from the environment (ANTHROPIC_API_KEY) or an `ant auth login` profile.
let client = null;
const claude = () => (client ??= new Anthropic());

const words = (blocks) => blocks.filter((block) => block.type === "text").map((block) => block.text).join("").trim();

export async function askClaude(choice, { tier, system, user, maxTokens, effort, quickly, cache, tools, web, schema, stream, fallbacks, timeout, retries }) {
  const model = choice.models[tier];
  // Only the main model is told how hard to think.
  const hard = effort && model === choice.models.smart ? { effort } : {};
  const params = {
    model,
    max_tokens: maxTokens,
    ...(fallbacks ? { betas: [FALLBACK_BETA], fallbacks: "default" } : {}),
    ...(!schema && hard.effort ? { output_config: hard } : {}),
    ...(quickly ? { thinking: { type: "disabled" } } : {}),
    // Marked to be kept ready between requests instead of being read afresh each time.
    system: cache ? [{ type: "text", text: system, cache_control: { type: "ephemeral" } }] : system,
    ...(web ? { tools: [{ type: "web_search_20260318", name: "web_search", max_uses: web }] } : tools ? { tools } : {}),
    messages: [{ role: "user", content: user }],
    ...(schema ? { output_config: { ...hard, format: jsonSchemaOutputFormat(schema) } } : {}),
  };
  const options = timeout === undefined ? undefined : { timeout, maxRetries: retries };
  let message;
  if (schema) message = await claude().messages.parse(params, options);
  else if (stream) message = await claude().beta.messages.stream(params, options).finalMessage();
  else if (fallbacks) message = await claude().beta.messages.create(params, options);
  else {
    // A long search can pause the turn; sending the same conversation back with what it has so far carries on.
    for (let turn = 0; turn < (web ? 3 : 1); turn += 1) {
      message = await claude().messages.create(params, options);
      if (message.stop_reason !== "pause_turn") break;
      params.messages = [{ role: "user", content: user }, { role: "assistant", content: message.content }];
    }
  }
  // After a search, what it wrote last: anything before that is it saying what it is about to look up.
  const from = web ? message.content.findLastIndex((block) => block.type !== "text") + 1 : 0;
  return {
    text: words(message.content.slice(from)), data: message.parsed_output ?? null,
    calls: message.content.filter((block) => block.type === "tool_use").map(({ name, input }) => ({ name, input })),
    stop: STOPS[message.stop_reason] ?? "other", cached: message.usage?.cache_read_input_tokens || 0,
  };
}

// What went wrong with a call to Claude, as { status, message } for the phone.
export function claudeFailure(error) {
  if (error instanceof Anthropic.AuthenticationError) return { status: 503, message: "The relay has no working Claude credentials." };
  if (error instanceof Anthropic.RateLimitError) return { status: 429, message: "Claude is rate limited. Try again in a moment." };
  if (error instanceof Anthropic.APIConnectionError) return { status: 503, message: "The relay can't reach the Claude API." };
  if (error instanceof Anthropic.APIError) return { status: 502, message: `Claude API error ${error.status ?? ""}`.trim() };
  // No credentials at all: the SDK throws a plain Error before any request is sent.
  return { status: 503, message: "The relay has no working Claude credentials." };
}
export const fromClaude = (error) => error instanceof Anthropic.APIError;
