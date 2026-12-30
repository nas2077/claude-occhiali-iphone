//! Built-in offline Chinese reading passage for the 《阅读》 app.
//!
//! Ships out-of-the-box so the wearer can experience both `PitchFollow` and
//! `AutoRollSpeed` immediately without an active BLE connection; seamlessly replaced
//! as soon as `ReaderMessage::Meta` or `ReaderMessage::Chunk` arrives from Companion.

/// Default book title shown in the minimal top header before BLE books arrive.
pub const DEFAULT_TITLE: &str = "The Long Watch";

/// Default chapter subtitle shown in the minimal top header before BLE books arrive.
pub const DEFAULT_CHAPTER: &str = "Chapter 3";

/// Built-in English sci-fi sample passage (~28 wrapped lines at `380px`, `16px` font).
pub const SAMPLE_PASSAGE: &str = concat!(
    "    Night settled over the dome of the observatory, and the stars sank slowly through the clear, faint light. Far off, the radio dishes stood silent as monuments, folding weak pulses from deep space into the quiet corridors.\n",
    "    He stood at the window and looked out through the mist and the pines, as if he could hear time itself echoing from light-years away. People count their steps by day and night, and seldom stop to listen to a universe that breathes in millions of years.\n",
    "    The waveform on the screen trembled again, like a breeze crossing a lake in autumn. Deep inside the noise lay a rhythm of great restraint and precision, like a single lamp lit at the edge of the dark.\n",
    "    \"When we look up at the stars, the stars study us with the same patience.\" The line was written in faded ink on the first page of the notebook, and the paper still seemed to hold the warmth of that cold night.\n",
    "    Dawn had not yet come, but the hills to the east already showed a trace of pale blue. He closed the logbook and let out a slow breath. The long watch had only just begun, and the echo of the universe had already come to rest on this quiet page."
);
