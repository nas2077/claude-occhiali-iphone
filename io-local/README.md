# io-local firmware for the glasses

Custom firmware for the RayNeo iO. It is installed beside stock Strix OS 1.0.8.22, with a boot
switcher that can start either one. I use it every day on my own glasses.

`firmware/` is [RayNeoOrange](https://github.com/std-microblock/RayNeoOrange) (MIT, see `LICENSE`)
imported at upstream commit `b6f5b93`, plus our changes. The changes started with the port from
stock 1.0.8.13 to 1.0.8.22, the dashboard app and its package store, and settings readback. Compare
`firmware/` with upstream at that commit to see exactly what differs.

## Read this before you install

I tested this on one pair of glasses only, on stock 1.0.8.22 only. I do not know what it does on
another pair or on another stock version.

- The install writes to the flash of the glasses. An interrupted write or an error in this firmware
  can stop your glasses from working. There is no warranty.
- A crash can leave the glasses on the stock firmware. They stay on it until you install io-local
  again.
- Do not let RayNeo's app update or downgrade the stock firmware while io-local is installed. The
  switcher and the package are made for 1.0.8.22 only. A stock update can write over them.
- When Lens connects, it asks if the glasses may keep sound. A yes erases the start of the file
  system that the stock firmware uses for its data. You cannot undo this. The stock code shows that
  stock makes a new, empty file system if it runs again. See "Sound and settings on the storage
  chip".
- Make a backup of the storage chips from Lens, Maintenance, when io-local runs for the first time.
  The backup only reads. It holds the pairing keys of the glasses, so keep it private. There is no
  tool here that writes a backup back to the glasses.

## What is on the glasses

A press on the dashboard opens the app menu, if no to-do is chosen. Turn the crown or tilt your head
to choose, and press to open. A double press opens the quick panel on the dashboard. In the menu and
in Settings it goes home. A long press goes home from an app. On the dashboard it puts the display
to sleep.

| Item | What it does |
|---|---|
| Dashboard | A small clock, the date and the weather. Under them is the one thing that matters now, and under that a list of calendar entries, the next reminder and to-dos. Turn the crown to choose a to-do and press to tick it off. A second press in three seconds takes that back. |
| Look around | On the dashboard, turn your head about 10 degrees to a side to see the page there. Look back to go home. |
| More | Turn down past the last to-do. Notifications, Ask, Translate and a pause of 30 minutes are here. |
| To-dos, Live, Agents, Day | Pages of the dashboard. Live has the cards and the other lines that Lens brings up by itself. Agents shows the coding agents on the desktop. You can read one, answer it, or speak a prompt. |
| Navigation | The large map from upstream. Lens does not send routes to it. A route from Lens shows on the dashboard. |
| Reader | A text reader that you scroll with the crown or your head. It has one sample text. Lens does not send books to it yet. |
| Apps | Apps whose JavaScript runs on the phone. See "Hosted apps". |
| Settings | The list below. |

Notifications come from the phone to the glasses directly, after you allow it in Lens. Ask takes a
spoken question. Translate shows English under what was heard, and can show how to say your answer.
Lens sends every word that these pages show and does every lookup through the relay. The dashboard
app is in `firmware/crates/apps/io-local-app-dashboard`. The wire format is in
`firmware/crates/io-local-bt/src/dashboard_wire.rs` and, for Lens, in
`ios/Lens/Link/GlassesWire.swift`.

You leave some pages of the dashboard with a turn past the end. The list stops at the end first. Let
the crown rest for a moment and turn again. The footer says "Turn again to go back". A second new
turn in two seconds leaves the page.

While a route runs, the dashboard shows the next turn, a small map and the time of arrival. If you
walk, and the compass is set up, an arrow shows the way to walk and turns with your head. Lens plans
routes for cars only, so the route can be wrong for a walk.

### Your own dashboards

Design a dashboard in Lens and send it to the glasses. The glasses keep up to eight, in blocks 996 to
999 of the storage chip. They draw them themselves, so they work without the phone. Choose one in
Settings, Dashboard, or in Lens. The built-in dashboard is always there and you cannot delete it.

While you design, the glasses show what you make and store nothing. The preview ends when you leave
the page, when the link drops, or after a minute without a message from Lens.

The glasses go back to the built-in dashboard, and say so, in these cases:

- The stored dashboard is damaged or does not pass the check.
- Putting its picture together takes over 60 ms, five times running.
- The glasses restarted while they drew it, or restarted before it had been in use for 30 seconds.
- You hold the crown while you open the temples. This lasts until the next start.

The microphone, pause and battery signs are drawn last on every page. A dashboard cannot cover them.
The format is in [creator/FORMAT.md](../creator/FORMAT.md). The parser is in
`firmware/crates/io-local-layout`, and the drawing is in `io-local-app-dashboard/src/made`.

### Settings on the glasses

| Setting | What it does | As it comes |
|---|---|---|
| Brightness, Focus | The brightness, and the distance of the picture (1.5, 2.5 or 5 m). | 2.5 m |
| Look Around | The side pages of the dashboard. | On |
| Sensitivity, Auto Wake | The tap on the temple, and waking by a move of the head. | |
| Hold to open | In the menu, an item opens if you keep your head still on it. | Off |
| Quiet Home, Parallax, Debug HUD | From upstream. The debug display shows drawing figures. | |
| Motion | Full or Reduced. With Reduced, pages change at once. Motion is also reduced while you walk and under 20% battery. | Full |
| Factory depth | Uses the picture position that the factory stored for each eye. On my pair the picture then looks farther away. | Off |
| Crown | Light, Medium or Firm. A firmer crown needs a larger turn for each step. | Medium |
| Extra memory | Keeps the clock of the extra memory on while the glasses are open. It costs about 2 mA. | On |
| Dashboard | The built-in dashboard, or one that you made in Lens. | Built in |
| About | The battery, the version and the state of the compass. | |
| Roll Back | Goes back to the stock firmware. Press, turn to "Roll back", and press again. | |

## Listening

The glasses listen with their own microphone and send speech to the phone. Lens never uses the
microphone of the phone. The glasses mark speech that is loud enough to be from the wearer. The
relay uses the marks to tell the wearer from other people. This is a guess from loudness, and a loud
person close to you can be marked too.

When the phone is away, the glasses keep the sound and send it later. Lens has a pause, and so has
the More page.

### Sound and settings on the storage chip

Sound is kept in the part of the storage chip that the stock firmware uses for its data, blocks 465
to 1003. io-local writes to no other block of this chip. The last four blocks hold the saved
settings: Look Around, Hold to open, Motion, Factory depth, Crown, Extra memory, the compass, and the last events.
The write waits three seconds after a change. Nothing is written in the first 75 seconds after a
start or during an update. The trial switches are never saved, so they are off after each start.

Brightness, picture distance and the other display settings are kept by Lens. Lens sends them to the
glasses each time it connects.

## The compass

The glasses have an MMC5603NJ compass chip at address 0x30 on I2C bus 1. Do not write to address
0x30 on bus 0. The driver of the status light is there.

Set it up from Lens, Glasses, Maintenance, Compass. It takes about two minutes. Turn the glasses in
your hand in all directions. Then put them on and face north, east, south and west, with the Compass
app of the phone beside you.

The glasses save the calibration, and Lens keeps a copy. If the glasses lose theirs, Lens sends its
copy. Lens also sends the difference between magnetic north and true north for the place where you
are.

You can put a known calibration back with a link that you open on the phone:

```
lens://compass-restore?c=-55,-225,-5&r=508&f=-360,828,-429&e=70
```

| Part | What it is | Unit |
|---|---|---|
| `c` | The centre, x, y and z | Tenths of a microtesla |
| `r` | The radius | Tenths of a microtesla |
| `f` | The direction in which the head faces | Thousandths |
| `e` | The error of the set-up. You can leave it out. | Tenths of a degree |

The numbers are an example from my pair. Do not use them on yours. The log of the glasses gives your
numbers after a set-up, in the lines that start with `[MAG]`.

The walking check compares the compass with the course of the phone while you walk. It takes twenty
walks of eight steady seconds. If they agree, Lens sends one correction of at most 15 degrees. The
check runs on a route on foot, or for 15 minutes from Maintenance. I have not yet seen it give a
correction.

## Battery and temperature

| When | What the glasses do |
|---|---|
| A battery is at 50 °C | They show a warning. It ends at 46 °C. |
| A battery is at 55 °C, or at -15 °C | They show a warning, close the microphone and stop charging. Eight seconds later the display goes dark. They start again by themselves at 50 °C or at -10 °C. Bluetooth stays on. |
| A battery is under 0 °C or over 60 °C | They do not charge that side. |
| A battery is at 4600 mV or more | They do not charge that side until it is at 4399 mV. |
| The batteries differ by more than 200 mV | They show a warning once. Both are still charged. |
| A battery is at 10% or less | They switch the display off. They restart when both are at 15%. |

A reading must come three times before the glasses act, except for the charging limits for
temperature. The tests check these rules as logic. I have not heated, cooled or overcharged the
glasses to see them act.

The glasses also answer the charging case and the charging cable. The cable works. I have no record
yet of an answer to the case.

Deep sleep while folded, a slower processor, the sleep of the radio and ship mode are trials in
Lens. All are off. The sleep of the radio dropped the link in every test, so leave it off.

## Which firmware starts

The boot switcher reads a small sector of flash, the latch, to decide.

- The switcher spends the latch when it starts io-local. A new build is on trial: it erases the latch
  sector, and so is started again, once it has run for a minute, shown a picture and been reached by a
  phone. With no phone around it is judged after ten minutes by its display and its radio. The rules
  are in `io-local-hal/src/trial.rs`.
- A build that has passed is noted in the same sector by its checksum. From then on it erases the latch
  at the start of every run, so a restart in the first minute is no longer stock's.
- After a crash at any time, a hang while on trial, or eight starts in a row that did not last a minute,
  the glasses start stock. They start stock from then on, until the next install. The version reply of
  stock then carries a record of the reason.
- "Roll Back" in Settings does the same on purpose.
- A flat battery does not go back to stock. See the table above.
- A hang after the first minute with interrupts off restarts into io-local again.

To get back:

1. If the glasses do not respond, hold the crown for 10 seconds. This is a full restart. A build that
   has passed its trial starts again. If not, stock starts.
2. If io-local runs and you want stock, use "Roll Back".
3. If stock runs and you want io-local, install again. In Lens, open Glasses, Maintenance, "Install
   from the stock firmware". Or use `tools/install_trial.py`.

Do not restart the glasses in the first minute after an install. They then start stock.

## The link

If the link drops, the glasses start to advertise again and check that it worked. If it does not
work, they start the radio controller again, and after that they restart. They restart at most twice
until a phone has stayed for a minute, and only when the latch says that io-local starts again.

The glasses keep a record of the last 32 events: starts, lost links, restarts and the like. An event
is a time, a kind and one number. It has no text, names or addresses. The newest 15 are also saved
on the storage chip, not more than once a minute. The next start writes them in the log as `[LAST]`
lines. To read the log, use "Read the glasses' log" in Maintenance. The recovery and the record are
new, and I have no proof yet that they work on the glasses.

## Mirror

The glasses can send a copy of what they show, so that you can watch it on your iPhone or computer and
make a video of it. It is off. You switch it on in Lens for 2, 5 or 15 minutes. Nothing on the glasses
can start it. While it is on, a ring with a dot is in the top right corner.

It ends by itself when the time is up, when you fold the glasses, when the phone is gone, when Lens does
not answer for 16 seconds, under 15 percent battery, and when the glasses get too warm or too cold. It
does not start in the first 75 seconds or during an update.

The picture is one eye, 540 x 220 with 16 levels. Only rows that changed are sent, and all of them every
five seconds. Sound from the microphone always goes first. If the link is slow you get fewer pictures,
not late ones. Lens asks for 5 pictures a second at most. I expect that for the menu and for small
changes, and about 3 a second when a full home page changes all at once. That is an estimate from the
sizes. The log has the real numbers in its `[MIRROR]` lines.

It costs battery, because the radio is busy. I have not measured how much. It has run only in the
simulator so far, not on the glasses.

## Hosted apps

A hosted app is a script in an `.rpk` file. It runs on the phone, inside Lens. The glasses draw what
it sends and give it turns of the crown and presses. No code from an app runs on the glasses.

An app has no network until its manifest names a host and you switch that host on in Lens. Hosts in
China, hosts of RayNeo and TCL, and the large Chinese clouds are always refused. Lens has 10 of the
166 functions of RayNeo's `rapp`, so most apps made for the stock firmware do not run. See
[examples/hosted/README.md](../examples/hosted/README.md).

## The extra memory

The glasses have 64 MB of memory that io-local does not use yet. The setting Extra memory keeps its
clock on, so that apps can use it later. It is on as it comes.

After the first 75 seconds of a start, the glasses look at the registers of the memory once and try
six words. If something is not as expected, the memory is not available until the next start. If this
check hangs, the next start switches the setting off. The clock is let go while the glasses are
folded or at rest, during an update, below 10% battery, and when the batteries are too hot or too
cold. This part is not proven on the glasses.

Lens, Maintenance, has a trial of the memory in five steps. You start each step by hand.

1. Read the values of the clock and the memory. This only reads.
2. Keep the clock of the memory on.
3. Write six words, read them, and put the old words back.
4. Test all of it.
5. Write a pattern, let the clock go for a time, and see if the pattern is still there.

Steps 1 to 4 passed on one pair. Step 5 is not proven. An earlier trial of this memory hung the
glasses, and only the 10-second hold of the crown brought them back. Nothing in io-local depends on
this memory. You do not need the trial.

## Build and audit a candidate

You need the original stock update file for 1.0.8.22 from RayNeo, a zip. It is RayNeo's firmware, so
it is not in this tree and I cannot give it to you. The audit accepts only that one file and checks
its SHA-256. You also need Rust with the target `thumbv8m.main-none-eabihf`, `llvm-objcopy` and
Python 3. The build works offline, so get the crates first.

```bash
rustup target add thumbv8m.main-none-eabihf
(cd io-local/firmware && cargo fetch --locked)
STOCK_ZIP=/path/to/the-stock-update.zip ./io-local/build-candidate.sh
```

The script builds the boot switcher and the firmware for the 1.0.8.22 layout. It packs them behind
the untouched stock image, makes the zip again and audits it. The zip and its audit report are in
`firmware/target/candidate/`. The part for an update through Lens is in
`firmware/target/dual-10822/`. The script never talks to the glasses. Each build has the date and
time in its name, so two builds are not the same byte for byte.

The audit (`tools/make_candidate.py`) fails unless: only `nuttx_ap.bin` and its manifest row differ
from stock; exactly the entry pointer and two call sites changed inside the stock image; the
io-local payload, radio blob and footer check out; and the trial latch is armed. A pass says that
the package is built as intended. It does not say that your glasses accept it or start it.

### Size

The slot for io-local on the glasses is 778,240 bytes. The build on 29 December 2026 is 637,156
bytes. `firmware/Cargo.toml` sets the size: most crates have `opt-level = "z"`, the smallest code.
The GPU crate has `3`. The boot, storage and Bluetooth crates stay at `s`. Do not change the boot
and storage crates to `z`, because part of their code runs from memory while the flash is busy.

A larger slot needs a full install again, because the radio image starts right after it.

## Tests

The tests that draw text need a Noto Sans `.ttf` file. Set `IO_LOCAL_TEST_FONT` to your copy. A
`.ttc` file does not work.

```bash
cd io-local/firmware
export IO_LOCAL_TEST_FONT=/usr/share/fonts/noto/NotoSans-Regular.ttf
cargo test --target x86_64-unknown-linux-gnu -p io-local-ui -p io-local-protocol -p io-local-shell \
  -p io-local-desktop-sim -p io-local-bt -p io-local-app-dashboard -p io-local-app-hub -p io-local-app-sdk \
  -p io-local-app-nav -p io-local-app-reader -p io-local-app-settings -p io-local-sensors -p io-local-hal \
  -p io-local-celt -p io-local-imu -p io-local-app-hosted -p io-local-layout

# Run this one alone. Its features clash with the others in one command.
cargo test --target x86_64-unknown-linux-gnu -p io-local-storage

# The relay's real transport against the real firmware responder (only the radio is replaced):
cargo build --target x86_64-unknown-linux-gnu -p io-local-desktop-sim --bin rnlink_stdio
cd ../.. && python3 -m unittest relay.test.rnlink_firmware_test

# The boot switcher's own machine code from the built candidate, on an emulated Cortex-M (about a minute):
python3 -m venv /tmp/uc && /tmp/uc/bin/pip install unicorn
/tmp/uc/bin/python io-local/tools/test_mux_10822.py
/tmp/uc/bin/python io-local/tools/test_latch_10822.py
```

```bash
# Lens's own glasses link code (Swift, built on the Mac) against the same responder:
./io-local/tools/test_lens_link.sh
```

`test_lens_link.sh` runs the code that Lens uses to sign in, fill the dashboard and act on what the
wearer picks (`ios/Lens/Link/`) against the firmware's link code, shell and apps. It also runs the
sample hosted apps. It uses a scratch relay and a made-up microphone. It does not cover Bluetooth or
the real microphone.

`cargo run --target x86_64-unknown-linux-gnu -p io-local-desktop-sim --bin dashboard_png -- <dir>`
draws the views of the dashboard to PNG files with the simulator's renderer. `--bin menu_png --
<dir>` draws the menu and the settings. `--bin made_png -- <dir> creator/test/golden.json --font
<file.ttf>` draws the nine templates of the dashboard creator.

`test_mux_10822.py` checks every boot decision (pending install, confirmed install, spent latch,
crash marker, missing or damaged payload, latch that does not stick, stuck flash controller) and
both hooks in the stock image. `test_latch_10822.py` checks the routines that erase and spend the
latch. The flash controller in both is a model of how the switcher drives it. The tests show that
the switcher agrees with itself. They do not show that the real chip agrees.

## First install

**Do not let RayNeo's app update the glasses before you install.** io-local is made for RayNeo's version
1.0.8.22. If the app offers a newer version, do not take it. From a newer version the install is only a
trial, and there may be no way back if it goes wrong.

There are three ways. All send the same files to glasses that run stock 1.0.8.22, and in all of them you
type the start of a hash to confirm.

Before you install, make sure of these things:

- The glasses are awake, on the charger, and next to the phone or the desktop that sends the
  package.
- The battery is at 50% or more.
- The RayNeo app is closed on the phone. Keep it installed for recovery.

From the iPhone alone, with no relay address in Lens: open Glasses, Maintenance, "Install from the stock
firmware". Lens asks the glasses what they run, gets io-local from the releases on GitHub and checks its
signature. RayNeo's own file for 1.0.8.22 is not part of a release. Lens says how it gets it, or asks you
to choose your copy, and takes only the original. Then it makes the package on the phone and audits it
as the script above does. Nothing is written before you confirm, and Lens keeps none of these files. I
have not yet seen this way work on real glasses. On glasses with a newer 1.0 version Lens offers it as a
trial, after a warning. It refuses older and unknown versions.

From Lens with a relay: open Glasses, turn on "Connect from this phone", then open Maintenance, "Install
from the stock firmware". "Download and check" writes nothing. The relay must have the candidate that
you built.

From a Linux desktop with Bluetooth: turn off "Connect from this phone" in Lens first.

```bash
PY=python3   # a Python that has bleak
curl -X POST http://127.0.0.1:8460/api/glasses/release   # the relay lets go of the glasses
$PY io-local/tools/install_trial.py                        # checks only, writes nothing
$PY io-local/tools/install_trial.py --install              # writes firmware after you type the hash
```

This needs `relay/local.json`. The checks refuse unless the glasses run stock 1.0.8.22, are idle
with their firmware confirmed, have room, and are at 50% battery or more.

Then the glasses restart into stock and confirm the update. After that they start io-local. Stock
stays installed beside it. Let io-local run for more than a minute before you do anything else.

If the glasses refuse the package, nothing was written.

## Update

When io-local runs, you do not need the first install again. Build a candidate. Then open Glasses,
Maintenance in Lens and press "Update the glasses". The glasses refuse under 20% battery. They check
the whole update before they write it. Then they write it over the old io-local and restart. The
display is dark for up to a minute. Lens connects again by itself. The update does not touch the
stock firmware or the boot switcher.

If the update is not written whole, the glasses start stock. Do the first install again.

## What is proven and what is not

All of this is from one pair of glasses on stock 1.0.8.22.

Seen on the glasses:

- The install, the start beside stock, and the erase of the latch.
- Updates from Lens, many times.
- The dashboard, the app menu, look around and the animations.
- Listening for whole days, and sound kept on the storage chip and sent later.
- Settings and the compass calibration kept through a restart, and the calibration sent back from
  Lens.
- The compass set-up, and true north from the phone.
- Charging on the cable.
- The 10-second hold of the crown after a hang.

Built and tested on a computer, but not proven on the glasses:

- The walking check of the compass, and the walking arrow on a real walk.
- The protections for temperature and voltage.
- The answers to the charging case.
- The recovery of the link and the record of the last events.
- The levels of the crown and the stop at the end of a page. They are new.
- Dashboards made in Lens: the preview, the store in blocks 996 to 999, and every way back to the
  built-in one.
- Hosted apps on the real glasses, and their effect on the battery.
- The setting Extra memory, and step 5 of its trial.
- Deep sleep with the clock stopped, and ship mode.

Not covered at all:

- Another pair of glasses, or another stock version.
- A stock update or a stock reinstall from RayNeo's app with io-local installed.
- The full-boot tests of upstream (`firmware/tools/test_mux_10813.py` and friends). They need a
  Renode model of the chip that upstream keeps out of its repository, so they cannot run here.
