//! The phone's short words for days, hours and the sky, as the wearer reads them.
//!
//! What goes over the air stays as it is: the glasses tell what is late, and which sky to draw,
//! from those words. Only what is put on the display is Italian.

use core::fmt::Write;
use heapless::String;

use crate::focus::{minute_of, starts_with};
use crate::home;

/// "Fri" and "tmrw" in Italian; anything else is `None`.
fn day(word: &str) -> Option<&'static str> {
    Some(match word {
        "today" => "oggi",
        "tonight" => "stasera",
        "tmrw" | "tomorrow" => "domani",
        "Mon" => "lun",
        "Tue" => "mar",
        "Wed" => "mer",
        "Thu" => "gio",
        "Fri" => "ven",
        "Sat" => "sab",
        "Sun" => "dom",
        "Jan" => "gen",
        "Feb" => "feb",
        "Mar" => "mar",
        "Apr" => "apr",
        "May" => "mag",
        "Jun" => "giu",
        "Jul" => "lug",
        "Aug" => "ago",
        "Sep" => "set",
        "Oct" => "ott",
        "Nov" => "nov",
        "Dec" => "dic",
        "overdue" => "ritardo",
        _ => return None,
    })
}

/// When something is due: "tmrw", "Fri 9:00 AM", "overdue 2h", "3:00 PM" as
/// "domani", "ven 9:00", "ritardo 2h", "15:00".
pub(crate) fn due<const N: usize>(text: &str, out: &mut String<N>) {
    let mut words = text.split(' ').filter(|word| !word.is_empty()).peekable();
    let mut first = true;
    while let Some(word) = words.next() {
        if !first && out.push(' ').is_err() {
            return;
        }
        first = false;
        let (bare, comma) = word.strip_suffix(',').map_or((word, false), |bare| (bare, true));
        if let Some(half) = words.peek().copied().filter(|next| matches!(next.trim_end_matches(','), "AM" | "PM")) {
            let mut clock = String::<16>::new();
            let _ = write!(clock, "{} {}", bare, half.trim_end_matches(','));
            if let Some(minute) = minute_of(&clock) {
                let _ = words.next();
                home::clock_words(minute, false, out);
                continue;
            }
        }
        match day(bare) {
            Some(italian) => {
                let _ = out.push_str(italian);
            }
            None => home::plain(bare, out),
        }
        if comma {
            let _ = out.push(',');
        }
    }
}

/// "Next: Dentist · Wed 9:00 AM" come "Dentist, mer 9:00".
pub(crate) fn prossimo<const N: usize>(line: &str, out: &mut String<N>) {
    let line = line.strip_prefix("Next: ").unwrap_or(line);
    let (cosa, quando) = home::cut_once(line, " \u{b7} ").unwrap_or((line, ""));
    home::plain(cosa, out);
    if !quando.is_empty() && out.push_str(", ").is_ok() {
        due(quando, out);
    }
}

/// The sky in Italian, from the words of the phone's weather service. A word it does not know
/// is shown as it came.
pub(crate) fn sky(words: &str) -> &str {
    const SKIES: [(&str, &str); 24] = [
        ("mostly clear", "quasi sereno"),
        ("mostly sunny", "quasi sereno"),
        ("partly", "poco nuvoloso"),
        ("mostly cloudy", "nuvoloso"),
        ("thunder", "temporali"),
        ("storm", "temporali"),
        ("hurricane", "uragano"),
        ("heavy rain", "pioggia forte"),
        ("freezing", "pioggia gelata"),
        ("drizzle", "pioviggine"),
        ("rain", "pioggia"),
        ("shower", "rovesci"),
        ("blizzard", "bufera"),
        ("sleet", "nevischio"),
        ("snow", "neve"),
        ("flurr", "neve"),
        ("hail", "grandine"),
        ("fog", "nebbia"),
        ("haze", "foschia"),
        ("mist", "foschia"),
        ("wind", "vento"),
        ("breezy", "vento"),
        ("cloud", "nuvoloso"),
        ("overcast", "coperto"),
    ];
    let has = |part: &str| words.as_bytes().windows(part.len()).any(|at| at.eq_ignore_ascii_case(part.as_bytes()));
    if let Some((_, italian)) = SKIES.iter().find(|(english, _)| has(english)) {
        return italian;
    }
    if starts_with(words, "clear") || starts_with(words, "sunny") || starts_with(words, "fair") {
        return "sereno";
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String<48> {
        let mut out = String::new();
        due(text, &mut out);
        out
    }

    #[test]
    fn when_something_is_due_reads_in_italian() {
        for (phone, glasses) in [
            ("today", "oggi"),
            ("tmrw", "domani"),
            ("Fri 9:00 AM", "ven 9:00"),
            ("Tue, 1:00 PM", "mar, 13:00"),
            ("3:00 PM", "15:00"),
            ("12:30 AM", "0:30"),
            ("overdue 2h", "ritardo 2h"),
            ("Jan 4", "gen 4"),
            ("", ""),
            ("perché no", "perché no"),
        ] {
            assert_eq!(said(phone).as_str(), glasses, "{phone}");
        }
    }

    #[test]
    fn the_sky_reads_in_italian_and_an_unknown_one_stays() {
        for (phone, glasses) in [
            ("Clear", "sereno"),
            ("Mostly Clear", "quasi sereno"),
            ("Partly Cloudy", "poco nuvoloso"),
            ("Mostly Cloudy", "nuvoloso"),
            ("Heavy Rain", "pioggia forte"),
            ("Thunderstorms", "temporali"),
            ("Sereno", "Sereno"),
        ] {
            assert_eq!(sky(phone), glasses);
        }
    }
}
