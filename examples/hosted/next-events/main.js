// The next three calendar events. Lens hands them over; nothing is fetched. The first shows how
// long there is until it starts. Turn: choose one. Press: read them again.
'use strict';

let events = [];
let chosen = 0;
let problem = '';

function read() {
  try {
    if (!iolocal.calendar) throw new Error('Allow the calendar for this app in Lens');
    events = iolocal.calendar.next(3);
    problem = events.length ? '' : 'Nothing coming up';
  } catch (error) {
    events = [];
    problem = error.message;
  }
  chosen = Math.min(chosen, Math.max(0, events.length - 1));
}

function time(date) {
  const h = date.getHours(), m = String(date.getMinutes()).padStart(2, '0');
  return `${h % 12 || 12}:${m} ${h < 12 ? 'AM' : 'PM'}`;
}

const days = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

// The time, with the day in front of it when that is not today.
function when(date) {
  return date.toDateString() === new Date().toDateString() || date < Date.now() ? time(date) : `${days[date.getDay()].slice(0, 3)} ${time(date)}`;
}

function until(event) {
  const now = Date.now();
  if (event.start <= now) return `now, until ${time(event.end)}`;
  const minutes = Math.ceil((event.start - now) / 60000);
  if (minutes < 60) return `in ${minutes} min`;
  if (minutes < 24 * 60) return `in ${Math.floor(minutes / 60)} h ${minutes % 60} min`;
  return `in ${Math.floor(minutes / (24 * 60))} d ${Math.floor(minutes / 60) % 24} h`;
}

function draw() {
  iolocal.draw((c) => {
    if (!events.length) {
      c.icon('day', 270, 80, { size: 48 });
      iolocal.wrap(problem, 420, { size: 19, lines: 2 })
        .forEach((line, i) => c.text(line, 270, 136 + 26 * i, { size: 19, align: 'center', tone: 'peak' }));
      return;
    }
    events.forEach((event, i) => {
      const y = 38 + 62 * i, on = i === chosen;
      c.text(when(event.start), 180, y, { size: 19, align: 'right', tone: on ? 'peak' : 'text' });
      const [title] = iolocal.wrap(event.title, 262, { size: on ? 22 : 19, lines: 1 });
      c.text(title, 202, on ? y - 9 : y, { size: on ? 22 : 19, tone: on ? 'peak' : 'text' });
      if (on) {
        c.text(until(event), 202, y + 15, { size: 16 });
        c.brackets(54, y - 28, 420, 56);
      }
    });
    c.text('Press: read again', 270, 208, { size: 16, align: 'center' });
  });
}

iolocal.on('turn', (steps) => {
  chosen = Math.max(0, Math.min(events.length - 1, chosen + Math.sign(steps)));
  draw();
});
iolocal.on('press', () => { read(); draw(); });
iolocal.on('resume', () => { read(); draw(); });
// The time left changes by the minute; the same picture again is not sent to the glasses.
setInterval(() => { read(); draw(); }, 60000);
read();
draw();
