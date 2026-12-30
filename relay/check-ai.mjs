// `npm run check-ai`: asks each configured model one tiny question, to see that the key, the address and the
// model names are right. Nothing of yours is sent. It costs a fraction of a cent with a paid provider, so the
// relay never does it by itself.
import path from "node:path";
import { PURPOSES, readAiSettings } from "./llm-config.mjs";
import { languageModel } from "./llm.mjs";

const settings = readAiSettings(process.env.GLASSES_LOCAL_CONFIG || path.join(import.meta.dirname, "local.json"));
if (settings.problem) {
  console.log(`The settings need fixing: ${settings.problem}`);
  process.exit(1);
}
const ai = languageModel(settings, { log: (line) => console.log("  " + line.replace(/^ai: /, "")) });

// What a provider says of a failure can repeat the key, whole or with its middle left out.
const keys = [settings.main, ...Object.values(settings.uses)].map((choice) => choice.key).concat(process.env.ANTHROPIC_API_KEY).filter(Boolean);
const safe = (text) => keys.reduce((said, key) => said.replaceAll(key, "(key)"), String(text)).replace(/\b(sk|AIza|AQ)[-_.\w*]{6,}/g, "(key)").replace(/\s+/g, " ").slice(0, 300);

const seen = new Set();
let bad = 0;
for (const purpose of ["", ...Object.keys(settings.uses)]) {
  const choice = settings.uses[purpose] ?? settings.main;
  const what = purpose ? PURPOSES[purpose] : "everything not listed below";
  console.log(`${choice.provider}${choice.provider === "compatible" ? ` at ${choice.base}` : ""}: ${what}`);
  for (const tier of ["smart", "fast", "draft"]) {
    const model = choice.models[tier];
    const id = `${choice.provider} ${choice.base} ${model}`;
    if (seen.has(id)) continue;
    seen.add(id);
    const began = Date.now();
    try {
      // A purpose with nothing of its own goes to the main provider.
      const free = purpose || Object.keys(PURPOSES).find((name) => !settings.uses[name]);
      if (!free) break;
      const made = await ai.complete({ purpose: free, tier, system: "This is a test of the connection.", user: "Reply with the word OK.", maxTokens: 200, effort: "low", retries: 0 });
      const ok = Boolean(made.text);
      if (!ok) bad += 1;
      console.log(`  ${tier} "${model}": ${ok ? `answers, in ${Date.now() - began} ms` : `answered with nothing (${made.stop})`}`);
    } catch (error) {
      bad += 1;
      const said = ai.failure(error)?.message ?? error.message;
      console.log(`  ${tier} "${model}": ${safe(said)}${error.detail || error.status ? ` The provider said: ${safe(error.detail || error.message)}` : ""}`);
    }
  }
}
console.log(bad ? `${bad} did not work.` : `All answer. The assistant goes by the name ${settings.name}.`);
process.exitCode = bad ? 1 : 0;
