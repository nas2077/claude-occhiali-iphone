//! Zero-allocation Chinese navigation text & maneuver formatters for `io-local-app-nav`.

use core::fmt::Write;

use heapless::String;
use io_local_app_sdk::SystemSnapshot;
use io_local_icons::Icon;
use io_local_protocol::nav::{Maneuver, NavSummary};

/// Map a protocol [`Maneuver`] to its crisp normalized vector [`Icon`].
#[inline]
pub const fn maneuver_icon(maneuver: Maneuver) -> Icon {
    match maneuver {
        Maneuver::Straight => Icon::NavStraight,
        Maneuver::TurnRight => Icon::NavTurnRight,
        Maneuver::TurnLeft => Icon::NavTurnLeft,
        Maneuver::SlightRight => Icon::NavSlightRight,
        Maneuver::SlightLeft => Icon::NavSlightLeft,
        Maneuver::Uturn => Icon::NavUturn,
        Maneuver::Roundabout => Icon::NavCompass,
        Maneuver::Arrive => Icon::NavArrive,
    }
}

/// Concise Chinese maneuver action label (e.g. `"右转"`).
#[inline]
pub const fn maneuver_action_zh(maneuver: Maneuver) -> &'static str {
    match maneuver {
        Maneuver::Straight => "Straight",
        Maneuver::TurnRight => "Turn right",
        Maneuver::TurnLeft => "Turn left",
        Maneuver::SlightRight => "Slight right",
        Maneuver::SlightLeft => "Slight left",
        Maneuver::Uturn => "U-turn",
        Maneuver::Roundabout => "Roundabout",
        Maneuver::Arrive => "Arrive",
    }
}

/// Verb phrase paired with a road name in the focal turn header (e.g. `"右转进入"`).
#[inline]
pub const fn maneuver_enter_zh(maneuver: Maneuver) -> &'static str {
    match maneuver {
        Maneuver::Straight => "Continue straight",
        Maneuver::TurnRight => "Turn right onto",
        Maneuver::TurnLeft => "Turn left onto",
        Maneuver::SlightRight => "Slight right onto",
        Maneuver::SlightLeft => "Slight left onto",
        Maneuver::Uturn => "U-turn onto",
        Maneuver::Roundabout => "Enter roundabout",
        Maneuver::Arrive => "Arriving",
    }
}

/// Safely append `src` into fixed-capacity `dst`, truncating cleanly at UTF-8 char boundaries.
pub fn push_str_trunc<const N: usize>(dst: &mut String<N>, src: &str) {
    let cap = dst.capacity();
    for ch in src.chars() {
        if dst.len() + ch.len_utf8() > cap {
            break;
        }
        let _ = dst.push(ch);
    }
}

/// Format a distance in meters using full Chinese units (`"200米"`, `"1.4公里"`, `"2公里"`).
pub fn format_dist_zh(dist_m: u32) -> String<24> {
    let mut out = String::new();
    if dist_m < 1000 {
        let _ = write!(out, "{dist_m} m");
    } else {
        let km_x10 = dist_m.saturating_add(50) / 100;
        let whole = km_x10 / 10;
        let frac = km_x10 % 10;
        if frac == 0 {
            let _ = write!(out, "{whole} km");
        } else {
            let _ = write!(out, "{whole}.{frac} km");
        }
    }
    out
}

/// Format a compact distance for Lite single-line HUD (`"320m"`, `"1.4km"`).
pub fn format_dist_short(dist_m: u32) -> String<16> {
    let mut out = String::new();
    if dist_m < 1000 {
        let _ = write!(out, "{dist_m}m");
    } else {
        let km_x10 = dist_m.saturating_add(50) / 100;
        let whole = km_x10 / 10;
        let frac = km_x10 % 10;
        if frac == 0 {
            let _ = write!(out, "{whole}km");
        } else {
            let _ = write!(out, "{whole}.{frac}km");
        }
    }
    out
}

/// Format the focal turn road instruction (e.g. `"右转进入 复兴中路"`).
pub fn format_instruction(summary: &NavSummary) -> String<64> {
    let mut out = String::new();
    let road = summary.road_name.as_str().trim();
    match summary.maneuver {
        Maneuver::Straight => {
            if road.is_empty() {
                push_str_trunc(&mut out, "Continue straight");
            } else {
                push_str_trunc(&mut out, "Continue on ");
                push_str_trunc(&mut out, road);
            }
        }
        Maneuver::Arrive => {
            push_str_trunc(&mut out, "Arriving");
            if !road.is_empty() {
                push_str_trunc(&mut out, " at ");
                push_str_trunc(&mut out, road);
            }
        }
        other => {
            push_str_trunc(&mut out, maneuver_enter_zh(other));
            if !road.is_empty() {
                push_str_trunc(&mut out, " ");
                push_str_trunc(&mut out, road);
            }
        }
    }
    out
}

/// Compute a short arrival text from `summary.eta_text` or fallback clock arithmetic (`"18:50 到达"`).
pub fn format_eta_clock(summary: &NavSummary, sys: &SystemSnapshot) -> String<32> {
    let mut out = String::new();
    let raw = summary.eta_text.as_str().trim();
    if !raw.is_empty() {
        push_str_trunc(&mut out, raw);
        return out;
    }
    let total_min = (sys.hour as u32) * 60 + (sys.minute as u32) + (summary.remaining_min as u32);
    let arr_h = (total_min / 60) % 24;
    let arr_m = total_min % 60;
    let _ = write!(out, "ETA {arr_h:02}:{arr_m:02}");
    out
}

/// Format the 3D mode bottom ETA bar (e.g. `"18:50 到达 · 1.4公里 · 3分钟"`).
pub fn format_eta_line(summary: &NavSummary, sys: &SystemSnapshot) -> String<64> {
    let mut out = String::new();
    let eta = format_eta_clock(summary, sys);
    let rem_dist = format_dist_zh(summary.remaining_m);

    push_str_trunc(&mut out, eta.as_str());
    push_str_trunc(&mut out, " - ");
    push_str_trunc(&mut out, rem_dist.as_str());

    // Avoid duplicating "分钟" when Companion eta_text already carries it (e.g. "约 14 分钟到达").
    if summary.remaining_min > 0
        && !has_bytes(eta.as_str(), "分钟")
        && !has_bytes(eta.as_str(), "min")
    {
        let mut min_buf: String<16> = String::new();
        let _ = write!(min_buf, " - {} min", summary.remaining_min);
        push_str_trunc(&mut out, min_buf.as_str());
    }
    out
}

/// Format the Light-Disturbance (`Lite`) minimal single-line status:
/// e.g. `"↑ 沿复兴中路 · 320m 后右转 · 18:50 到达"`.
pub fn format_lite_line(summary: &NavSummary, sys: &SystemSnapshot) -> String<96> {
    let mut out = String::new();
    let road = summary.road_name.as_str().trim();
    let dist = format_dist_short(summary.dist_to_turn_m);
    let eta = format_eta_clock(summary, sys);

    match summary.maneuver {
        Maneuver::Arrive => {
            push_str_trunc(&mut out, "Arriving");
            if !road.is_empty() {
                push_str_trunc(&mut out, " at ");
                push_str_trunc(&mut out, road);
            }
            push_str_trunc(&mut out, " - ");
            push_str_trunc(&mut out, dist.as_str());
        }
        Maneuver::Straight => {
            if !road.is_empty() {
                push_str_trunc(&mut out, "On ");
                push_str_trunc(&mut out, road);
                push_str_trunc(&mut out, " - ");
            }
            push_str_trunc(&mut out, "Straight ");
            push_str_trunc(&mut out, dist.as_str());
        }
        other => {
            if !road.is_empty() {
                push_str_trunc(&mut out, "On ");
                push_str_trunc(&mut out, road);
                push_str_trunc(&mut out, " - ");
            }
            push_str_trunc(&mut out, maneuver_action_zh(other));
            push_str_trunc(&mut out, " in ");
            push_str_trunc(&mut out, dist.as_str());
        }
    }

    if !eta.is_empty() {
        push_str_trunc(&mut out, " - ");
        push_str_trunc(&mut out, eta.as_str());
    }
    out
}

/// Compute the conservative worst-case glasses battery percentage (`0..=100`) from both temples.
#[inline]
pub fn glasses_battery_pct(sys: &SystemSnapshot) -> u8 {
    let raw = match (sys.battery_left_pct, sys.battery_right_pct) {
        (0, r) => r,
        (l, 0) => l,
        (l, r) => l.min(r),
    };
    raw.min(100)
}

/// Format the quiet top-left corner clock whisper (`"18:47 周日 20日"`).
pub fn format_corner_clock(sys: &SystemSnapshot) -> String<24> {
    let mut out = String::new();
    let wd = sys.weekday_zh();
    match (!wd.is_empty(), sys.day > 0) {
        (true, true) => {
            let _ = write!(out, "{:02}:{:02} {} {}", sys.hour, sys.minute, wd, sys.day);
        }
        (false, true) => {
            let _ = write!(out, "{:02}:{:02} {:02}/{:02}", sys.hour, sys.minute, sys.month, sys.day);
        }
        (true, false) => {
            let _ = write!(out, "{:02}:{:02} {}", sys.hour, sys.minute, wd);
        }
        (false, false) => {
            let _ = write!(out, "{:02}:{:02}", sys.hour, sys.minute);
        }
    }
    out
}

/// Format the quiet top-right corner battery percentage (`"80%"`).
pub fn format_battery_pct(pct: u8) -> String<8> {
    let mut out = String::new();
    let _ = write!(out, "{}%", pct.min(100));
    out
}

/// Format a compact background status hint for `ShellCmd::SetLiveNavHint` on Glance/Hub.
pub fn format_live_nav_hint(summary: &NavSummary) -> String<64> {
    let mut out = String::new();
    let action = maneuver_action_zh(summary.maneuver);
    let dist = format_dist_short(summary.dist_to_turn_m);
    let road = summary.road_name.as_str().trim();

    push_str_trunc(&mut out, action);
    if summary.maneuver != Maneuver::Arrive || summary.dist_to_turn_m > 0 {
        push_str_trunc(&mut out, " ");
        push_str_trunc(&mut out, dist.as_str());
    }
    if !road.is_empty() {
        push_str_trunc(&mut out, " - ");
        push_str_trunc(&mut out, road);
    }
    out
}

/// Whether `part` is in `text`: `str::contains` for a part that is not empty, by bytes, so
/// the image does not carry core's string searcher (2 KB) for two short words.
fn has_bytes(text: &str, part: &str) -> bool {
    text.as_bytes().windows(part.len()).any(|at| at == part.as_bytes())
}
