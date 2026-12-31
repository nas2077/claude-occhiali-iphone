//! Wire names and numbers for the dashboard channel (`Business::AppUpdate`, kinds 5 and 7).
//!
//! Kind 5 (phone to glasses) carries one ready-made UTF-8 value: `{"field":"<name>"}` for a plain
//! field, or `{"field":"<name>","index":I,"count":N,"rev":R}` for one row of a list. A list is
//! pushed row by row, first row first; it is complete when row `N-1` arrives, and `count` 0 empties
//! it. Parts of a row are separated by [`SEPARATOR`].
//!
//! Kind 7 (glasses to phone) is one thing the wearer did: `{"action":"<name>","index":I,"rev":R,
//! "arg":A}`. `rev` is the revision of the list the wearer was looking at, so the phone can refuse
//! an action aimed at a list it has since replaced.

use core::fmt::Write;

use heapless::String;

use crate::rnlink::{self, RnLinkError};

pub const KIND_FIELD: u32 = 5;
pub const KIND_ACTION: u32 = 7;

/// Separates the parts of a list row (ASCII unit separator).
pub const SEPARATOR: u8 = 0x1F;

pub const FIELD_NEXT_EVENT: u8 = 1;
pub const FIELD_WEATHER: u8 = 2;
pub const FIELD_NEXT_REMINDER: u8 = 3;
pub const FIELD_AGENTS: u8 = 4;
pub const FIELD_HEARD: u8 = 5;
pub const FIELD_RECENT_TITLE: u8 = 6;
pub const FIELD_RECENT_SUMMARY: u8 = 7;
pub const FIELD_LAST_QUESTION: u8 = 8;
pub const FIELD_LAST_ANSWER: u8 = 9;
pub const FIELD_TODOS: u8 = 10;
/// List row: `title SEP due`.
pub const FIELD_TODO: u8 = 11;
/// List row: `when SEP title SEP summary`.
pub const FIELD_MEETING: u8 = 12;
/// The action items of meeting `index`. Sent after the meeting rows.
pub const FIELD_MEETING_ACTIONS: u8 = 13;
/// List row: `status SEP title`.
pub const FIELD_AGENT: u8 = 14;
/// What agent `index` last said. Sent when the wearer opens that agent.
pub const FIELD_AGENT_REPLY: u8 = 15;
/// Dictated text waiting for the wearer to send or discard.
pub const FIELD_DRAFT: u8 = 16;
/// One line from the phone about what it is doing or what went wrong.
pub const FIELD_STATUS: u8 = 17;
/// `idle`, `listening`, `thinking` or `translating`: what the phone's microphone is doing.
pub const FIELD_VOICE: u8 = 18;
pub const FIELD_TRANSLATION: u8 = 19;
/// The one-press answers offered for an agent, separated by [`SEPARATOR`].
pub const FIELD_QUICK_REPLIES: u8 = 20;
/// What Lens is doing, for the top line: `REC 12m - Standup`, `LISTENING 2h`, or empty.
pub const FIELD_MODE: u8 = 21;
pub const FIELD_TALLY: u8 = 22;
/// The newest thing worth reading (a fresh note, write-up or answer), or empty.
pub const FIELD_HIGHLIGHT: u8 = 23;
/// One line of an agent's terminal output: a list, newest line last.
pub const FIELD_AGENT_OUTPUT: u8 = 24;
/// Driving directions, parts separated by 0x1F: distance to the turn, the instruction, the trip
/// totals, the turn after, the destination, and the manoeuvre (`left`, `right`, `straight`,
/// `uturn`, `arrive`, `roundabout`). Empty when no route is running. On foot only, a seventh
/// part: the bearing of the way to go, whole degrees from true north (0 to 359), which the
/// dashboard sets against the compass's heading to turn its arrow.
pub const FIELD_NAV: u8 = 25;
/// Where the wearer is on the map and which way they face, as eight hex digits `xxyyccss`:
/// x east and y north in 5 m steps from the map's anchor, offset by 128, then the cosine and sine
/// of the compass heading times 127 as signed bytes.
pub const FIELD_NAV_POSE: u8 = 26;
/// The route near the anchor: hex `xxyy` per point, same units as the pose.
pub const FIELD_NAV_ROUTE: u8 = 27;
/// One road near the anchor: a list. Each row is a digit for how big the road is (0 biggest),
/// then hex `xxyy` per point.
pub const FIELD_NAV_ROAD: u8 = 28;
/// The apps whose phone notifications are shown: a list of `identifier␟name`, where the
/// identifier `*` stands for every app not listed. An empty list turns notifications off.
pub const FIELD_NOTIFY_APP: u8 = 29;

/// Today's timed calendar entries, one a line: `start end leave title`, the first three in
/// minutes after midnight, `leave` (when to set off) being `-` when there is no journey.
pub const FIELD_AGENDA: u8 = 30;
/// Rain in the coming hour: the minute after midnight it was forecast at, a space, then twelve
/// digits `0`-`9`, how hard it rains in each five minutes from then. Empty when none is due.
pub const FIELD_RAIN: u8 = 31;
/// Sunset today, in minutes after midnight.
pub const FIELD_SUN: u8 = 32;

/// The town the weather is for.
pub const FIELD_PLACE: u8 = 33;

/// One new line for the Live page, parts separated by [`SEPARATOR`]: a sequence number 0-255
/// that goes up by one a line, the kind (`h` heard, `c` a card, `t` a task, `r` a reminder), the
/// phone's time of day in seconds, and the words. The glasses add it to the lines they keep; one
/// with the sequence number and time of the line before is a repeat and is ignored. Empty forgets
/// every line.
pub const FIELD_LIVE: u8 = 34;

/// The minute after midnight, on the phone's clock, until which the phone keeps and sends nothing
/// it hears. Empty when it is not paused. The glasses count down to it by their own clock.
pub const FIELD_PAUSE: u8 = 35;
/// What agent `index` is waiting on the wearer for, parts separated by [`SEPARATOR`]: a number
/// 0-63 the phone gives it, which comes back with the answer; the answers that can be given, of
/// `yes`, `continue`, `no` and `stop`, with commas between; and the command or question itself,
/// at most [`NEEDS_BYTES`] bytes. Empty when the agent is waiting on nothing.
pub const FIELD_AGENT_NEEDS: u8 = 36;
pub const NEEDS_BYTES: usize = 240;
/// The timers running on the phone, at most three and at most [`TIMERS_BYTES`] bytes: the phone's
/// time of day in seconds as it sends this, then for each timer a [`SEPARATOR`], the time of day
/// in seconds at which it ends, a space, and what it is for ("pasta", or "10 min" when it was
/// given no name). `52203␟52803 pasta␟53100 5 min`. Both times are the phone's, so the glasses
/// need not agree with it about the time: they take the difference as what is left of each timer
/// and count that down by their own clock. An end at or before the time sent is a day later; the
/// phone leaves out a timer that is over. Empty when none is running.
pub const FIELD_TIMERS: u8 = 37;
pub const TIMERS_BYTES: usize = 48;
pub const MAX_TIMERS: usize = 3;

/// Chi risponde quando si chiede qualcosa: `chatgpt`, o altro per Claude. Decide quale logo si disegna.
pub const FIELD_IA: u8 = 38;

/// I posti fra cui scegliere sul navigatore, divisi dal separatore. Il primo pezzo è quello che si è cercato: vuoto finché
/// sono quelli di sempre (casa, i preferiti, gli ultimi). «casa␟Casa␟Lavoro», «farmacia␟Farmacia Centrale, 120 m».
pub const FIELD_NAV_PLACES: u8 = 39;
/// Con che cosa ci si muove: `bici`, `piedi`, `auto`.
pub const FIELD_NAV_MEZZO: u8 = 40;
/// I testi del teleprompter che ci sono sul telefono, i titoli divisi dal separatore, l'ultimo usato per primo.
pub const FIELD_TESTI: u8 = 41;

const NAMES: [(&str, u8); 41] = [
    ("nextEvent", FIELD_NEXT_EVENT),
    ("weather", FIELD_WEATHER),
    ("nextReminder", FIELD_NEXT_REMINDER),
    ("agents", FIELD_AGENTS),
    ("heard", FIELD_HEARD),
    ("recentTitle", FIELD_RECENT_TITLE),
    ("recentSummary", FIELD_RECENT_SUMMARY),
    ("lastQuestion", FIELD_LAST_QUESTION),
    ("lastAnswer", FIELD_LAST_ANSWER),
    ("todos", FIELD_TODOS),
    ("todo", FIELD_TODO),
    ("meeting", FIELD_MEETING),
    ("meetingActions", FIELD_MEETING_ACTIONS),
    ("agent", FIELD_AGENT),
    ("agentReply", FIELD_AGENT_REPLY),
    ("draft", FIELD_DRAFT),
    ("status", FIELD_STATUS),
    ("voice", FIELD_VOICE),
    ("translation", FIELD_TRANSLATION),
    ("quickReplies", FIELD_QUICK_REPLIES),
    ("mode", FIELD_MODE),
    ("tally", FIELD_TALLY),
    ("highlight", FIELD_HIGHLIGHT),
    ("agentOutput", FIELD_AGENT_OUTPUT),
    ("nav", FIELD_NAV),
    ("navPose", FIELD_NAV_POSE),
    ("navRoute", FIELD_NAV_ROUTE),
    ("navRoad", FIELD_NAV_ROAD),
    ("notifyApp", FIELD_NOTIFY_APP),
    ("agenda", FIELD_AGENDA),
    ("rain", FIELD_RAIN),
    ("sun", FIELD_SUN),
    ("place", FIELD_PLACE),
    ("live", FIELD_LIVE),
    ("pause", FIELD_PAUSE),
    ("agentNeeds", FIELD_AGENT_NEEDS),
    ("timers", FIELD_TIMERS),
    ("ia", FIELD_IA),
    ("navPlaces", FIELD_NAV_PLACES),
    ("navMezzo", FIELD_NAV_MEZZO),
    ("texts", FIELD_TESTI),
];

pub fn field_id(name: &str) -> Option<u8> {
    NAMES.iter().find(|(known, _)| *known == name).map(|(_, id)| *id)
}

pub fn field_name(id: u8) -> Option<&'static str> {
    NAMES.iter().find(|(_, known)| *known == id).map(|(name, _)| *name)
}

/// Fields that are addressed by `index` and so must carry one.
pub const fn is_indexed(field: u8) -> bool {
    matches!(
        field,
        FIELD_TODO | FIELD_MEETING | FIELD_MEETING_ACTIONS | FIELD_AGENT | FIELD_AGENT_REPLY | FIELD_AGENT_OUTPUT | FIELD_NAV_ROAD | FIELD_NOTIFY_APP | FIELD_AGENT_NEEDS
    )
}

/// The payload of a kind 7 frame, ready for `Business::AppUpdate`.
pub fn encode_action(
    action: &str,
    index: u8,
    rev: u8,
    arg: u8,
    out: &mut [u8],
) -> Result<usize, RnLinkError> {
    let mut json = String::<96>::new();
    write!(
        json,
        "{{\"action\":\"{}\",\"index\":{},\"rev\":{},\"arg\":{}}}",
        action, index, rev, arg
    )
    .map_err(|_| RnLinkError::BufferTooSmall)?;
    rnlink::encode_envelope(KIND_ACTION, json.as_bytes(), &[], out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_field_has_one_name_and_one_number() {
        for (name, id) in NAMES {
            assert_eq!(field_id(name), Some(id));
            assert_eq!(field_name(id), Some(name));
        }
        assert_eq!(field_id("nope"), None);
    }

    #[test]
    fn an_action_is_a_kind_7_envelope_with_no_data() {
        let mut out = [0u8; 128];
        let len = encode_action("todoDone", 3, 200, 0, &mut out).unwrap();
        let envelope = rnlink::decode_envelope(&out[..len]).unwrap();
        assert_eq!(envelope.kind, KIND_ACTION);
        assert_eq!(
            envelope.meta_json,
            br#"{"action":"todoDone","index":3,"rev":200,"arg":0}"#
        );
        assert!(envelope.binary.is_empty());
    }

    #[test]
    fn the_longest_action_fits_the_firmware_send_buffer() {
        let mut out = [0u8; 128];
        assert!(encode_action("stopListening", 255, 255, 255, &mut out).unwrap() <= 96);
    }
}
