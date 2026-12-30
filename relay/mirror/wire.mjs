// The picture of the glasses' mirror, put together again: runs in the page and in the tests. The messages are
// written down in io-local/firmware/crates/io-local-protocol/src/mirror.rs; ios/Lens/Link/MirrorWire.swift reads
// them too, and all three have to agree.

export const WIDTH = 540, HEIGHT = 220;
const LAST = 1, WHOLE = 2;
const FRAME_MAX = 4096;

/** What Lens posts is a run of messages, each after its length in two bytes, low byte first. Null if it is not one. */
export function messagesIn(body) {
  const messages = [];
  for (let at = 0; at < body.length;) {
    const length = body[at] | body[at + 1] << 8;
    if (at + 2 + length > body.length || length < 3) return null;
    messages.push(body.subarray(at + 2, at + 2 + length));
    at += 2 + length;
  }
  return messages;
}

/** How the glasses say the mirror stands, or null for any other message. */
export function stateIn(m) {
  if (m[0] !== 1 || m[1] !== 6 || m[2] !== 0x81 || m.length < 9) return null;
  return { on: m[3] === 1, why: m[4], left: m[5] | m[6] << 8, fps: m[7], dark: (m[8] & 1) === 1 };
}

export class Viewer {
  /** One byte a pixel, 0 to 15. */
  pixels = new Uint8Array(WIDTH * HEIGHT);
  frames = 0;
  /** Pictures the glasses showed and did not send, and frames that got lost on the way. */
  passed = 0;
  lost = 0;
  #number = null;
  #buffer = new Uint8Array(FRAME_MAX);
  #length = 0;
  #pieces = 0;
  /** The number before the gap, so that what is missing can be counted once pictures come again. */
  #before = null;

  get waiting() { return this.#number === null; }

  /** "part", "frame", or "lost": something is missing, and everything is passed over until all rows are sent again. Null for other messages. */
  take(m) {
    if (m[0] !== 1 || m[1] !== 6 || m[2] !== 0x82 || m.length < 8) return null;
    const number = m[3] | m[4] << 8, piece = m[5], flags = m[6], data = m.subarray(8);
    if (piece === 0) this.#length = this.#pieces = 0;
    if (piece !== this.#pieces || this.#length + data.length > FRAME_MAX) return this.#gone();
    this.#buffer.set(data, this.#length);
    this.#length += data.length;
    this.#pieces += 1;
    if (!(flags & LAST)) return "part";
    if (!(flags & WHOLE) && (this.#number === null || (this.#number + 1 & 0xFFFF) !== number)) return this.#gone();
    // A large step is glasses that started again and count from the beginning.
    const missing = this.#before === null ? 0 : (number - this.#before - 1) & 0xFFFF;
    if (missing < 1000) this.lost += missing;
    this.#number = this.#before = number;
    if (!this.#apply()) return this.#gone();
    this.passed += m[7];
    this.frames += 1;
    return "frame";
  }

  #gone() {
    this.#number = null;
    // Pieces go on being counted from the next beginning.
    this.#pieces = -1;
    return "lost";
  }

  #apply() {
    const bytes = this.#buffer, end = this.#length, pixels = this.pixels;
    let at = 0, y = 0;
    while (at < end) {
      const code = bytes[at++];
      if (code < 0x80) { y += code + 1; continue; }
      if (code < 0xC0) {
        for (let n = (code & 63) + 1; n > 0; n--, y++) {
          if (y < 1 || y >= HEIGHT) return false;
          pixels.copyWithin(y * WIDTH, (y - 1) * WIDTH, y * WIDTH);
        }
        continue;
      }
      if (code !== 0xC0 || y >= HEIGHT) return false;
      const row = y * WIDTH;
      let x = 0;
      while (x < WIDTH) {
        if (at >= end) return false;
        const run = bytes[at++], kind = run >> 6, low = run & 63;
        let count = low + 1;
        if (kind === 2) count = (low & 3) === 3 ? 4 + bytes[at++] : (low & 3) + 1;
        else if (kind < 2 && low === 63) count = 64 + bytes[at++];
        if (at > end || x + count > WIDTH || (kind === 1 && y === 0)) return false;
        if (kind === 0) pixels.fill(0, row + x, row + x + count);
        else if (kind === 1) pixels.copyWithin(row + x, row + x - WIDTH, row + x - WIDTH + count);
        else if (kind === 2) pixels.fill(low >> 2, row + x, row + x + count);
        else {
          if (at + (count + 1 >> 1) > end) return false;
          for (let n = 0; n < count; n++) pixels[row + x + n] = n % 2 ? bytes[at + (n >> 1)] & 15 : bytes[at + (n >> 1)] >> 4;
          at += count + 1 >> 1;
        }
        x += count;
      }
      y += 1;
    }
    return y <= HEIGHT;
  }
}
