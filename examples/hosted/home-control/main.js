// Home Assistant on the glasses. Turn: choose. Press: switch it. The address, the access token and
// the list are filled in on the phone (Glasses, Apps, Set up); nothing of them is in this file.
//
// The calls are those of Home Assistant's REST API (developers.home-assistant.io/docs/api/rest):
//   GET  /api/states/<entity_id>            one entity, or 404
//   POST /api/services/<domain>/<service>   with { "entity_id": ... }
// each with "Authorization: Bearer <token>". A token that is not accepted gives 401.
'use strict';

// What a press does, by the first part of the entity's name. Everything else is only shown: locks
// and alarms ask for more care than one press.
const actions = {
  light: 'toggle', switch: 'toggle', fan: 'toggle', input_boolean: 'toggle', media_player: 'toggle', climate: 'toggle',
  scene: 'turn_on', script: 'turn_on',
};
const rows = 4;

let items = []; // { id, name, state }
let chosen = 0;
let problem = '';
let note = '';
let busy = false;
let timer = 0;
let round = 0;

function setUp() {
  round += 1;
  const { missing } = iolocal.settings;
  const ids = String(iolocal.settings.get('entities') || '').split(',').map((id) => id.trim().toLowerCase()).filter(Boolean);
  const odd = ids.find((id) => !/^[a-z0-9_]+\.[a-z0-9_]+$/.test(id));
  problem = missing.length ? `Fill in on your phone, in Lens under Apps: ${missing.join(', ')}`
    : !iolocal.fetch ? `Switch on ${iolocal.settings.get('address')} for this app in Lens`
      : odd ? `"${odd}" is not an entity ID. They look like light.kitchen` : '';
  const kept = items[chosen]?.id;
  items = problem ? [] : [...new Set(ids)].slice(0, 12).map((id) => items.find((item) => item.id === id) || { id, name: id, state: '...' });
  chosen = Math.max(0, items.findIndex((item) => item.id === kept));
  clearInterval(timer);
  if (!problem) timer = setInterval(read, (iolocal.settings.get('every') || 15) * 1000);
  draw();
}

async function ask(path, body) {
  const answer = await iolocal.fetch(iolocal.settings.get('address') + path, {
    method: body ? 'POST' : 'GET',
    headers: { Authorization: `Bearer ${iolocal.settings.get('token')}`, 'Content-Type': 'application/json' },
    body: body && JSON.stringify(body),
  });
  if (answer.status === 401) throw new Error('Home Assistant does not accept the token. Type it again in Lens');
  return answer;
}

function take(item, entity) {
  const { friendly_name: name, unit_of_measurement: unit, current_temperature: warm } = entity.attributes || {};
  item.name = String(name || item.id);
  item.state = String(entity.state).replaceAll('_', ' ') + (unit ? ` ${unit}` : '') + (warm === undefined || warm === null ? '' : `, ${warm}\u00b0`);
}

// One entity after the other: all states at once can be more than an app may be sent.
async function read() {
  if (busy || problem && !items.length) return;
  busy = true;
  const mine = round;
  try {
    for (const item of items) {
      const answer = await ask(`/api/states/${item.id}`);
      if (mine !== round) break;
      if (answer.ok) take(item, await answer.json());
      else item.state = answer.status === 404 ? 'not found' : `error ${answer.status}`;
    }
    if (mine === round) problem = '';
  } catch (error) {
    if (mine === round) problem = error.message;
  }
  busy = false;
  draw();
  if (mine !== round) read();
}

async function press() {
  if (problem) { note = ''; return read(); }
  const item = items[chosen];
  if (!item) return;
  const domain = item.id.split('.')[0], action = actions[domain];
  if (!action) { note = 'This one is only shown'; return draw(); }
  note = `${item.name}: asked`;
  draw();
  try {
    const answer = await ask(`/api/services/${domain}/${action}`, { entity_id: item.id });
    if (!answer.ok) throw new Error(`Home Assistant answered ${answer.status}`);
    note = '';
    // The states that changed come back with the answer.
    for (const entity of await answer.json()) {
      const changed = items.find((other) => other.id === entity.entity_id);
      if (changed) take(changed, entity);
    }
    // Some devices take a moment to say what became of it.
    setTimeout(read, 1000);
  } catch (error) { note = ''; problem = error.message; }
  draw();
}

function draw() {
  iolocal.draw((c) => {
    if (problem || !items.length) {
      const lines = iolocal.wrap(problem || 'Nothing to show', 440, { size: 19, lines: 5 });
      lines.forEach((line, i) => c.text(line, 270, 96 + 26 * (i - (lines.length - 1) / 2), { size: 19, align: 'center', tone: 'peak' }));
      c.text('Press: try again', 270, 204, { size: 16, align: 'center' });
      return;
    }
    const top = Math.max(0, Math.min(chosen - 1, items.length - rows));
    items.slice(top, top + rows).forEach((item, i) => {
      const y = 28 + 44 * i, on = top + i === chosen, tone = on ? 'peak' : 'text';
      const [state = ''] = iolocal.wrap(item.state, 170, { size: 19, lines: 1 });
      const [name = ''] = iolocal.wrap(item.name, 400 - iolocal.measure(state, 19), { size: 19, lines: 1 });
      c.text(name, 62, y, { size: 19, tone });
      c.text(state, 478, y, { size: 19, align: 'right', tone });
      if (on) c.brackets(44, y - 19, 452, 38);
    });
    c.text(note || `${chosen + 1} of ${items.length}`, 270, 208, { size: 16, align: 'center' });
  });
}

iolocal.on('turn', (steps) => {
  if (!items.length) return;
  chosen = Math.max(0, Math.min(items.length - 1, chosen + Math.sign(steps)));
  note = '';
  draw();
});
iolocal.on('press', press);
iolocal.on('resume', read);
iolocal.on('settings', () => { setUp(); read(); });
// Only the place in the list is saved, and only when the app is left: never the token.
const keep = () => { if (items[chosen]) iolocal.storage.set('chosen', items[chosen].id).catch((error) => console.log(error.message)); };
iolocal.on('pause', keep);
iolocal.on('stop', keep);

(async () => {
  setUp();
  const last = await iolocal.storage.get('chosen').catch(() => null);
  chosen = Math.max(0, items.findIndex((item) => item.id === last));
  read();
})();
