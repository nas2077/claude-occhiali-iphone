// Asking a model over plain HTTP, for the providers that have no SDK here. Every failure becomes an AiError with
// words fit for the phone. What the provider wrote about it can hold part of the key or of what was sent, so it
// is never logged and never passed on: only `npm run check-ai`, which sends nothing private, shows `detail`.

export class AiError extends Error {
  constructor(kind, status, message, { detail = "", param = "", code = "" } = {}) {
    super(message);
    this.name = "AiError";
    this.kind = kind;
    this.status = status;
    for (const [name, value] of Object.entries({ detail, param, code })) Object.defineProperty(this, name, { value: String(value ?? ""), enumerable: false });
  }
}

const NO_CREDIT = /^(insufficient_quota|credit_balance_exhausted|payment_required|billing_hard_limit_reached|\w+_(spend|usage)_limit_exceeded)$/;
const BLOCKED = /^(safety|recitation|language|prohibited_content|spii|blocklist|content_blocked|content_filter|content_policy_violation|invalid_prompt)$/;

// `said` is the provider's own { code, message, param, type }, wherever it stood.
export function failed(label, model, status, said = {}) {
  const code = String(said.code ?? "").toLowerCase();
  const more = { detail: said.message, param: said.param, code };
  if (BLOCKED.test(code)) return new AiError("blocked", 422, `${label} declined that request.`, more);
  if (status === 402 || NO_CREDIT.test(code) || NO_CREDIT.test(String(said.type ?? ""))) return new AiError("credit", 503, `${label}: the account has no credit left or has reached its limit.`, more);
  if (status === 401 || status === 403 || code === "authentication") return new AiError("key", 503, `${label} did not accept the relay's key.`, more);
  if (status === 429 || code === "rate_limit_exceeded") return new AiError("rate", 429, `${label} is rate limited. Try again in a moment.`, more);
  if (status === 404) return new AiError("model", 502, `${label} does not know the model "${model}" or the address is wrong.`, more);
  if (status === 413 || (status === 400 && /context.{0,20}(length|window|size)|max(imum)?[_ ](\w+[_ ])?(tokens|context)|too many tokens|too long/i.test(`${code} ${said.param} ${said.message}`))) {
    return new AiError("length", 502, `${label}: that was too much text for the model "${model}".`, more);
  }
  if (status === 400 || status === 422 || status === 501) return new AiError("request", 502, `${label} did not accept the request.`, more);
  return new AiError("server", 502, `${label} error ${status || ""}`.trim() + ".", more);
}

const cut = (label) => new AiError("cut", 502, `${label} stopped in the middle of an answer.`);
const garbled = (label) => new AiError("garbled", 502, `${label} sent something the relay could not read.`);

function lost(label, error) {
  return error?.name === "TimeoutError" || error?.name === "AbortError"
    ? new AiError("timeout", 504, `${label} took too long to answer.`)
    : new AiError("reach", 503, `The relay can't reach ${label === "The AI server" ? "the AI server" : label}.`);
}

// How long to wait before trying again, or -1 when it is not worth it.
function pause(headers, tries) {
  if (headers?.get("x-should-retry") === "false") return -1;
  const ms = Number(headers?.get("retry-after-ms") || NaN);
  const after = headers?.get("retry-after") || "";
  const asked = ms > 0 ? ms : Number(after) > 0 ? Number(after) * 1000 : Date.parse(after) - Date.now();
  if (asked > 20000) return -1;
  return asked > 0 ? asked : 500 * 2 ** tries * (0.75 + Math.random() / 2);
}

// Each `data:` of a stream of server-sent events, as text. What comes after the last blank line is dropped: it
// was cut off.
async function* events(body) {
  const decoder = new TextDecoder();
  let left = "";
  for await (const chunk of body) {
    left += decoder.decode(chunk, { stream: true });
    // A line end split between two pieces waits for its other half.
    const whole = left.endsWith("\r") ? left.slice(0, -1) : left;
    const parts = whole.replace(/\r\n?/g, "\n").split("\n\n");
    left = parts.pop() + (left.endsWith("\r") ? "\r" : "");
    for (const part of parts) {
      const data = part.split("\n").filter((line) => line.startsWith("data:")).map((line) => line.slice(5).replace(/^ /, "")).join("\n");
      if (data) yield data;
    }
  }
}

// Posts `body` and gives what `read` makes of the JSON that comes back, or with `gather` of the stream of events.
// `gather` returns undefined when the stream ended before the answer did.
export async function post({ url, headers, body, label, model, timeout, retries, read, gather }) {
  for (let tries = 0; ; tries += 1) {
    const signal = AbortSignal.timeout(timeout);
    let error;
    let wait = 0;
    try {
      // A redirect is refused: the key and what was heard go to the address that was set and no other.
      const response = await fetch(url, { method: "POST", headers: { "content-type": "application/json", ...headers }, body: JSON.stringify(body), signal, redirect: "error" });
      if (response.ok) {
        if (gather && /event-stream/.test(response.headers.get("content-type") || "")) {
          let made;
          try {
            made = await gather(parsed(events(response.body), label));
          } catch (broken) {
            if (broken instanceof AiError) throw broken;
            throw signal.aborted ? lost(label, signal.reason) : cut(label);
          }
          if (!made) throw cut(label);
          return made;
        }
        const text = await response.text();
        let value;
        try {
          value = JSON.parse(text);
        } catch {
          throw garbled(label);
        }
        const made = value && typeof value === "object" ? read(value) : null;
        if (!made) throw garbled(label);
        return made;
      }
      const said = await response.json().then((value) => (Array.isArray(value) ? value[0] : value)?.error ?? {}, () => ({}));
      error = failed(label, model, response.status, typeof said === "string" ? { message: said } : said);
      if (![408, 409, 429].includes(response.status) && response.status < 500) throw error;
      if (error.kind === "credit" || response.status === 501) throw error;
      wait = pause(response.headers, tries);
    } catch (caught) {
      if (caught instanceof AiError) throw caught;
      error = lost(label, signal.aborted ? signal.reason : caught);
      if (error.kind === "timeout") throw error;
      wait = pause(null, tries);
    }
    if (tries >= retries || wait < 0) throw error;
    await new Promise((resolve) => setTimeout(resolve, wait));
  }
}

async function* parsed(stream, label) {
  for await (const data of stream) {
    if (data.trim() === "[DONE]") return;
    let value;
    try {
      value = JSON.parse(data);
    } catch {
      throw garbled(label);
    }
    yield value;
  }
}
