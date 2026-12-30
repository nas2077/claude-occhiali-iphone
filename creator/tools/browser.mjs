#!/usr/bin/env node
// Runs creator.html in a headless Chromium, as a person would use it, and takes pictures.
//   node creator/tools/browser.mjs <folder for the pictures>      CHROME=/path/to/chromium
// No packages: it speaks to the browser over its own debugging socket, on this machine only.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { unpack, validate, normalize } from "../layout.mjs";
const out = resolve(process.argv[2] ?? join(tmpdir(), "creator-pictures")); mkdirSync(out, { recursive: true });
const profile = mkdtempSync(join(tmpdir(), "creator-")), page = new URL("../creator.html", import.meta.url).href;
const chrome = spawn(process.env.CHROME ?? "/usr/bin/chromium", ["--headless=new", "--remote-debugging-port=0", "--user-data-dir=" + profile, "--no-first-run", "--hide-scrollbars", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
const nap = (t) => new Promise((r) => setTimeout(r, t));
let good = 0, bad = 0; const ok = (name, cond, more = "") => { cond ? good++ : bad++; console.log(cond ? "ok  " : "FAIL", name, cond ? "" : more); };
try {
  const ws = await new Promise((r) => { let b = ""; chrome.stderr.on("data", (d) => { b += d; const m = b.match(/ws:\/\/\S+/); if (m) r(m[0]); }); });
  const tab = (await (await fetch(`http://127.0.0.1:${new URL(ws).port}/json`)).json()).find((t) => t.type === "page"), s = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((r) => (s.onopen = r));
  let id = 0; const wait = new Map(), errors = [], asked = [];
  s.onmessage = (e) => { const m = JSON.parse(e.data); if (m.id) { wait.get(m.id)(m); wait.delete(m.id); } else if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text); else if (m.method === "Log.entryAdded") errors.push(m.params.entry.text); else if (m.method === "Network.requestWillBeSent") asked.push(m.params.request.url); };
  const cmd = (method, params = {}) => new Promise((r) => { wait.set(++id, r); s.send(JSON.stringify({ id, method, params })); });
  const js = async (x) => { const r = (await cmd("Runtime.evaluate", { expression: x, awaitPromise: true, returnByValue: true })).result; if (r.exceptionDetails) throw Error(x.slice(0, 90) + " -> " + r.exceptionDetails.exception?.description); return r.result.value; };
  const shot = async (n) => { await nap(120); writeFileSync(join(out, n), Buffer.from((await cmd("Page.captureScreenshot", { format: "png" })).result.data, "base64")); };
  const view = async (w, h, d, mobile) => { await cmd("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: d, mobile }); await cmd("Emulation.setTouchEmulationEnabled", { enabled: mobile }); await nap(250); };
  const load = async (k) => { await js(`put(fromSource(openFile(JSON.stringify(TEMPLATES[${JSON.stringify(k)}])).doc)); undo = []; panels()`); await nap(200); };
  const place = () => js(`(r => ({ x: r.x, y: r.y, s: r.width / 540 }))($("over").getBoundingClientRect())`), w = () => js("chosen() && structuredClone(chosen())");
  const touch = (type, x, y) => cmd("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] }), mouse = (type, x, y, o) => cmd("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1, ...o });
  /// A drag in the glasses' own points, by finger or by mouse. `held` runs before letting go.
  const drag = async (x0, y0, x1, y1, { finger, held, free } = {}) => {
    const b = await place(), P = (x, y) => [b.x + x * b.s, b.y + y * b.s], go = finger ? touch : mouse, [down, move, up] = finger ? ["touchStart", "touchMove", "touchEnd"] : ["mousePressed", "mouseMoved", "mouseReleased"], o = free ? { modifiers: 1 } : {};
    await go(down, ...P(x0, y0), o); for (let i = 1; i <= 10; i++) await go(move, ...P(x0 + (x1 - x0) * i / 10, y0 + (y1 - y0) * i / 10), o); await nap(60); if (held) await held(); await go(up, ...P(x1, y1), o); await nap(120);
  };
  const click = async (sel) => { const p = await js(`(e => { e.scrollIntoView({ block: "center" }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })(${sel})`); await mouse("mousePressed", ...p); await mouse("mouseReleased", ...p); await nap(120); };
  const mid = (q) => [q.box[0] + q.box[2] / 2, q.box[1] + q.box[3] / 2], whole = () => js(`Object.values(JSON.parse(textOf()).pages).flat().every(w => w.box.every(Number.isInteger))`);
  for (const m of ["Page", "Runtime", "Log", "Network"]) await cmd(m + ".enable"); await view(1280, 900, 1, false); await cmd("Page.navigate", { url: page }); await nap(900);

  // ---- every template, at both sizes
  const names = readdirSync(new URL("../templates/", import.meta.url)).map((f) => f.slice(0, -5));
  for (const [label, ...v] of [["desk", 1280, 900, 1, false], ["phone", 390, 844, 3, true]]) {
    await view(...v);
    for (const k of names) { await load(k); await shot(`${label}-${k}.png`); const f = await js(`[faults.length, ...found.filter(f => f.level === "warn").map(f => f.page + ": " + f.title + " " + f.in.map(s => s.id))]`); ok(`${label} ${k}: nothing wrong with it`, f[0] === 0 && f.length === 1, JSON.stringify(f)); }
    const z = await js(`[zoom, W * zoom === $("glass").width, (r => [r.width * devicePixelRatio, r.left * devicePixelRatio, r.top * devicePixelRatio])($("glass").getBoundingClientRect())]`);
    ok(`${label}: the picture is at a whole zoom, on whole points of the screen`, z[1] && z[2][0] === 540 * z[0] && z[2].slice(1).every((n) => Math.abs(n - Math.round(n)) < 0.02), JSON.stringify(z)); ok(`${label}: no sideways scroll`, await js("document.documentElement.scrollWidth <= innerWidth"));
  }
  ok("only the 16 levels are drawn", await js(`(() => { room = false; paint(); const g = $("glass"), d = g.getContext("2d").getImageData(0, 0, g.width, g.height).data; for (let i = 1; i < d.length; i += 4) if (d[i] % 17) return false; return true })()`));

  if (process.env.WORDS) console.log(JSON.stringify(await js(`Object.fromEntries(Object.entries(TEMPLATES).map(([k, t]) => [k, days.map(d => { drawPage(GC, fromSource(openFile(JSON.stringify(t)).doc).pages.home, d, null); return GC.words })]))`)));
  // ---- by finger, on the phone
  await load("focus-list"); await js(`sel = null; day = days.find(s => s.id === "busy"); panels(); draw()`); await nap(100);
  await drag(200, 76, 208, 130, { finger: true, held: () => shot("phone-drag.png") }); let q = await w(); ok("a finger drags a widget, and it snaps to the left edge", q?.kind === "focus" && q.box[0] === 56 && q.box[1] > 80, JSON.stringify(q)); await shot("phone-edit.png");
  await js(`$("undo").click()`); ok("undo puts it back", (await js(`JSON.stringify(list().find(w => w.kind === "focus").box)`)) === "[56,50,264,52]"); await nap(80); await js(`$("redo").click()`); ok("redo", (await js(`list().find(w => w.kind === "focus").box[1]`)) === q.box[1]); await js(`$("undo").click()`);

  // ---- snapping and edges, by mouse, with a small widget on an empty page
  await view(1280, 900, 1, false);
  const alone = (box, kind = "clock") => js(`doc.pages.home = [mk(${JSON.stringify(kind)}, ${JSON.stringify(box)})]; doc.pages.home[0].id = seq++; sel = doc.pages.home[0].id; changed(); panels()`).then(() => nap(120));
  for (const [name, dx, dy, want] of [["top left", -138, -71, [56, 12]], ["bottom left", -137, 77, [56, 172]], ["bottom right", 157, 76, [364, 172]], ["top, beside the signs", 80, -70, [286, 12]]]) { await alone([200, 90, 120, 40]); await drag(260, 110, 260 + dx, 110 + dy); q = await w(); ok(`snaps to the corner: ${name}`, q.box[0] === want[0] && q.box[1] === want[1], JSON.stringify(q.box)); }
  await alone([200, 60, 120, 40]); await drag(260, 80, 266, 109, { held: () => shot("desk-guides.png") }); q = await w(); ok("snaps to both centre lines", q.box[0] === 210 && q.box[1] === 92, JSON.stringify(q.box));
  await alone([200, 90, 120, 40]); await drag(260, 110, 120, 41, { free: true }); q = await w(); ok("without snapping it stays where it was put", q.box[0] === 60 && q.box[1] === 21, JSON.stringify(q.box));
  await js(`$("snap").click()`); await alone([200, 90, 120, 40]); await drag(260, 110, 121, 41); q = await w(); ok("the Snap button does the same", q.box[0] === 61 && q.box[1] === 21, JSON.stringify(q.box)); await js(`$("snap").click()`);
  for (const [name, x, y] of [["left", -300, 110], ["right", 900, 110], ["top", 260, -300], ["bottom", 260, 700], ["over the signs", 460, 20]]) { await alone([200, 90, 120, 40]); await drag(260, 110, x, y); q = await w(); ok(`dragged past the edge it stops: ${name}`, (await js("faults.length")) === 0 && q.box[0] >= 56 && q.box[1] >= 12 && q.box[0] + q.box[2] <= 484 && q.box[1] + q.box[3] <= 212, JSON.stringify(q.box)); }
  await alone([200, 90, 120, 40]); await drag(320, 110, 900, 110); q = await w(); ok("a side dragged past the edge stops there", q.box[0] === 200 && q.box[2] === 284, JSON.stringify(q.box)); await drag(342, 130, 342, 900); q = await w(); ok("so does the bottom", q.box[1] + q.box[3] === 210 || q.box[1] + q.box[3] === 212, JSON.stringify(q.box));
  await alone([200, 12, 120, 24]); await drag(320, 24, 480, 24); q = await w(); ok("a side stops before the signs", q.box[0] + q.box[2] === 406, JSON.stringify(q.box));
  await js(`doc.pages.home = [mk("text", [100, 60, 80, 28], { text: "Hello", size: 22 }), mk("text", [300, 120, 80, 20], { text: "World", size: 16 })]; doc.pages.home.forEach(w => (w.id = seq++)); sel = doc.pages.home[1].id; changed(); panels()`); await nap(120); await drag(340, 130, 340, 77); q = await w(); ok("text of another size snaps to the same baseline", q.box[1] + 15 === 60 + 21, JSON.stringify(q.box));
  let odd = 0; await load("meeting-day"); for (let i = 0; i < 25; i++) { const c = await js(`(l => { const w = l[${i} % l.length]; sel = w.id; panels(); draw(); return w })(list())`), [x, y] = mid(c); await drag(x, y, x + (i * 37.3) % 90 - 45, y + (i * 23.7) % 60 - 30, { free: i % 2 }); if (!(await whole()) || (await js("faults.length"))) odd++; } ok("25 drags: never a part of a pixel, never a layout that cannot be sent", !odd, odd);

  // ---- letters: the sums are fontTools' reading of SourceHanSansCN_Regular.ttf, the glasses' font
  const sums = { "Design review": 6477, "Tue 14 Oct": 4947, "The quick brown fox, 0123456789.": 15779, "in 1 h 49 min": 5864 };
  for (const [t, n] of Object.entries(sums)) ok(`width of "${t}" is the font's`, (await js(`[16, 19, 22].every(z => Math.abs(textWidth(${JSON.stringify(t)}, z) - ${n} * z / 1000) < 1e-9)`)), await js(`textWidth(${JSON.stringify(t)}, 1000)`));
  ok("every letter starts on a whole pixel", await js(`(() => { for (const t of Object.values(TEMPLATES)) for (const d of days) { drawPage(GC, fromSource(openFile(JSON.stringify(t)).doc).pages.home, d, null); if (!GC.letters.every(([x, y]) => Number.isInteger(x) && Number.isInteger(y))) return false } return true })()`));

  // ---- notifications
  await view(390, 844, 3, true); await load("messages-first");
  for (const d of ["morning", "busy", "long"]) { await js(`day = days.find(s => s.id === "${d}"); sel = null; panels(); draw()`); await shot(`phone-messages-${d}.png`); }
  const drawn = (list, d) => js(`(() => { const all = [], g = new Glass(), t = g.text; g.text = function (s, ...a) { all.push(s); return t.call(this, s, ...a) }; drawPage(g, fromSource({ format: 1, name: "x", pages: { home: ${JSON.stringify(list)} }, when: {} }).pages.home, days.find(s => s.id === "${d}"), null); return all })()`), N = (kind, o, h) => [{ kind, box: [56, 60, 428, h], ...o }];
  ok("their text is not drawn unless asked for", !/north door/.test((await drawn(N("notes", { rows: 5 }, 120), "busy")).concat(await drawn(N("note", {}, 52), "busy")).join()) && /north door/.test((await drawn(N("notes", { rows: 5, show_text: true }, 144), "busy")).join()) && /north door/.test((await drawn(N("note", { show_text: true }, 52), "busy")).join()));
  ok("long text ends in dots", (await drawn(N("note", { show_text: true }, 52), "long")).some((t) => /^The street.*\.\.\.$/.test(t))); ok("none: it says so", (await drawn(N("note", {}, 52), "morning")).join() === "No notifications" && (await drawn(N("notes", {}, 72), "morning")).join() === "No notifications"); ok("old ones drop out", (await drawn(N("notes", { rows: 5, within: 20 }, 120), "busy")).filter((t) => /min$/.test(t)).length === 2 && (await drawn(N("notes", { within: 20 }, 72), "evening")).join() === "Nothing new");
  await js(`day = days.find(s => s.id === "busy"); sel = list().find(w => w.kind === "note").id; tab = "edit"; panels(); draw()`); await shot("phone-messages-edit.png"); ok("the guard is on at first, and says why", await js(`(b => b.checked)(document.querySelector('[aria-label="Hide the text, show only the app and sender"]')) && /somebody else may see/.test($("why").textContent)`));
  await js(`document.querySelector('[aria-label="Hide the text, show only the app and sender"]').click()`); await nap(150); ok("turned off, the file says so", /"show_text":true/.test(await js("textOf()"))); await shot("phone-messages-text.png"); await js(`day = days[0]; sel = null; panels()`); await view(1280, 900, 1, false);

  // ---- what cannot be sent, files, the library
  await load("clock-next"); await js(`list()[0].box = [100.5, 14, 100, 40]; changed()`); await nap(200); await js(`$("save").click()`); await nap(150); ok("a layout that fails the check is not saved, and says why", await js(`$("dlg").open && /whole numbers/.test($("dlg").textContent) && !localStorage.getItem("iodash.library")`)); await js(`$("dlg").close()`); await shot("desk-fault.png"); await js(`$("send").click()`); await nap(100); ok("nor sent", await js(`$("dlg").open && /cannot be sent/.test($("dlg").textContent)`)); await js(`$("dlg").close()`);
  await load("developer"); const text = await js("textOf()"); ok("the page writes the same file as the tests", JSON.stringify(normalize(JSON.parse(text))) === JSON.stringify(JSON.parse(text)) && !validate(JSON.parse(text)).length); ok("and the same bytes", JSON.stringify(unpack(Uint8Array.from(Buffer.from(await js("packed()"), "base64")))) === JSON.stringify(JSON.parse(text)));
  await js(`tryOpen(${JSON.stringify(text.replace(/"name": "[^"]*"/, '"name": "Shared one"'))})`); await nap(150); ok("a file opens", (await js("doc.name")) === "Shared one" && (await js("textOf()")) === text.replace(/"name": "[^"]*"/, '"name": "Shared one"'));
  await js(`tryOpen("hello")`); await nap(100); ok("a wrong file is explained", await js(`$("dlg").open && /not a dashboard/.test($("dlg").textContent)`)); await js(`$("dlg").close()`);
  await js(`$("save").click()`); await nap(150); ok("save", await js(`$("save").textContent === "Saved" && Object.keys(kept.get()).length === 1`)); await js(`store.rename(current.id, "Second name")`); ok("rename", (await js(`store.list().then(l => l[0].name)`)) === "Second name");
  await view(390, 844, 3, true); await js("shelf()"); await nap(250); await shot("phone-library.png"); await js(`$("shelf").close(); store.remove(current.id)`); ok("delete", (await js(`store.list().then(l => l.length)`)) === 0);
  // ---- the phone's four panels, the bright room, the palette by finger
  await load("focus-list"); for (const t of ["add", "page", "edit", "checks"]) { await js(`tab = "${t}"; sel = "${t}" === "edit" ? list().at(-1).id : null; panels(); draw()`); await shot(`phone-tab-${t}.png`); } await js(`room = true; day = days.find(s => s.id === "busy"); tab = "page"; panels(); draw()`); await shot("phone-room.png"); await js("room = false; doc.pages.left = []; page = 'left'; tab = 'add'; sel = null; changed(); panels()"); await nap(150);
  await js(`document.querySelector("main").scrollTop = 0`); const p = await js(`(r => [r.x + r.width / 2, r.y + r.height / 2])(document.querySelector("#palette button").getBoundingClientRect())`); await touch("touchStart", ...p); await touch("touchEnd"); await nap(400); ok("a tap adds one widget", (await js("list().length")) === 1, await js("list().length"));
  const small = await js(`[...document.querySelectorAll("button, select")].filter(e => e.offsetWidth && (e.offsetHeight < 43 || e.offsetWidth < 40)).map(e => (e.getAttribute("aria-label") || e.textContent) + " " + e.offsetWidth + "x" + e.offsetHeight)`); ok("on the phone every button is large enough for a finger", !small.length, small.join(", "));
  // ---- in Lens: the bridge, with one in place of it
  const day = { now: 600, date: "Tue 14 Oct", bat: 55, wx: ["rain", 61, "rain"], events: [{ t: 660, end: 700, title: "Caf\u00e9 <b>" }], todos: [{ title: "x".repeat(900) }], agents: "no" }; await js(`lensDay(${JSON.stringify(day)})`); ok("today's data becomes a day, checked", await js(`days[0].id === "mine" && days[0].events[0].title === "Cafe <b>" && days[0].todos[0].title.length === 64 && $("day").options.length === 8`)); await js(`$("day").value = "mine"; $("day").onchange({ target: $("day") })`); await load("agenda"); await shot("phone-myday.png");
  for (const [v, n] of [[[360, 640, 3, true], "phone-small.png"], [[844, 390, 3, true], "phone-wide.png"], [[720, 900, 2, true], "phone-unfolded.png"]]) { await view(...v); await shot(n); ok(`${n}: no sideways scroll`, await js("document.documentElement.scrollWidth <= innerWidth")); }
  ok("the page asked for nothing but itself", asked.every((u) => u === page || u.startsWith("data:")), asked.join(" ")); ok("no errors on the page", !errors.length, errors.join("\n"));
} catch (e) { bad++; console.log("FAIL", e.stack); } finally { const gone = new Promise((r) => chrome.once("exit", r)); chrome.kill(); await gone; rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); }
console.log(`${good} passed, ${bad} failed. Pictures in ${out}`); process.exit(bad ? 1 : 0);
