// A stopwatch. Press: start and stop. Turn while it runs: a lap. Turn while it stands: back to zero.
// It draws once a second while it runs, and otherwise only when something changes.
'use strict';

let gathered = 0;      // milliseconds from the runs before this one
let since = null;      // when this run began, or null
let laps = [];         // the time on the watch at each lap
let tick = null;

const elapsed = () => gathered + (since === null ? 0 : Date.now() - since);

function clock(ms, tenths) {
  const seconds = Math.floor(ms / 1000);
  const text = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
  return tenths ? `${text}.${Math.floor(ms / 100) % 10}` : text;
}

function draw() {
  const ms = elapsed(), going = since !== null;
  iolocal.draw((c) => {
    c.text(going ? 'Running' : ms ? 'Stopped' : 'Stopwatch', 270, 24, { size: 19, align: 'center' });
    c.number(clock(ms, !going && ms > 0), 270, 52, { height: 72, align: 'center' });
    if (laps.length) {
      const last = laps[laps.length - 1], before = laps[laps.length - 2] || 0;
      c.text(`Lap ${laps.length}: ${clock(last - before, true)}`, 270, 154, { size: 19, align: 'center' });
    }
    c.line(150, 180, 390, 180, { tone: 'trace' });
    c.text(going ? 'Press: stop, turn: lap' : ms ? 'Press: go on, turn: zero' : 'Press: start', 270, 202, { size: 16, align: 'center' });
  });
}

// The next draw falls just after the watch reaches its next whole second.
function wait() {
  tick = setTimeout(() => { draw(); wait(); }, 1000 - (elapsed() % 1000) + 5);
}

iolocal.on('press', () => {
  if (since === null) {
    since = Date.now();
    wait();
  } else {
    gathered = elapsed();
    since = null;
    clearTimeout(tick);
  }
  draw();
});

iolocal.on('turn', () => {
  if (since !== null) laps.push(elapsed());
  else { gathered = 0; laps = []; }
  draw();
});

// Back on the display: the time went on by itself.
iolocal.on('resume', draw);
draw();
