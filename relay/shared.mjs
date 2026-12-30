// The prompts and rules this relay shares with Lens without a relay: ../shared/prompts. What is in rules.mjs is
// given its old names back by wake.mjs, cards.mjs, timers.mjs, recall.mjs, own.mjs and translate.mjs.
import fs from "node:fs";
import path from "node:path";
import "../shared/prompts/rules.mjs";

const folder = path.join(import.meta.dirname, "../shared/prompts");
export const rules = globalThis.GlassesRules;
rules.load(fs.readFileSync(path.join(folder, "prompts.json"), "utf8"));
export const { prompt } = rules;

// Which prompts and rules these are, for the log: the version and the first of the hash.
export const SHARED = fs.readFileSync(path.join(folder, "VERSION"), "utf8").trim();
