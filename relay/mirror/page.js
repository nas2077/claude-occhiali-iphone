import { HEIGHT, Viewer, WIDTH, messagesIn, stateIn } from "./wire.mjs";

const $ = (id) => document.getElementById(id);
const lens = $("lens"), ink = lens.getContext("2d");
// The picture at its own size; the one shown is drawn from it, each pixel a square.
const small = new OffscreenCanvas(WIDTH, HEIGHT), smallInk = small.getContext("2d");
const image = smallInk.createImageData(WIDTH, HEIGHT);
const viewer = new Viewer();
const WHY = {
  1: "The time is up", 2: "Stopped in Lens", 3: "The phone lost the glasses", 4: "Lens went away", 5: "The glasses were folded",
  6: "The battery is under 15 percent", 7: "The glasses are too warm or too cold", 8: "The glasses have only just started", 9: "The glasses are taking an update",
};

let connected = false, phone = false, state = null, until = 0, seen = false, times = [];
let recorder = null, begun = 0, painter = null;

const chosen = (name) => document.querySelector(`input[name=${name}]:checked`).value;

function draw() {
  const [r, g, b] = chosen("colour") === "green" ? [100, 255, 161] : [255, 255, 255];
  for (let i = 0, o = 0; i < viewer.pixels.length; i++, o += 4) {
    const level = viewer.pixels[i] / 15;
    image.data[o] = r * level; image.data[o + 1] = g * level; image.data[o + 2] = b * level; image.data[o + 3] = 255;
  }
  smallInk.putImageData(image, 0, 0);
  paint();
}

function paint() {
  ink.imageSmoothingEnabled = false;
  ink.drawImage(small, 0, 0, lens.width, lens.height);
}

function resize() {
  const scale = Number(chosen("scale"));
  lens.width = WIDTH * scale; lens.height = HEIGHT * scale;
  paint();
}

const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

function words() {
  if (!connected) return "No connection to the relay. Trying again";
  if (!phone) return state && !state.on && WHY[state.why] ? `${WHY[state.why]}. The mirror is off` : "The mirror is off. Switch it on in Lens: Glasses, Mirror";
  if (state && !state.on) return `${WHY[state.why] ?? "It ended"}. The mirror is off`;
  if (state?.dark) return "The display is off. This is the last picture";
  if (viewer.waiting) return "Waiting for a whole picture";
  return state ? `On, ${clock(Math.max(0, Math.round((until - Date.now()) / 1000)))} left` : "On";
}

function show() {
  const now = performance.now();
  times = times.filter((time) => now - time < 3000);
  const said = words();
  if ($("state").textContent !== said) $("state").textContent = said;
  $("state").className = said.startsWith("On") ? "on" : "";
  $("numbers").textContent = seen ? `${(times.length / 3).toFixed(1)} frames/s, ${viewer.passed} passed over, ${viewer.lost} lost` : "";
  $("record").disabled = !seen || typeof MediaRecorder === "undefined";
  $("png").disabled = !seen;
  if (recorder) $("record").textContent = `Stop, ${clock(Math.floor((now - begun) / 1000))}`;
}

function take(body) {
  let changed = false;
  for (const message of messagesIn(body) ?? []) {
    const now = stateIn(message);
    if (now) { state = now; until = Date.now() + now.left * 1000; }
    else if (viewer.take(message) === "frame") { changed = seen = true; times.push(performance.now()); }
  }
  if (changed) draw();
  show();
}

function save(blob, kind) {
  const link = document.createElement("a"), d = new Date(), two = (n) => String(n).padStart(2, "0");
  link.href = URL.createObjectURL(blob);
  link.download = `glasses-${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}${two(d.getSeconds())}.${kind}`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

function record() {
  if (recorder) return recorder.stop();
  const type = ["video/mp4;codecs=avc1.42E01F", "video/mp4", "video/webm;codecs=vp9", "video/webm"].find((type) => MediaRecorder.isTypeSupported(type));
  const stream = lens.captureStream(30), parts = [];
  const mine = recorder = new MediaRecorder(stream, { ...(type ? { mimeType: type } : {}), videoBitsPerSecond: 8_000_000 });
  mine.ondataavailable = ({ data }) => { if (data.size) parts.push(data); };
  mine.onerror = () => { if (mine.state !== "inactive") mine.stop(); };
  mine.onstop = () => {
    clearInterval(painter);
    for (const track of stream.getTracks()) track.stop();
    recorder = null;
    $("record").textContent = "Record"; $("record").className = "";
    for (const input of $("scales").querySelectorAll("input")) input.disabled = false;
    if (parts.length) save(new Blob(parts, { type: mine.mimeType }), mine.mimeType.includes("mp4") ? "mp4" : "webm");
    show();
  };
  mine.start(1000);
  begun = performance.now();
  // A picture that stands still is painted again, or the recording would have no frames for that time.
  painter = setInterval(paint, 100);
  $("record").className = "going";
  // The size of a recording cannot change in the middle.
  for (const input of $("scales").querySelectorAll("input")) input.disabled = true;
  show();
}

$("scales").addEventListener("change", resize);
$("colours").addEventListener("change", draw);
$("record").addEventListener("click", record);
$("png").addEventListener("click", () => lens.toBlob((blob) => { if (blob) save(blob, "png"); }, "image/png"));
addEventListener("beforeunload", (event) => { if (recorder) event.preventDefault(); });

const source = new EventSource("api/mirror/watch");
source.onopen = () => { connected = true; show(); };
source.onerror = () => {
  connected = phone = false;
  show();
  // Refused, not only cut off: the browser does not try that again by itself.
  if (source.readyState === EventSource.CLOSED) setTimeout(() => { if (!recorder) location.reload(); }, 5000);
};
source.addEventListener("phone", ({ data }) => { phone = data === "1"; if (phone && state && !state.on) state = null; show(); });
source.addEventListener("m", ({ data }) => take(Uint8Array.from(atob(data), (c) => c.charCodeAt(0))));
draw();
show();
setInterval(show, 500);
