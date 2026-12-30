#!/usr/bin/env node
// Puts creator/creator.html together from src/, layout.mjs and templates/, and the same file into
// Lens. Edit those, never the two results. `node creator/build.mjs --check` only says whether the
// results are up to date.
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
const here = (p) => new URL(p, import.meta.url), read = (p) => readFileSync(here(p), "utf8");
const bare = (p) => read(p).replace(/^export /gm, "");
export function build() {
  const templates = Object.fromEntries(readdirSync(here("templates/")).filter((f) => f.endsWith(".json")).sort().map((f) => [f.slice(0, -5), JSON.parse(read(`templates/${f}`))]));
  const script = [bare("layout.mjs"), bare("src/font.mjs"), `const TEMPLATES = ${JSON.stringify(templates)};`, read("src/glass.js"), read("src/editor.js")].join("\n");
  if (/<\/script/i.test(script)) throw Error("the script would end the page early");
  return read("src/page.html").replace("/*STYLE*/", () => read("src/style.css").trim()).replace("/*SCRIPT*/", () => script);
}
export const RESULTS = ["creator.html", "../ios/Lens/Resources/creator.html"].map(here);
if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  const page = build(), old = RESULTS.filter((f) => { try { return readFileSync(f, "utf8") !== page; } catch { return true; } });
  if (process.argv.includes("--check")) { if (old.length) { console.error("Run node creator/build.mjs: " + old.map((f) => f.pathname).join(", ")); process.exit(1); } }
  else for (const f of RESULTS) writeFileSync(f, page);
  console.log(`${page.length} bytes`);
}
