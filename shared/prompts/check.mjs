// Checks the prompts and rules shared by the relay and Lens:
//
//   node shared/prompts/check.mjs            says what is wrong, and ends with status 1 if anything is
//   node shared/prompts/check.mjs --write    after a change made on purpose: new hashes in VERSION and vectors.json
//
// The first number in VERSION is changed by hand. The hash after it is the first 12 figures of the SHA-256 of
// prompts.json followed by rules.mjs. `npm test` in relay/ runs this first. A changed prompt that the relay sends
// also changes what relay/test/claude-requests.test.mjs compares with.
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import vm from "node:vm";

const here = import.meta.dirname;
const relay = path.join(here, "../../relay");
const read = (name) => fs.readFileSync(path.join(here, name), "utf8");
const sha = (text) => crypto.createHash("sha256").update(text).digest("hex");
const writing = process.argv.includes("--write");
const wrong = [];
const bad = (what) => wrong.push(what);

const book = read("prompts.json");
const source = read("rules.mjs");
const { prompts, tools } = JSON.parse(book);
const { rules: table, zones } = JSON.parse(read("vectors.json"));

// --- the prompts ------------------------------------------------------------------------------------------------

const places = (id, above = []) => [...prompts[id].text.matchAll(/\{\{(>?)([\w.]+)\}\}/g)].flatMap(([, other, name]) => {
  if (!other) return [name];
  if (!prompts[name] || above.includes(name)) return bad(`prompt "${id}" takes in "${name}", which is ${prompts[name] ? "itself" : "not there"}`), [];
  return places(name, [...above, id]);
});
const same = (a, b) => JSON.stringify([...new Set(a)].sort()) === JSON.stringify([...new Set(b)].sort());
for (const [id, one] of Object.entries(prompts)) {
  if (typeof one.text !== "string" || !one.text || !one.notes) bad(`prompt "${id}" has no text or no notes`);
  else if (!same(places(id), one.values)) bad(`prompt "${id}" lists the values ${one.values.join(", ")} and uses ${places(id).join(", ")}`);
  if (/\{\{|\}\}/.test(one.text.replace(/\{\{>?[\w.]+\}\}/g, ""))) bad(`prompt "${id}" has a brace that is not part of a place`);
}
if (!Array.isArray(tools?.list) || !tools.list.every((tool) => tool.name && tool.description && tool.input_schema)) bad("the tools are not whole");

// --- who asks for them, with what --------------------------------------------------------------------------------

// The names in the object literal that starts at `at`: "{ a, b: c(d, { e }) }" is a, b.
function namesIn(text, at) {
  const parts = [""];
  let depth = 0;
  let quote = "";
  for (let i = at; i < text.length; i += 1) {
    const c = text[i];
    if (quote) {
      if (c === "\\") i += 1;
      else if (c === quote) quote = "";
      continue;
    }
    if (`"'\``.includes(c)) quote = c;
    else if ("({[".includes(c)) depth += 1;
    else if (")}]".includes(c)) {
      depth -= 1;
      if (!depth) return parts.map((part) => /^\s*(\w+)\s*(?::|$)/.exec(part)?.[1]).filter(Boolean);
    } else if (depth === 1 && c === ",") parts.push("");
    else if (depth === 1) parts[parts.length - 1] += c;
  }
  return [];
}

const asked = new Set();
let sites = 0;
const callers = [["rules.mjs", source], ...fs.readdirSync(relay).filter((name) => name.endsWith(".mjs")).map((name) => [name, fs.readFileSync(path.join(relay, name), "utf8")])];
for (const [file, text] of callers) {
  for (const found of text.matchAll(/(?<!function )\bprompt\((?:"([\w.]+)"(,\s*)?)?/g)) {
    const line = `${file}:${text.slice(0, found.index).split("\n").length}`;
    const id = found[1];
    // The one place that goes from a prompt to one it takes in.
    if (!id && text.startsWith("prompt(name, values)", found.index)) continue;
    if (!prompts[id]) {
      bad(`${line} asks for ${id ? `"${id}", which is not there` : "a prompt whose name cannot be read here"}`);
      continue;
    }
    sites += 1;
    asked.add(id);
    const given = found[2] ? namesIn(text, found.index + found[0].length) : [];
    if (!same(given, prompts[id].values)) bad(`${line} gives "${id}" the values ${given.join(", ") || "(none)"}; it takes ${prompts[id].values.join(", ") || "(none)"}`);
  }
}
const taken = new Set(Object.values(prompts).flatMap(({ text }) => [...text.matchAll(/\{\{>([\w.]+)\}\}/g)].map((found) => found[1])));
for (const id of Object.keys(prompts)) if (!asked.has(id) && !taken.has(id)) bad(`nobody asks for prompt "${id}"`);

// --- the rules --------------------------------------------------------------------------------------------------

const code = source.replace(/^\s*\/\/.*$/gm, "");
for (const [what, pattern] of [
  ["import or export", /^\s*(import|export)\b|\bimport\(|\brequire\(/m],
  ["something of Node's or a browser's", /\b(process|Buffer|console|fetch|setTimeout|setInterval|TextEncoder|TextDecoder|URL|structuredClone|crypto|window|document)\b[.(]/],
  ["a clock or chance", /\bDate\.now\b|\bnew Date\(\)|\bMath\.random\b/],
  ["words that depend on the system's language", /\bIntl\b|\.toLocale|\.localeCompare\b/],
  ["something newer than ES2020", /\.at\(|\.replaceAll\(|\bObject\.hasOwn\b|\?\?=|\|\|=|&&=|\.findLast|\.toSorted|\/[a-z]*[dv][a-z]*\.exec/],
]) if (pattern.test(code)) bad(`rules.mjs uses ${what}`);

// What runs beside the rules, wherever that is: every case put to `call`, as Swift does, and what came of it.
const runner = `(cases) => {
  const when = ([y, mo, ...rest]) => new Date(y, mo - 1, ...rest);
  const real = (value) => {
    if (Array.isArray(value)) return value.map(real);
    if (!value || typeof value !== "object") return value;
    if (value.$local) return when(value.$local).getTime();
    if (value.$utc) return when(value.$utc).toISOString().replace(/\\.\\d{3}Z$/, "Z");
    return Object.fromEntries(Object.entries(value).map(([name, one]) => [name, real(one)]));
  };
  return JSON.stringify(cases.map((one) => {
    try {
      return { got: JSON.parse(GlassesRules.call(one.rule, JSON.stringify(real(one.args)))), want: real(one.want), state: real(one.state) };
    } catch (error) {
      return { failed: String(error) };
    }
  }));
}`;

const cases = Object.entries(table).flatMap(([rule, list]) => list.map((one, index) => ({ rule, name: `${rule} ${index + 1}`, ...one })));
// Written the same however the fields are ordered.
const flat = (value) => JSON.stringify(value ?? null, (_name, one) =>
  (one && typeof one === "object" && !Array.isArray(one) ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => (a < b ? -1 : 1))) : one));
const hashOf = (value) => sha(typeof value === "string" ? value : JSON.stringify(value));

function judge(where, list, answer) {
  JSON.parse(answer).forEach((made, index) => {
    const one = list[index];
    const at = `${where}: ${one.name ?? `${one.rule} in ${one.zone}`}`;
    if (made.failed) bad(`${at} failed: ${made.failed}`);
    else if (one.sha256) {
      if (hashOf(made.got.value) !== one.sha256) bad(`${at} is not what it was (${JSON.stringify(one.args).slice(0, 80)})`);
    } else if (flat(made.got.value) !== flat(made.want)) bad(`${at}: ${JSON.stringify(one.args).slice(0, 120)} gave ${flat(made.got.value).slice(0, 200)}, not ${flat(made.want).slice(0, 200)}`);
    if (one.state && flat(made.got.state) !== flat(made.state)) bad(`${at} left ${flat(made.got.state)}, not ${flat(made.state)}`);
  });
}

// An empty context: the language and nothing else, as in JavaScriptCore on the phone.
function inNothing(list) {
  const context = vm.createContext(Object.create(null));
  vm.runInContext("delete globalThis.console; delete globalThis.WebAssembly;", context);
  vm.runInContext(source, context, { filename: "rules.mjs" });
  vm.runInContext(`GlassesRules.load(${JSON.stringify(book)})`, context);
  return vm.runInContext(`(${runner})(${JSON.stringify(list)})`, context);
}

// JavaScriptCore itself, where there is one: with WebKitGTK on Linux, and with macOS.
const engine = [
  process.env.JSC, "/usr/lib/webkit2gtk-4.1/jsc", "/usr/lib/webkitgtk-6.0/jsc",
  "/System/Library/Frameworks/JavaScriptCore.framework/Versions/Current/Helpers/jsc",
].find((file) => file && fs.existsSync(file));
function inJavaScriptCore(list, zone) {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "glasses-rules-")), "run.js");
  try {
    fs.writeFileSync(file, `${source}\nGlassesRules.load(${JSON.stringify(book)});\nprint((${runner})(${JSON.stringify(list)}));\n`);
    const ran = spawnSync(engine, [file], { encoding: "utf8", maxBuffer: 1 << 28, env: { ...process.env, ...(zone ? { TZ: zone } : {}) } });
    if (ran.status !== 0) throw new Error((ran.stderr || ran.stdout || String(ran.error)).slice(0, 300));
    return ran.stdout;
  } finally {
    fs.rmSync(path.dirname(file), { recursive: true, force: true });
  }
}

function everywhere(list, zone) {
  const home = process.env.TZ;
  if (zone) process.env.TZ = zone;
  try {
    judge("in Node", list, inNothing(list));
    if (engine) judge("in JavaScriptCore", list, inJavaScriptCore(list, zone));
  } catch (error) {
    bad(`the rules do not run: ${error.message}`);
  } finally {
    if (home === undefined) delete process.env.TZ;
    else process.env.TZ = home;
  }
}

if (writing && !wrong.length) {
  const long = cases.filter((one) => one.sha256);
  const made = JSON.parse(inNothing(long));
  let text = read("vectors.json");
  long.forEach((one, index) => {
    if (made[index].failed) return bad(`${one.name} failed: ${made[index].failed}`);
    const line = JSON.stringify({ args: one.args, sha256: one.sha256 });
    const now = hashOf(made[index].got.value);
    text = text.replace(line, () => JSON.stringify({ args: one.args, sha256: now }));
    one.sha256 = now;
  });
  if (!wrong.length) {
    fs.writeFileSync(path.join(here, "vectors.json"), text);
    fs.writeFileSync(path.join(here, "VERSION"), `${read("VERSION").trim().split(" ")[0]} ${sha(book + source).slice(0, 12)}\n`);
  }
}

everywhere(cases);
for (const zone of new Set(zones.map((one) => one.zone))) everywhere(zones.filter((one) => one.zone === zone), zone);
vm.runInThisContext(source);
for (const rule of Object.keys(globalThis.GlassesRules)) if (!["load", "call"].includes(rule) && !table[rule] && !zones.some((one) => one.rule === rule) && !["SAID", "TONGUES", "stamp"].includes(rule)) bad(`nothing in vectors.json tries "${rule}"`);

const version = read("VERSION").trim();
if (!/^\d+\.\d+\.\d+ [0-9a-f]{12}$/.test(version) || version.split(" ")[1] !== sha(book + source).slice(0, 12)) {
  bad("VERSION does not go with prompts.json and rules.mjs. If the change was meant, raise the number and run this with --write.");
}

for (const what of wrong.slice(0, 40)) console.error(`wrong: ${what}`);
if (wrong.length > 40) console.error(`and ${wrong.length - 40} more`);
if (wrong.length) process.exit(1);
console.log(`shared prompts ${version}: ${Object.keys(prompts).length} prompts asked for in ${sites} places, ${cases.length + zones.length} vectors, in Node${engine ? " and in JavaScriptCore" : " only (no JavaScriptCore here)"}`);
