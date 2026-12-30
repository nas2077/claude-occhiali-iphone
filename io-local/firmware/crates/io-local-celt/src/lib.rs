//! Sound to Opus packets and back, with the CELT layer of libopus 1.5.2 (C, fixed point; built
//! by `build.rs` from `vendor/libopus-1.5.2`, whose licence is beside it).
//!
//! One stream: mono, 16 kHz, 20 ms frames. A packet is a whole Opus packet (its first byte says
//! "CELT only, wideband, 20 ms, mono"), so anything that plays Opus plays it. The encoder and
//! the decoder keep what came before; `reset` on both, at the same frame, starts them afresh.
//! Their memory is inside the types: nothing is allocated.

#![no_std]

/// Samples in one frame.
pub const FRAME: usize = 320;
/// The first byte of every packet made here.
pub const TOC: u8 = 0xB8;
/// The bit rates the encoder is asked for: the usual one, and the bounds of what may be set.
pub const RATE: u32 = 24_000;
pub const RATE_LEAST: u32 = 12_000;
pub const RATE_MOST: u32 = 32_000;
/// No packet is longer than this (the rate may swing above what was asked, frame by frame).
pub const PACKET_MOST: usize = 200;

/// libopus says 5.0 KB for the encoder and 9.1 KB for the decoder; `start` checks.
const ENCODER_WORDS: usize = 1024;
const DECODER_WORDS: usize = 1536;

unsafe extern "C" {
    fn io_local_celt_encoder_size() -> i32;
    fn io_local_celt_encoder_init(state: *mut u64, bits_per_second: i32) -> i32;
    fn io_local_celt_encoder_rate(state: *mut u64, bits_per_second: i32) -> i32;
    fn io_local_celt_encoder_reset(state: *mut u64) -> i32;
    fn io_local_celt_encode(state: *mut u64, pcm: *const i16, out: *mut u8, room: i32) -> i32;
    fn io_local_celt_decoder_size() -> i32;
    fn io_local_celt_decoder_init(state: *mut u64) -> i32;
    fn io_local_celt_decoder_reset(state: *mut u64) -> i32;
    fn io_local_celt_decode(state: *mut u64, packet: *const u8, len: i32, pcm: *mut i16) -> i32;
}

/// The encoder. Made empty (it can be a `static`); `start` makes it ready.
pub struct Encoder {
    state: [u64; ENCODER_WORDS],
    ready: bool,
}

impl Encoder {
    pub const fn new() -> Self {
        Self { state: [0; ENCODER_WORDS], ready: false }
    }

    /// The bytes of state libopus asks for.
    pub fn size() -> usize {
        // SAFETY: a function of no arguments that reads a constant table.
        unsafe { io_local_celt_encoder_size().max(0) as usize }
    }

    /// Make the encoder ready at this bit rate. `false` if libopus would not have it; the
    /// encoder is then not ready and `encode` gives nothing.
    pub fn start(&mut self, bits_per_second: u32) -> bool {
        self.ready = false;
        let size = Self::size();
        if size == 0 || size > core::mem::size_of_val(&self.state) {
            return false;
        }
        let rate = bits_per_second.clamp(RATE_LEAST, RATE_MOST) as i32;
        // SAFETY: the state is at least as large as libopus asked for, and aligned for it.
        self.ready = unsafe { io_local_celt_encoder_init(self.state.as_mut_ptr(), rate) } == 0;
        self.ready
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Change the bit rate from the next frame on.
    pub fn rate(&mut self, bits_per_second: u32) {
        if self.ready {
            let rate = bits_per_second.clamp(RATE_LEAST, RATE_MOST) as i32;
            // SAFETY: the state was made by `start`.
            unsafe { io_local_celt_encoder_rate(self.state.as_mut_ptr(), rate) };
        }
    }

    /// Forget what came before: the next frame is the first of a stream.
    pub fn reset(&mut self) {
        if self.ready {
            // SAFETY: the state was made by `start`.
            unsafe { io_local_celt_encoder_reset(self.state.as_mut_ptr()) };
        }
    }

    /// Encode one frame into `out`. Returns the packet's length; 0 if there is no packet (not
    /// ready, no room, or libopus refused).
    pub fn encode(&mut self, pcm: &[i16; FRAME], out: &mut [u8]) -> usize {
        if !self.ready {
            return 0;
        }
        let room = out.len().min(PACKET_MOST) as i32;
        // SAFETY: the state was made by `start`; `pcm` is one frame; `out` has `room` bytes.
        let len = unsafe { io_local_celt_encode(self.state.as_mut_ptr(), pcm.as_ptr(), out.as_mut_ptr(), room) };
        if len < 2 || len > room { 0 } else { len as usize }
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

/// The decoder: what plays the encoder's packets. Not used on the glasses.
pub struct Decoder {
    state: [u64; DECODER_WORDS],
    ready: bool,
}

impl Decoder {
    pub const fn new() -> Self {
        Self { state: [0; DECODER_WORDS], ready: false }
    }

    pub fn size() -> usize {
        // SAFETY: a function of no arguments that reads a constant table.
        unsafe { io_local_celt_decoder_size().max(0) as usize }
    }

    pub fn start(&mut self) -> bool {
        self.ready = false;
        let size = Self::size();
        if size == 0 || size > core::mem::size_of_val(&self.state) {
            return false;
        }
        // SAFETY: the state is at least as large as libopus asked for, and aligned for it.
        self.ready = unsafe { io_local_celt_decoder_init(self.state.as_mut_ptr()) } == 0;
        self.ready
    }

    pub fn reset(&mut self) {
        if self.ready {
            // SAFETY: the state was made by `start`.
            unsafe { io_local_celt_decoder_reset(self.state.as_mut_ptr()) };
        }
    }

    /// Decode one packet. An empty packet is a frame that was lost: it is filled in from what
    /// came before. `false` if the packet is not one of ours; `pcm` is then silence.
    pub fn decode(&mut self, packet: &[u8], pcm: &mut [i16; FRAME]) -> bool {
        if self.ready && packet.len() <= PACKET_MOST {
            // SAFETY: the state was made by `start`; `pcm` is one frame.
            let got = unsafe {
                io_local_celt_decode(self.state.as_mut_ptr(), packet.as_ptr(), packet.len() as i32, pcm.as_mut_ptr())
            };
            if got == FRAME as i32 {
                return true;
            }
        }
        pcm.fill(0);
        false
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use std::vec::Vec;

    /// A voice-like sound: a buzz at a moving pitch under a slow swell.
    fn sound(frames: usize) -> Vec<[i16; FRAME]> {
        let mut out = Vec::new();
        let mut phase = 0.0f64;
        for f in 0..frames {
            let mut frame = [0i16; FRAME];
            for (i, sample) in frame.iter_mut().enumerate() {
                let t = (f * FRAME + i) as f64 / 16_000.0;
                phase += (110.0 + 40.0 * (t * 3.0).sin()) / 16_000.0;
                let buzz: f64 = (1..12).map(|h| (phase * h as f64 * core::f64::consts::TAU).sin() / h as f64).sum();
                *sample = (buzz * 5000.0 * (0.6 + 0.4 * (t * 5.0).sin())) as i16;
            }
            out.push(frame);
        }
        out
    }

    #[test]
    fn the_state_fits_what_is_set_aside_for_it() {
        assert!(Encoder::size() > 1000 && Encoder::size() <= ENCODER_WORDS * 8, "encoder {}", Encoder::size());
        assert!(Decoder::size() > 1000 && Decoder::size() <= DECODER_WORDS * 8, "decoder {}", Decoder::size());
    }

    #[test]
    fn an_encoder_not_started_gives_nothing() {
        let mut encoder = Box::new(Encoder::new());
        let mut out = [0u8; PACKET_MOST];
        assert_eq!(encoder.encode(&[100; FRAME], &mut out), 0);
    }

    #[test]
    fn sound_comes_back_like_itself_at_about_the_rate_asked_for() {
        for rate in [24_000u32, 32_000] {
            let (mut encoder, mut decoder) = (Box::new(Encoder::new()), Box::new(Decoder::new()));
            assert!(encoder.start(rate) && decoder.start());
            let frames = sound(250);
            let (mut bytes, mut signal, mut error) = (0usize, 0f64, 0f64);
            let mut before: Vec<i16> = Vec::new();
            let mut after: Vec<i16> = Vec::new();
            for frame in &frames {
                let mut packet = [0u8; PACKET_MOST];
                let len = encoder.encode(frame, &mut packet);
                assert!(len >= 2 && packet[0] == TOC);
                bytes += len;
                let mut pcm = [0i16; FRAME];
                assert!(decoder.decode(&packet[..len], &mut pcm));
                before.extend_from_slice(frame);
                after.extend_from_slice(&pcm);
            }
            // The codec delays sound by a fixed number of samples: find it, then compare.
            let delay = (0..400)
                .max_by_key(|d| (0..8000).map(|i| before[1000 + i] as i64 * after[1000 + i + d] as i64).sum::<i64>())
                .unwrap();
            for i in 2000..before.len() - 500 {
                signal += (before[i] as f64).powi(2);
                error += (before[i] as f64 - after[i + delay] as f64).powi(2);
            }
            let kbit = bytes as f64 * 8.0 / (frames.len() as f64 * 0.02) / 1000.0;
            assert!((kbit - rate as f64 / 1000.0).abs() < 3.0, "{kbit} kbit/s for {rate}");
            let snr = 10.0 * (signal / error).log10();
            assert!(snr > 8.0, "signal to error {snr} dB at {rate} (delay {delay})");
        }
    }

    #[test]
    fn the_same_sound_makes_the_same_packets_and_a_reset_starts_again() {
        let frames = sound(30);
        let run = |encoder: &mut Encoder| -> Vec<Vec<u8>> {
            frames
                .iter()
                .map(|frame| {
                    let mut packet = [0u8; PACKET_MOST];
                    let len = encoder.encode(frame, &mut packet);
                    packet[..len].to_vec()
                })
                .collect()
        };
        let mut encoder = Box::new(Encoder::new());
        assert!(encoder.start(RATE));
        let first = run(&mut encoder);
        let carried_on = run(&mut encoder);
        assert_ne!(first, carried_on, "what came before is kept");
        encoder.reset();
        assert_eq!(run(&mut encoder), first, "a reset forgets it, and keeps the settings");
    }

    #[test]
    fn a_lost_frame_is_filled_in_and_a_wrong_packet_is_refused() {
        let (mut encoder, mut decoder) = (Box::new(Encoder::new()), Box::new(Decoder::new()));
        assert!(encoder.start(RATE) && decoder.start());
        let mut pcm = [0i16; FRAME];
        for frame in sound(20) {
            let mut packet = [0u8; PACKET_MOST];
            let len = encoder.encode(&frame, &mut packet);
            assert!(decoder.decode(&packet[..len], &mut pcm));
        }
        assert!(decoder.decode(&[], &mut pcm), "a lost frame");
        assert!(pcm.iter().any(|s| *s != 0), "is filled in with sound");
        assert!(!decoder.decode(&[0x08, 1, 2, 3], &mut pcm), "a SILK packet is not ours");
        assert!(pcm.iter().all(|s| *s == 0));
    }
}
