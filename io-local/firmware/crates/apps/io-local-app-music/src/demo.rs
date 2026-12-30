//! Built-in demo Chinese tracks with realistic per-character syllable timings.
//!
//! Ensures the QQ Music waveguide experience looks expressive immediately on the
//! PC desktop simulator and on standalone glasses before live phone Companion data arrives.

use heapless::{String, Vec};
use io_local_protocol::music::{LyricSyllable, MusicLyricLine};

use crate::MAX_LYRIC_LINES;

/// Number of built-in demo Chinese tracks shipped with `io-local-app-music`.
pub const DEMO_TRACK_COUNT: usize = 2;

/// Static timing of a single demo lyric word `(offset_ms, dur_ms)` (one entry per word).
type SylSpec = (u16, u16);

struct DemoLineSpec {
    start_ms: u32,
    dur_ms: u16,
    text: &'static str,
    syllables: &'static [SylSpec],
}

/// Lightweight scalar metadata returned when populating a built-in demo track in-place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DemoTrackTiming {
    pub duration_ms: u32,
    pub initial_pos_ms: u32,
}

const TRACK_QINGTIAN_LINES: &[DemoLineSpec] = &[
    DemoLineSpec {
        start_ms: 28_500,
        dur_ms: 2_600,
        text: "Morning light on the window",
        syllables: &[
            (0, 660),
            (660, 260),
            (920, 340),
            (1260, 420),
            (1680, 760),
        ],
    },
    DemoLineSpec {
        start_ms: 31_600,
        dur_ms: 3_100,
        text: "Coffee steam and a quiet street",
        syllables: &[
            (0, 580),
            (580, 640),
            (1220, 360),
            (1580, 300),
            (1880, 460),
            (2340, 660),
        ],
    },
    DemoLineSpec {
        start_ms: 35_200,
        dur_ms: 2_600,
        text: "Shoes by the open door",
        syllables: &[
            (0, 680),
            (680, 260),
            (940, 360),
            (1300, 420),
            (1720, 760),
        ],
    },
    DemoLineSpec {
        start_ms: 38_300,
        dur_ms: 3_200,
        text: "I walk out where the sky is wide",
        syllables: &[
            (0, 580),
            (580, 300),
            (880, 260),
            (1140, 300),
            (1440, 380),
            (1820, 300),
            (2120, 420),
            (2540, 620),
        ],
    },
    DemoLineSpec {
        start_ms: 42_100,
        dur_ms: 3_600,
        text: "Every corner hums a tune",
        syllables: &[
            (0, 640),
            (640, 740),
            (1380, 640),
            (2020, 440),
            (2460, 920),
        ],
    },
    DemoLineSpec {
        start_ms: 46_200,
        dur_ms: 3_200,
        text: "Clouds drift slow and high",
        syllables: &[
            (0, 760),
            (760, 300),
            (1060, 400),
            (1460, 480),
            (1940, 980),
        ],
    },
    DemoLineSpec {
        start_ms: 50_100,
        dur_ms: 3_300,
        text: "The day is ours to keep",
        syllables: &[
            (0, 400),
            (400, 380),
            (780, 300),
            (1080, 420),
            (1500, 500),
            (2000, 980),
        ],
    },
    DemoLineSpec {
        start_ms: 54_300,
        dur_ms: 4_200,
        text: "So take my hand and we will go",
        syllables: &[
            (0, 660),
            (660, 680),
            (1340, 600),
            (1940, 320),
            (2260, 360),
            (2620, 320),
            (2940, 420),
            (3360, 780),
        ],
    },
];

const TRACK_FUJI_LINES: &[DemoLineSpec] = &[
    DemoLineSpec {
        start_ms: 19_200,
        dur_ms: 3_500,
        text: "Rain taps on the last tram",
        syllables: &[
            (0, 740),
            (740, 420),
            (1160, 360),
            (1520, 380),
            (1900, 520),
            (2420, 960),
        ],
    },
    DemoLineSpec {
        start_ms: 23_200,
        dur_ms: 3_300,
        text: "Neon blurs in the glass",
        syllables: &[
            (0, 820),
            (820, 320),
            (1140, 460),
            (1600, 540),
            (2140, 1040),
        ],
    },
    DemoLineSpec {
        start_ms: 27_200,
        dur_ms: 3_900,
        text: "You saved a seat and half a smile",
        syllables: &[
            (0, 600),
            (600, 640),
            (1240, 620),
            (1860, 340),
            (2200, 320),
            (2520, 340),
            (2860, 420),
            (3280, 580),
        ],
    },
    DemoLineSpec {
        start_ms: 31_600,
        dur_ms: 3_600,
        text: "The city hums below us",
        syllables: &[
            (0, 760),
            (760, 760),
            (1520, 400),
            (1920, 480),
            (2400, 1080),
        ],
    },
    DemoLineSpec {
        start_ms: 35_900,
        dur_ms: 3_500,
        text: "No map and no hurry",
        syllables: &[
            (0, 800),
            (800, 460),
            (1260, 520),
            (1780, 560),
            (2340, 1080),
        ],
    },
    DemoLineSpec {
        start_ms: 40_200,
        dur_ms: 4_100,
        text: "We count the bridges one by one",
        syllables: &[
            (0, 620),
            (620, 680),
            (1300, 660),
            (1960, 660),
            (2620, 320),
            (2940, 420),
            (3360, 680),
        ],
    },
    DemoLineSpec {
        start_ms: 44_800,
        dur_ms: 3_900,
        text: "Stay until the terminal",
        syllables: &[
            (0, 840),
            (840, 880),
            (1720, 1020),
            (2740, 1120),
        ],
    },
    DemoLineSpec {
        start_ms: 49_500,
        dur_ms: 4_400,
        text: "Then walk me home the long way",
        syllables: &[
            (0, 780),
            (780, 800),
            (1580, 420),
            (2000, 380),
            (2380, 440),
            (2820, 520),
            (3340, 980),
        ],
    },
];

/// Populate `out` in-place with synchronized demo lyric lines, avoiding any multi-KiB
/// by-value `Vec<MusicLyricLine, MAX_LYRIC_LINES>` stack allocation on Cortex-M55.
fn populate_demo_lines(
    specs: &[DemoLineSpec],
    out: &mut Vec<MusicLyricLine, MAX_LYRIC_LINES>,
) {
    out.clear();
    for (idx, spec) in specs.iter().enumerate() {
        if out
            .push(MusicLyricLine {
                line_index: idx as u16,
                start_ms: spec.start_ms,
                dur_ms: spec.dur_ms,
                text: String::new(),
                syllables: Vec::new(),
            })
            .is_err()
        {
            break;
        }
        if let Some(slot) = out.last_mut() {
            let _ = slot.text.push_str(spec.text);
            // One timing entry per space-separated word; each span also covers the
            // word's trailing space so the karaoke sweep runs continuously across the line.
            let word_count = spec.text.split(' ').count();
            let mut char_start: usize = 0;
            for (word_idx, (word, &(offset_ms, dur_ms))) in
                spec.text.split(' ').zip(spec.syllables.iter()).enumerate()
            {
                let mut char_len = word.chars().count();
                if word_idx + 1 < word_count {
                    char_len += 1;
                }
                if slot
                    .syllables
                    .push(LyricSyllable {
                        char_start: char_start as u8,
                        char_len: char_len as u8,
                        offset_ms,
                        dur_ms,
                    })
                    .is_err()
                {
                    break;
                }
                char_start += char_len;
            }
        }
    }
}

/// Populate one of the built-in Chinese demo tracks by modulo index (`0` = 晴天, `1` = 富士山下)
/// directly into the caller's title, artist, and lyric line buffers (zero multi-KiB stack copy).
pub(crate) fn populate_demo_track(
    index: usize,
    title: &mut String<64>,
    artist: &mut String<48>,
    lines: &mut Vec<MusicLyricLine, MAX_LYRIC_LINES>,
) -> DemoTrackTiming {
    title.clear();
    artist.clear();
    match index % DEMO_TRACK_COUNT {
        0 => {
            let _ = title.push_str("Clear Skies");
            let _ = artist.push_str("The Waveguides");
            populate_demo_lines(TRACK_QINGTIAN_LINES, lines);
            DemoTrackTiming {
                duration_ms: 269_000,
                initial_pos_ms: 28_500,
            }
        }
        _ => {
            let _ = title.push_str("Night Tram");
            let _ = artist.push_str("Harbor Lights");
            populate_demo_lines(TRACK_FUJI_LINES, lines);
            DemoTrackTiming {
                duration_ms: 259_000,
                initial_pos_ms: 19_200,
            }
        }
    }
}
