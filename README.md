# Glasses

Software for the RayNeo iO glasses. The glasses show a dashboard, listen, and answer questions. All
the data stays on machines that you own, and on your own accounts with Apple and your AI provider.

The firmware part writes to the flash of the glasses. I tested it on one pair of glasses only, on
stock firmware 1.0.8.22 only. It can leave your glasses on the stock firmware until you install
again, and an error in it can stop them from working. Do not let RayNeo's app update or downgrade
the stock firmware while io-local is installed.

There are three parts.

| Part | Folder | Runs on | What it does |
|---|---|---|---|
| Lens | `ios/` | iPhone | Holds the Bluetooth link to the glasses. Records meetings. Sends the dashboard. Runs the hosted apps. Updates the firmware. See [ios/README.md](ios/README.md). |
| Relay | `relay/` | A Linux desktop | Transcribes with a local Whisper server. Asks Claude, or OpenAI, Gemini or a compatible server on your own computer if you set that. Translates. Keeps meetings, to-dos and voices. See [relay/README.md](relay/README.md). |
| io-local | `io-local/` | The glasses | Custom firmware, installed beside the stock firmware. It is built on [RayNeoOrange](https://github.com/std-microblock/RayNeoOrange) by std-microblock. See [io-local/README.md](io-local/README.md). |

## What it does

I use most of these every day. `io-local/README.md` has a list of what is proven on the glasses and
what is not.

| What | How it works |
|---|---|
| Dashboard | The glasses show the time, the weather, the one thing that matters now, and a list of calendar entries and to-dos. More pages are beside it when you turn your head. |
| Your own dashboard | Lens has a page where you design a home page and send it to the glasses. The glasses keep up to eight and draw them without the phone. This is new and I have not run it on the glasses yet. See [creator/FORMAT.md](creator/FORMAT.md). |
| Listening | The glasses listen with their own microphone, all day if you want. When the phone is away they keep the sound and send it later. The relay writes it up. |
| Ask | Say "Hey Claude" and a question while the glasses listen all day, or open Ask on the glasses. The answer comes up on the glasses. You can change the wake phrase in Lens. |
| Translate | Speech in another language shows in English. What you say in English comes back in that language, with a line that tells you how to say it. |
| Notifications | The glasses show the notifications of the phone, for the apps that you choose. |
| Directions | The next turn and a small map show while you drive. On foot, an arrow turns with your head. I have not proven the arrow on a walk yet. |
| Agents | The glasses show the coding agents on the desktop and let you answer them. |
| Hosted apps | You can write a small app in JavaScript. It runs on the phone and the glasses draw it. This is new. See [examples/hosted/README.md](examples/hosted/README.md). |

Two older parts are still in the tree. `src/`, `res/` and `manifest.json` are Beacon, an app for the
stock firmware. `control/` is an earlier study of the glasses in Rust. The relay uses `control/` to
keep the settings of the glasses.

The phone reaches the relay through Tailscale. The relay listens on `127.0.0.1:8460` only, and
`tailscale serve` puts it on your tailnet. The relay answers only the owner of the tailnet node.
There is no key in the phone app.

## Local values

Some values are different for each person. They are in files that git ignores. For each file there
is an example in the tree. Copy the example and put your values in the copy.

| File | Example | What it holds |
|---|---|---|
| `ios/Local.xcconfig` | `ios/Local.example.xcconfig` | Your Apple team ID and the start of the bundle identifiers. |
| `ios/ExportOptions.plist` | `ios/ExportOptions.example.plist` | Your Apple team ID, for the upload to TestFlight. |
| `relay/local.json` | `relay/local.example.json` | The Bluetooth address and name of your glasses, and six bytes that name the desktop to them. Only the old Bluetooth path from the desktop needs this file. |
| `local.env` | none | `LENS_MAC_HOST`, the ssh name of your Mac. `LENS_EXPORT_OPTIONS`, if the export options file is not in the usual place. `ios/upload.sh` and `io-local/tools/test_lens_link.sh` read this file. |

The Claude API key is not in a file in this tree. The relay reads `ANTHROPIC_API_KEY` from its
environment. Put the key in `~/.config/glasses-relay/env` with mode 600, or sign in with
`ant auth login`. For another provider, see "Choosing the AI" in [relay/README.md](relay/README.md).

Beacon and `control/` have the placeholder host `relay.example.ts.net`. For Beacon, put your host in
`src/GlanceScene.ts`, `src/BeaconWidget.ts` and `manifest.json` before you build. For `control/`,
set `GLASSES_RELAY_URL`.

## Start the relay

You need Node 22.18 or later, Tailscale, and a Whisper server on `127.0.0.1:8178`.

```bash
cd relay && npm ci
mkdir -p ~/.config/systemd/user && cp glasses-relay.service ~/.config/systemd/user/
systemctl --user enable --now glasses-relay
sudo tailscale serve --bg --https=8460 http://127.0.0.1:8460
curl -s http://127.0.0.1:8460/api/health
```

The unit file expects this tree in `~/Projects/glasses`. Change `ExecStart` if your tree is in a
different folder.

After a change to `relay/server.mjs`:

```bash
node --check relay/server.mjs
systemctl --user restart glasses-relay
journalctl --user -u glasses-relay -n 20 --no-pager
```

A restart stops a recording for a few seconds. Lens continues with its next piece of audio. Do not
restart during a meeting.

Meetings and transcripts are in `~/.local/share/glasses-relay/`. They are private. Do not paste them
into logs or bug reports.

## Tests

```bash
# Relay. Some tests run the settings core, so build it first.
(cd control && cargo build)
cd relay && npm ci && npm test

# The relay's Bluetooth transport, with the firmware's own responder
cd io-local/firmware && cargo build --target x86_64-unknown-linux-gnu -p io-local-desktop-sim --bin rnlink_stdio
cd ../.. && python3 -m unittest relay.test.rnlink_transport_test relay.test.rnlink_firmware_test

# Firmware, on the host
cd io-local/firmware
export IO_LOCAL_TEST_FONT=/usr/share/fonts/noto/NotoSans-Regular.ttf   # your copy of Noto Sans, a .ttf file
cargo test --target x86_64-unknown-linux-gnu -p io-local-ui -p io-local-protocol -p io-local-shell \
  -p io-local-desktop-sim -p io-local-bt -p io-local-app-dashboard -p io-local-app-hub -p io-local-app-sdk \
  -p io-local-app-nav -p io-local-app-reader -p io-local-app-settings -p io-local-sensors -p io-local-hal \
  -p io-local-celt -p io-local-imu -p io-local-app-hosted -p io-local-layout
cargo test --target x86_64-unknown-linux-gnu -p io-local-storage   # alone: its features clash with the others

# The settings core
cd control && cargo test

# The link code of Lens and the sample hosted apps, with the firmware's responder.
# This needs a Mac that you can reach with ssh.
./io-local/tools/test_lens_link.sh
```

Some of the Python tests need the stock firmware package from RayNeo. That package is not in this
tree. Those tests are skipped when the package is not there.

To build a firmware package that you can install, you need the original stock update file from
RayNeo. `io-local/README.md` tells you how. Read it to the end before you install: the firmware
writes to the flash of the glasses.

## Before you make the tree public

`tools/export-public.sh <folder>` copies the tree into an empty folder and looks for private values
in the copy. It stops with an error if it finds one. Put your own private strings, one on each line,
in `local/private-strings.txt`. Git ignores that file.

## Licence

MIT. See [LICENSE](LICENSE). Some parts come from other people and keep their own licence. See
[NOTICE](NOTICE).
