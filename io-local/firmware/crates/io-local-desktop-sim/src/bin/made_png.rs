//! Draw made dashboards with the firmware's own code and the simulator's renderer, on the
//! creator's sample days, to compare with the creator's preview.
//!
//!     cargo run --target x86_64-unknown-linux-gnu -p io-local-desktop-sim --bin made_png -- \
//!         <out-dir> <golden.json> --font <file.ttf>
//!
//! For each layout, page and day: `<layout>-<page>-<day>.png`, and beside it `.l8`, the 540 x
//! 220 brightnesses in the 16 levels of the display.

use io_local_app_dashboard as dashboard;
use io_local_desktop_sim::IoLocalAppSet;
use io_local_desktop_sim::png_out::{WAVEGUIDE_H, WAVEGUIDE_W, write_waveguide_png};
use io_local_desktop_sim::scenes::render_mono;
use io_local_desktop_sim::soft_backend::SoftBackend;
use io_local_shell::IoLocalShell;

fn rows(field: u8, rows: &[&str]) {
    for (index, row) in rows.iter().enumerate() {
        dashboard::update(field, index as u8, rows.len() as u8, 1, row.as_bytes());
    }
}

/// The creator's "Quiet morning", "Meeting in 6 minutes", "Long titles" and "Walking a route".
fn day(name: &str) -> (IoLocalShell, IoLocalAppSet) {
    use dashboard::*;
    reset();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    let sys = shell.system_mut();
    sys.ble_connected = true;
    (sys.month, sys.day, sys.weekday) = (10, 14, 2);
    sys.phone_battery_pct = 73;
    let now: u16 = match name {
        "busy" => 11 * 60 + 24,
        "long" => 12 * 60 + 48,
        _ => 9 * 60 + 41,
    };
    (sys.hour, sys.minute) = ((now / 60) as u8, (now % 60) as u8);
    let battery = match name {
        "busy" => 61,
        "long" => 100,
        "walk" => 72,
        _ => 84,
    };
    (sys.battery_left_pct, sys.battery_right_pct) = (battery, battery);
    sys.look_around = false;
    update_feed(FIELD_MODE, b"LISTENING");
    update_feed(FIELD_SUN, b"1111");
    update_feed(FIELD_PLACE, b"Springfield");
    let song = |state, title, artist, album| {
        now_playing(&io_local_bt::ams::NowPlaying::from_reports(&[(0, 0, "Tunes"), (0, 1, state), (2, 0, artist), (2, 1, album), (2, 2, title)], &[2, 3, 4, 5, 6], 0));
    };
    match name {
        "walk" => {}
        "long" => song("1,1.0,0", "An Evening Walk Along the Old Harbour Wall (Live at the Town Hall, 1998)", "Marguerite Oakenfield and the Thornbury Players of the North", "The Complete Town Hall Recordings, Second Part of Three"),
        _ => song(if name == "busy" { "0,0,0" } else { "1,1.0,0" }, "Slow Tide", "Juno Marsh", "Harbour Lights"),
    }
    update_feed(FIELD_AGENTS, b"2 at work, 1 done");
    update_feed(FIELD_AGENDA, b"690 750 - Design review\n840 900 - Supplier call\n990 1020 - Walk-through");
    let todos = ["Send the revised drawing\x1f", "Book the van for Friday\x1f", "Order sample tiles\x1f", "Reply about access\x1f", "Renew the parking permit\x1f"];
    let agents = ["working\x1fAtlas: refactor the parser", "working\x1fBirch: write the docs", "done\x1fCedar: tidy the imports"];
    // Oldest first: how long ago, and what.
    let mut notes: Vec<(u16, &str, &str, &str)> = Vec::new();
    let usual = [
        (250, "", "Parcel at the door", "Left with the neighbour at number 12."),
        (95, "Chat", "Juno Marsh", "The drawing looks right to me now."),
        (33, "Messages", "Family", "Who has the spare key?"),
        (14, "Mail", "Hollis Tile Works", "Your samples are ready to pick up from Thursday."),
        (2, "Messages", "Robin Vale", "I am at the north door, can you let me in? The bell does not work today."),
    ];
    let mut unread = 0;
    match name {
        "busy" => {
            update_feed(FIELD_WEATHER, "55\u{b0}F Rain".as_bytes());
            update_feed(FIELD_RAIN, b"684 001355420000");
            update_feed(FIELD_NEXT_REMINDER, "Next: Call the dentist \u{b7} Tue, 11:04 AM".as_bytes());
            rows(FIELD_TODO, &todos);
            rows(FIELD_AGENT, &["blocked\x1fBuild: release 14", agents[0], agents[1], agents[2]]);
            update(FIELD_AGENT_NEEDS, 0, 4, 1, b"1\x1fYes,No\x1fRun the tests again?");
            update_feed(FIELD_TIMERS, b"41040\x1f41340 Tea");
            update_feed(FIELD_HIGHLIGHT, b"The supplier moved the call to 2:15 once before.");
            notes.extend(usual);
            unread = 3;
        }
        "long" => {
            (sys.month, sys.day, sys.weekday) = (9, 30, 3);
            update_feed(FIELD_WEATHER, "102\u{b0}F Heavy rain".as_bytes());
            update_feed(FIELD_RAIN, b"768 999999999999");
            update_feed(FIELD_NEXT_REMINDER, "Next: Pick up the prescription before the pharmacy closes \u{b7} Wed, 12:28 PM".as_bytes());
            update_feed(FIELD_AGENDA, b"810 885 - Quarterly planning with the whole extension team\n900 960 - Structural engineer about the rear wall and the lintel\n1350 1380 - Late call with the overseas office about samples");
            let mut all = vec!["Compare the three quotes for the kitchen window frames\x1foverdue 2h", "Write to the council about the parking permit renewal\x1ftmrw"];
            all.extend(todos);
            rows(FIELD_TODO, &all);
            rows(FIELD_AGENT, &["blocked\x1fRelease build: wait for the approval of the stor", agents[0], agents[1], agents[2]]);
            update(FIELD_AGENT_NEEDS, 0, 4, 1, b"1\x1fYes,No\x1fRun the database migration on staging and then restart the service?");
            update_feed(FIELD_TIMERS, b"46080\x1f55980 Slow roast");
            update_feed(FIELD_HIGHLIGHT, b"The council says the permit is renewed each March and that the form needs a proof of address no older than three months.");
            notes.push((700 + 7 * 60, "Chat", "Pip Larkin", "Thanks!"));
            notes.extend(usual.iter().enumerate().map(|(at, note)| (note.0 + (6 - at as u16) * 60, note.1, note.2, note.3)));
            notes.push((47 + 60, "Mail", "Building and Planning Department", "Regarding your application, two more drawings are needed."));
            notes.push((1, "Neighbourhood", "Marguerite Oakenfield-Thornbury", "The street is closed from Monday to Friday next week for the new water main, so please move all cars to the car park behind the hall."));
            unread = 8;
        }
        "walk" => {
            update_feed(FIELD_WEATHER, "61\u{b0}F Sunny".as_bytes());
            rows(FIELD_TODO, &todos[..2]);
            update_feed(FIELD_AGENTS, b"");
            update_feed(FIELD_NAV, b"350 ft\x1fLeft onto Old Market St\x1f0.4 mi, 8 min, there at 9:49\x1f\x1f\x1fleft");
        }
        _ => {
            update_feed(FIELD_WEATHER, "54\u{b0}F Partly Cloudy".as_bytes());
            update_feed(FIELD_NEXT_REMINDER, "Next: Call the dentist \u{b7} Tue, 1:00 PM".as_bytes());
            rows(FIELD_TODO, &todos[..3]);
            rows(FIELD_AGENT, &agents);
            update_feed(FIELD_HIGHLIGHT, b"Thursday 10:00 is free for both of you.");
        }
    }
    let seen = notes.len().saturating_sub(unread);
    for (at, (ago, app, from, body)) in notes.iter().enumerate() {
        if at == seen {
            read_notices();
        }
        notified(app, from, body, (now + 1440 - ago) % 1440);
    }
    shell.set_home(io_local_app_sdk::AppId::Dashboard, &mut apps);
    (shell, apps)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (out, golden) = (std::path::PathBuf::from(&args[1]), std::fs::read_to_string(&args[2]).unwrap());
    let font = args.iter().position(|arg| arg == "--font").map(|at| args[at + 1].clone());
    let mut backend = SoftBackend::with_font_path(font.as_ref().map(std::path::Path::new)).expect("a TrueType font");
    std::fs::create_dir_all(&out).unwrap();
    let mut name = String::new();
    for line in golden.lines() {
        if line.starts_with(" \"") {
            name = line.split('"').nth(1).unwrap().into();
        }
        if !line.contains("\"hex\"") {
            continue;
        }
        let hex = line.split('"').nth(3).unwrap();
        let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap()).collect();
        for day_name in ["morning", "busy", "long", "walk"] {
            for (page, page_name) in ["home", "left", "right"].iter().enumerate() {
                if !(0..bytes[4] as usize).any(|at| bytes[32 + 4 * at] == page as u8) {
                    continue;
                }
                let (mut shell, mut apps) = day(day_name);
                dashboard::made::preview(Some(&bytes), page as u8).expect("a good layout");
                for _ in 0..90 {
                    shell.tick(1.0 / 60.0, &mut apps);
                }
                render_mono(&mut shell, &mut apps, &mut backend);
                // The display rounds to its 16 levels.
                let levels: Vec<u8> = backend.pixels().iter().map(|&light| ((light as u16 + 8) / 17 * 17) as u8).collect();
                let file = out.join(format!("{name}-{page_name}-{day_name}"));
                write_waveguide_png(&file.with_extension("png"), &levels, WAVEGUIDE_W, WAVEGUIDE_H, 2).unwrap();
                std::fs::write(file.with_extension("l8"), &levels).unwrap();
            }
        }
        dashboard::made::preview(None, 0).unwrap();
    }
}
