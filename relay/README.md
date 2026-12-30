# Glasses relay

Runs on the desktop. The Lens iPhone app and the glasses app call it over Tailscale; it calls the local Whisper
server (127.0.0.1:8178) for speech-to-text and a language model for answers, live notes and meeting write-ups.
The model is Claude unless you choose another: see [Choosing the AI](#choosing-the-ai).

- `server.mjs`: the whole service. Binds to 127.0.0.1:8460. Only the tailnet node's owner is answered.
- `llm.mjs`, `llm-config.mjs`, `llm-http.mjs`, `llm-claude.mjs`, `llm-openai.mjs`, `llm-gemini.mjs`: the one way
  the relay asks a language model anything, and one file for each way of asking.
- `package.json`: `npm test` runs the tests, after `shared/prompts/check.mjs`. They use a made-up Whisper and made-up models. `npm run check-ai` asks
  the real one a tiny question, when you run it.
- `../shared/prompts/`: the prompts and small rules that the relay and Lens without a relay both use. `prompts.json`
  has the prompts, `rules.mjs` the rules, `vectors.json` what each rule must give. After a change made on purpose, raise the
  number in `VERSION` and run `node shared/prompts/check.mjs --write`. The relay does not start without this folder.
- `glasses-relay.service`: the user unit. Copy it to `~/.config/systemd/user/`. It expects this repo in `~/Projects/glasses`; change the path in `ExecStart` if yours is somewhere else.
- Meetings are stored in `~/.local/share/glasses-relay/meetings/` (one JSON file each). Audio is not kept.
- Clean-room glasses settings and firmware state are stored in
  `~/.local/share/glasses-relay/glasses-control.json` (mode 600). `GET`/`PUT /api/glasses/settings` (also
  `/config`) reads/updates validated settings; `GET /api/glasses/firmware`, `POST .../check`, and `POST
  .../install` expose firmware state, read-only RNLink/BLE prechecks, and guarded installation. Installation from
  this path is locked. To install io-local, use Lens or `io-local/tools/install_trial.py`.

Put it on the tailnet once (needs sudo): `sudo tailscale serve --bg --https=8460 http://127.0.0.1:8460`

Claude credentials: `ant auth login`, or `ANTHROPIC_API_KEY=...` in `~/.config/glasses-relay/env` (mode 600),
then `systemctl --user restart glasses-relay`. The key is read from the environment only. Do not put it in this tree.

## Choosing the AI

With nothing set, the relay uses Claude. To use OpenAI, Google Gemini, or a model on your own computer:

1. Put the key in `~/.config/glasses-relay/env` (mode 600). Keys are read from the environment only. The relay
   refuses to use a `local.json` with a key in it.

   | Provider | `provider` | Environment |
   | --- | --- | --- |
   | Claude | `anthropic` | `ANTHROPIC_API_KEY`, or `ant auth login` |
   | OpenAI | `openai` | `OPENAI_API_KEY` |
   | Google Gemini | `gemini` | `GEMINI_API_KEY` |
   | Ollama, LM Studio, llama.cpp, or anything else that speaks OpenAI's Chat Completions | `compatible` | `GLASSES_AI_BASE_URL`, unless `baseUrl` is in `local.json`; `GLASSES_AI_API_KEY` if the server wants a key |

2. Make `local.json` beside this file with an `ai` part. `local.example.json` has one example for each. Take only
   the `ai` part unless you also use the old Bluetooth path.

       { "ai": { "provider": "openai", "models": { "smart": "...", "fast": "..." } } }

   `smart` writes answers, translations and write-ups. `fast` does cards, sorting and web searches, and it has to
   answer within 8 seconds. `draft` is optional, for Hindi and Marathi while they are being said. Without `fast`,
   `smart` does everything. The relay has no list of models, because they change. Current names are at
   [OpenAI](https://developers.openai.com/api/docs/models) and [Google](https://aistudio.google.com/docs/models),
   and `ollama list` shows your own.
3. Run `npm run check-ai`. It sends each model one short question with nothing of yours in it, and says what is
   wrong if it fails. A paid provider charges for it. The relay never runs it by itself.
4. `systemctl --user restart glasses-relay`.

If a setting is wrong, the relay still runs, but everything that needs the model says what to fix. It does not fall
back to another provider.

Other settings in `ai`, all optional:

- `use`: another provider or model for one purpose: `cards`, `ask`, `translate`, `notes`, `summaries`, `memory` or
  `agents`. For example, `"use": { "cards": { "provider": "compatible", "baseUrl": "...", "models": { ... } } }`
  keeps the cards on your own computer. With the same provider, say only what is different.
- `assistant`: the name it goes by. It is `Claude` with Claude and `Assistant` otherwise. The wake phrase starts as
  "Hey" and that name, until Lens sends another. If Lens already has a phrase, change it there.
- `search`: `true` lets OpenAI or Gemini search the web. It is off at first, because both ask for something the
  glasses cannot do: OpenAI wants its sources shown as links, and
  [Google's terms](https://aistudio.google.com/docs/terms) want its search suggestions shown with the answer and the
  answer left unchanged. The relay shows a short answer alone. Read the terms and decide for yourself.
- `quickEffort`: how hard to think where speed matters. OpenAI starts at `low` and Gemini at `minimal`. Some models
  take `none`. A `compatible` server is told nothing unless you set this.
- `quickSeconds`: how long a card may take: 8, or 20 for `compatible`.
- `maxOutput`: the most tokens for one answer, thinking included: 32000, or 8192 for `compatible`.
- `maxInput`: the most characters to send at once. Longer text loses its middle. Set this for a local model. A day's
  write-up can send several hundred thousand characters, and a server with a small context can drop the start, where
  the instructions are, without saying so.

### What works with which

Only Claude has been used for real. The other three are tested **only against made-up servers**, written from the
providers' documentation in December 2026. I had no key to try them with.

| | Claude | OpenAI | Gemini | Compatible |
| --- | --- | --- | --- | --- |
| Tried for real | yes | no | no | no |
| Cards, answers, translation, notes | works | works | works | works; quality is up to the model |
| Web search | works | works with `"search": true` | works with `"search": true` | not supported |
| Sorting a question (tools) | works | works | works | works; in words if the model has no tools |
| Write-ups of days, briefing, nudges (JSON) | works | works | works | works; JSON mode or plain words if there is no schema |
| Long write-ups (streaming) | works | works | works | works |
| Rules kept ready between requests (caching) | works | works without the relay's marker; up to OpenAI | works without the relay's marker; up to Google | up to the server |
| How hard to think | works | works; left out if the model refuses it | works; left out if the model refuses it | only `quickEffort` |
| Another model when one cannot answer | works | not supported | not supported | not supported |

- Without web search, a question that needs it is answered from what the model knows, and the answer starts with
  "Not looked up:". A card that needs it is not shown.
- With every provider but Claude, JSON is checked, and asked for once more if it does not fit.
- When a model refuses one of these extras, the relay goes on without it and says so once in the log.

### Where your words go

Choosing a provider is choosing who gets the text of what the glasses hear.

- Sound is turned into text on this computer. The recordings and the voiceprints are never sent to a provider.
- The provider gets text: what was heard, with the names of the people you have named; your questions; lines to
  translate with the few before them; transcripts for write-ups; earlier write-ups and to-dos when you ask about the
  past; what a coding agent's terminal shows; your `profile.txt` and vocabulary; and, with a question, the place and
  weather your phone last reported.
- Calendar entries are not sent. They are matched on this computer. What is said aloud about a meeting is sent like
  anything else, and so is the title you give a meeting you record, when you ask about the past.
- The relay asks OpenAI and Google not to store the requests (`store: false`). They still keep logs for a while to
  look for abuse: see [OpenAI](https://developers.openai.com/api/docs/guides/your-data) and
  [Google](https://aistudio.google.com/docs/terms).
- **With Gemini's free quota, Google uses what you send to improve its products, and people may read it.** That is
  other people's conversations too. Use a project with billing on.
- With `compatible` at an address on this computer, nothing leaves it, as long as the server runs the model itself.
  Ollama can also pass requests to models in its cloud. `use` can still send one purpose elsewhere.
- Plain `http://` is accepted only for your own machine and network. The key and the text go to the address you set
  and are not sent on to another if the server redirects.

## Other set-up

The old Bluetooth path from this computer to stock glasses (`rnlink_transport.py`) needs the address of your
glasses and six bytes that name this computer to them. Copy `local.example.json` to `local.json` and put them
there, or set `GLASSES_BLE_ADDRESS` and `GLASSES_BLE_PHONE_ID`. Git ignores `local.json`. Lens does not use
this path.

Road lines for the glasses' driving map (`GET /api/roads?lat=&lon=&radius=`) come from a local OpenStreetMap
database, `~/.local/share/glasses-relay/roads/roads.db` (`GLASSES_ROADS_DB` overrides the path). To rebuild it:

    cd ~/.local/share/glasses-relay/roads
    curl -fLo src/region-latest.osm.pbf https://download.geofabrik.de/<your region>-latest.osm.pbf
    venv/bin/python -I <this repo>/relay/tools/import_roads.py src/region-latest.osm.pbf roads.db

The venv only holds pyosmium (`uv venv venv && uv pip install --python venv/bin/python osmium`). The relay picks up
a new database without a restart.

## Voices

Before Whisper is given a recording, Silero VAD says whether anyone speaks in it; a recording with no speech
is not transcribed, because Whisper writes a sentence for music and noise all the same. Speech is then matched
against the voices the wearer has named, so lines can carry who said them. All of this runs on this machine's
processor through `sherpa-onnx-node` (`voices.mjs`, `voices-worker.mjs`); nothing about a voice is sent anywhere.

`./fetch-voice-models.sh` downloads the two models into `~/.local/share/glasses-relay/models/` and checks
their sums. Without them the relay starts and works as before, with one line in the log saying voices are off.
`GLASSES_VOICE_MODELS` points somewhere else; `GLASSES_VOICE_THREADS` (default 4) is how many threads the
speaker model may use.

Voiceprints are kept in `voices.json` in the data folder (mode 0600). They are biometric data: they are never
logged and no route returns them. The log has names, scores and timings only.

- `GET /api/voices` gives `{ ready, voices: [{ id, name, known, me, clips, seconds, lastHeard }] }`.
- `POST /api/voices/enrol?name=Sam[&me=1][&id=...]` with 10 to 40 seconds of one person talking.
- `PUT /api/voices/<id>` with `{ name?, me?, mergeInto? }`; `DELETE /api/voices/<id>`.
- `POST /api/proactive?known=1` and, for all-day listening, `POST /api/meetings/<id>/audio?known=1` keep
  only what a named person said. Anything else, the television included, is dropped and not kept.

The glasses mark the speech that is loud enough to be the wearer's, and the phone sends the marks with the sound.
A sentence that is plainly marked is the wearer's, whatever the voiceprint says. The relay also learns the
wearer's voice from such sentences (`own.mjs`).

The thresholds in `voices.mjs` were measured on 19 real speakers reading aloud (9 English from LibriSpeech,
10 German from Multilingual LibriSpeech; 268 clips of 3 to 8 seconds). Against a profile made from four
clips, no other speaker scored above 0.53 and the right speaker fell below 0.55 in 1 clip in a hundred
(2 with noise added at 10 dB, 6 to 7 when cut to 1.5 or 2 seconds). A voice is given a name at 0.55 or more, and only if it
is 0.08 more like that person than like any other named person. Two single clips of different people reached
0.60 in none of 33,481 pairs, which is the line for counting an unnamed voice as one heard before. These are
clean recordings of people reading: a noisy room, a far microphone and overlapping talk will do worse.
Synthetic voices (espeak-ng) are not told apart by the model at all and say nothing about people.

## Asking, keeping and approving

`POST /api/ask` with `{ question }` takes one thing said to the glasses and answers
`{ answer, from, when }`. The quick model sorts it while the plain answer is already being written, so a
plain question takes no longer than before:

- `from: "general"`: answered from what Claude knows.
- `from: "memory"`: a question about the wearer's own past ("what did Dana say about the deadline"). It is
  answered only from what this machine kept: the days already written up (the last 14 unless a day was
  named, 31 at most), the open to-dos, and the transcript lines that carry the words asked about, at most
  30,000 characters in all. What an unnamed voice said in an all-day record is left out once voices are
  named, as it is from the day's write-up. The answer ends with when it was said, `(Tue 2:14 PM)`, and
  `when` is that moment as ISO 8601, or `""`. What is not there is answered `Not in what I heard.`
- `from: "web"`: needed looking up today. Without web search it is `general`, and starts with "Not looked up:".
- `from: "capture"`: "note …", "remember to …", "remind me to …", "add … to my list", "to-do …" put a
  to-do on the list the glance screen reads (`from: "said"`) and answer `Added: …`; the reply then also
  carries `captured: { title, due }` (`due` ISO 8601 or `null`). Only those openings do this
  (`isCapture` in `shared/prompts/rules.mjs`): "remember when we …?" is a question. Something already on the list is not
  added again and comes back without `captured`.
- `from: "timer"`: "set a timer for ten minutes", "timer 3 minutes pasta", "cancel the timer". Worked
  out from the words alone (`timerSaid` in `shared/prompts/rules.mjs`), with no call to Claude: seconds, minutes and hours, in figures
  or words, "half an hour", "a minute and a half". The reply carries `timer: { seconds, label, at }` to
  start one (`at` is when it was asked for) or `timer: { cancel: true, label, all }` to stop one; the
  phone runs the timer and tells the glasses. One that cannot be set (no length, a day or more) is
  answered without `timer`. Asked for by "Hey Claude" while listening all day, the timer goes to the phone
  as `timers: [...]` on its next piece of audio or sentence, beside `reminders`.

"Hey Claude" is what wakes it ("Hey Assistant" with another AI) unless another phrase is chosen in Lens: `GET /api/wake-phrase` gives `{ phrase }`,
and `PUT` with `{ phrase }` changes it or answers 400 with the reason in `error` and keeps the old one. It is
kept in `wake-phrase.txt` in the data folder. The rules and the matching are in `shared/prompts/rules.mjs`. A phrase has 2 to 4
words, letters only, at least 3 syllables and at most 32 characters, and not only everyday words. A phrase of
your own is matched by its sound as well as its spelling, so a word that Whisper writes wrong can still count.
"Hey", "hi" and "okay" in front count as the same word. Without one of them in front, the same words in ordinary
talk also wake it. The matching is tested with written text only. I have not measured it with real speech.

Every answer fits the 240 bytes the glasses hold. The journal has which way a question went, sizes and
timings, never the words.

`GET /api/agents/<pane>/reply` carries `needs` when the agent is waiting on the wearer, `null` otherwise:
`{ text, options, kind, id }`. `text` is what it asks, word for word from its pane, at most 240 bytes;
`kind` is `permission`, `confirm` (y or n), `question` or `unknown`; `options` are the answers that can be
given from the glasses, out of `yes`, `no` and `stop`; `id` marks that prompt. `POST` to the same path with
`{ choice, prompt: <id> }` sends the key that prompt takes for that answer. It is refused with 409 when the
pane no longer shows the prompt the `id` was made from, when the agent is no longer waiting, for
`continue`, and for any answer whose key is not certain (`approvals.mjs`): a plain yes is never the option
that stops asking, a number is pressed only in Claude Code, and other agents are answered only with a key
their own prompt names. The journal has the agent, the pane, the kind and the choice, never the command.

## Translation

`POST /api/translate` takes a WAV file of one sentence and answers `{ heard, english }`. `?from=` names the
language, such as `de`, or a conversation in two languages: `de-en`, `es-en`, `hi-en` or `mr-en`. `auto` lets the
relay find out. `?partial=1` is the sentence so far, sent while the person is still talking.

- With `from=auto` and `two=1` the relay learns the language of the other person from what they say. The wearer
  can also name it aloud: "in German". What the wearer then says in English comes back in that language. It is
  forgotten after ten quiet minutes, or when Translate starts again.
- With `say=1` the answer to the wearer's English also has a say-it line: how to say it, in plain letters with
  the stressed part in capitals, such as `GOO-ten MOR-gen`. The glasses cannot draw Hindi, Marathi or Russian
  letters, so for those languages the say-it line is what they show.
- Who spoke is worked out from how loud the speech was at the glasses (`own.mjs`). It is a guess. A sentence that
  is not clear counts as the wearer's.

Whisper hears the words, and the model does the finished sentence. For a sentence so far, the relay uses Whisper's
own English or a quicker model. The relay does not keep the audio. The log has language codes, sizes and
timings, never the words. I have not measured how good the say-it lines are in each language.

## Firmware for the glasses

`io-local/build-candidate.sh` puts its results where the relay looks for them. The relay does not send them to
the glasses. Lens fetches them and does that.

- `GET /api/glasses/firmware/update` gives the name, size and sums of the update for glasses that run io-local.
  `GET .../update/payload` gives the file.
- `GET /api/glasses/firmware/package` lists the files of the package for glasses that run stock, and `GET
  .../package/<name>` gives one of them.

The relay offers neither until the package matches an audit report that says `PASS`. `GLASSES_FIRMWARE_CANDIDATE`
and `GLASSES_IO_LOCAL_PAYLOAD` name other folders.

`POST /api/glasses-backup/next` takes the read-only backup that Lens carries from the glasses. It is kept in
`backup/` in the data folder. It holds the pairing keys of the glasses, so keep it private. `node
relay/tools/verify-backup.mjs` checks it. The comparison with stock's files needs RayNeo's package, unpacked
(`GLASSES_STOCK_PACKAGE` for the relay, `--package` for the tool).

## Hosted apps

`GET /api/hosted-apps` lists the `.rpk` files in `build/hosted/`, and `GET /api/hosted-apps/<name>.rpk` gives
one. `GLASSES_HOSTED_APPS` names another folder. The relay does not run them. See `examples/hosted/README.md`.

## Mirror

`/mirror` on the relay is a page that shows what the glasses show, live. Open it on your computer. Then
switch the mirror on in Lens: Glasses, Mirror. "Record" makes a video and "Save PNG" a picture. Your
browser makes both and saves them on that computer. You can choose the size (1x, 2x, 3x) and green or grey.

The page follows the same rule as the rest of the relay: only the owner gets it. The relay passes the
pictures on and keeps none. It writes nothing of them to disk and has no line for them in the journal. Lens
sends pictures only while a page is open. A page that cannot keep up misses some, and then gets a whole
picture again.

Lens posts to `POST /api/mirror`. The answer says how many pages watch and if one needs a whole picture. The
page listens at `GET /api/mirror/watch` (server-sent events). The code is in `mirror.mjs` and `mirror/`. To
write the test's pictures again after a change of the format, run the firmware test `mirror` with
`IO_LOCAL_MIRROR_OUT=<path>/relay/test/fixtures/mirror.json`.

## Brought up before it is asked for

Three things Lens asks for by itself and puts on the glasses' Live page. Each is written from the days
already written up and the to-do list; what to look at is worked out in `ahead.mjs` and Claude only words
it. Every line is at most 120 bytes. A calendar entry is matched against what was kept on this machine and
is never sent to Claude or any other model. The journal has counts and timings, never the lines.

- `GET /api/briefing/<YYYY-MM-DD>` gives `{ lines, written }`: at most five lines for the morning of that
  day. Up to three say what is necessary, from the day before's write-up (`necessary`, `mine`) and the open
  to-dos due that day or overdue; then the first timed calendar entry of the day and, for today, the
  weather, both as the phone last reported them. It is written once and kept in `memory/briefing-<day>.json`,
  so it reads the same all day. One with no lines is not kept and is made again when asked for.
- `GET /api/nudges` gives `{ nudges: [{ id, what, since, who? }] }`, three at most: what the last 14 days'
  write-ups have under `mine` or `necessary`, said a whole day and 24 hours ago or more, with no to-do
  ticked off for it since. The matching is by the words the two share, not by Claude, which is asked once
  for each to word it. `since` is the day it was first said; `who` is who asked, when the write-up named
  them. `POST /api/nudges/<id>` with `{ action }` answers one: `done` (also ticks off the to-do it was),
  `later` (back in 24 hours) or `drop`. It replies with what is open after that. To-dos ticked off are
  kept for a month in `todos-done.json`, which is what tells a kept promise from an open one.
- `POST /api/prep` with `{ title, start, people? }` gives `{ lines }`, three at most, for a meeting about
  to start: what was decided last time and what is owed either way, from the lines of the last 60
  written-up days and the earlier meeting write-ups that name one of the people or carry the title's
  words. A title that says nothing ("Weekly sync") is matched by its people alone. When nothing was kept
  about it the lines are empty and Claude is not asked.

## Sound that arrives late

The glasses keep what their microphone hears while the phone is away, and the phone sends it on when
it can. Such a piece says when it was recorded, and that it is late:

- `POST /api/meetings/<id>/audio?at=<ISO time>&late=1` (a WAV file) puts the words into the day's
  transcript at the time they were said, not at the end. If `<id>` is today's listening session and
  the time belongs to another day's, the piece goes to that day's. The answer carries `late: true`
  and the `session` it went to.
- Nothing else is done about late sound: no note, no card, no answer to "Hey Claude", no reminder, and
  nothing waiting for the phone is handed over with the answer.
- `POST /api/proactive?at=<ISO time>` keeps a sentence at the time given.
- A time more than 30 days back or more than two minutes ahead is ignored, and the piece is kept as
  if it had just been said.

Write-ups follow. Lines are kept in order of time; a session's write-up waits two minutes after its
last late piece (`GLASSES_LATE_SETTLE_MS`), and the place it has written up to is kept as a time as
well as a count, so a line that lands before that place does not shift what is written next. A late
line that falls inside a conversation already written up marks it `stale`, and it is written again
with the line in it. Its to-dos are not gathered a second time and nothing is pushed to the phone.

Not done yet: a late line that falls where no conversation was written up (before the first, or
between two) joins the next write-up out of place; a day with no session at all gets none made for
it; one piece has one time, so a long piece with quiet inside drifts by the quiet left out.
