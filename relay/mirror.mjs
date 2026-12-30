// The mirror: Lens posts what the glasses send of their display, and a page on the desktop shows it (mirror/).
// It goes straight from the one to the other. No picture is kept here, not in memory either beyond what is on its
// way to a page, and nothing of it is written down.
import fs from "node:fs";
import path from "node:path";
import { messagesIn } from "./mirror/wire.mjs";

export const MAX_POST = 256 * 1024;
/** Lens calls every two seconds while the mirror is on. */
const GONE_AFTER = 7000;
const WATCHERS_MAX = 8;
/** A page this far behind is passed over until it has caught up. */
const BEHIND = 128 * 1024;

const FILES = { "/mirror": ["page.html", "text/html"], "/mirror/page.js": ["page.js", "text/javascript"], "/mirror/wire.mjs": ["wire.mjs", "text/javascript"] };

export function mirrorDesk({ goneAfter = GONE_AFTER } = {}) {
  const watchers = new Set();
  let phone = false, key = false, timer = null;

  function say(event, data, to = watchers) {
    for (const { response } of to) response.write(`event: ${event}\ndata: ${data}\n\n`);
  }

  function here(is) {
    clearTimeout(timer);
    if (is) (timer = setTimeout(() => here(false), goneAfter)).unref();
    if (phone !== is) say("phone", is ? "1" : "0");
    phone = is;
  }

  return {
    /** What Lens posts. The answer tells it whether anyone watches, and whether they need all rows. */
    post(body) {
      if (messagesIn(body) === null) return null;
      here(true);
      if (body.length) {
        const data = body.toString("base64");
        for (const watcher of watchers) {
          // The page sees the gap and waits for all rows, which are asked for once it can take them.
          if (watcher.response.writableLength > BEHIND) watcher.behind = true;
          else say("m", data, [watcher]);
        }
      }
      const answer = { watching: watchers.size, key: key && watchers.size > 0 };
      key = false;
      return answer;
    },

    /** Lens says the mirror is over. */
    over() { here(false); },

    /** A page that stays connected. */
    watch(request, response) {
      if (watchers.size >= WATCHERS_MAX) return false;
      response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store", "x-accel-buffering": "no", "x-content-type-options": "nosniff" });
      const watcher = { response, behind: false };
      watchers.add(watcher);
      key = true;
      say("phone", phone ? "1" : "0", [watcher]);
      response.on("drain", () => {
        if (watcher.behind) key = true;
        watcher.behind = false;
      });
      // A line now and then, so that a page that is gone is noticed.
      const beat = setInterval(() => response.write(":\n\n"), 20_000);
      beat.unref();
      response.on("close", () => {
        clearInterval(beat);
        watchers.delete(watcher);
      });
      return true;
    },

    /** One of the page's own files, or null. */
    file(name) {
      if (!Object.hasOwn(FILES, name)) return null;
      const [file, type] = FILES[name];
      return {
        data: fs.readFileSync(path.join(import.meta.dirname, "mirror", file)),
        headers: {
          "content-type": `${type}; charset=utf-8`, "cache-control": "no-store", "x-content-type-options": "nosniff", "referrer-policy": "no-referrer",
          // The page reaches this relay and nothing else, and no other page can hold it in a frame.
          "content-security-policy": "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; img-src 'self' blob: data:; media-src blob:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        },
      };
    },
  };
}

/** Only the relay's own page reads the pictures in a browser. Tools that are no browser say nothing of this. */
export function ownPage(request) {
  const from = request.headers["sec-fetch-site"];
  return from === undefined || from === "same-origin";
}
