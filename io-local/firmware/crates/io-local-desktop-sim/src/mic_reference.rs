//! The glasses' listening on a desk: sound through the firmware's own gain, gate, encoder and
//! blocks, with the same Opus encoder the glasses carry, and the blocks back into sound through
//! the reference decoders. For the stand-in glasses and for trying recordings.

use io_local_hal::mic_stream::{
    Adpcm, BLOCK, CODEC_ADPCM, CODEC_OPUS, FLAG_FRESH, FRAME, FRAME_MS, PACKET_MOST, Pipeline, Ring, frames, header,
};

/// Put `pcm` (16 kHz) through the pipeline as codec `codec` (1 ADPCM, 2 Opus at `kbps`), the
/// first sample at `start_ms`. Returns the ring holding every block, and the pipeline's counts.
pub fn encode(pcm: &[i16], boot: u32, start_ms: u32, codec: u8, kbps: u32) -> (Ring, Pipeline) {
    // Enough for every frame as ADPCM.
    let blocks = pcm.len() / FRAME / 12 + 64;
    let mut ring = Ring::new(Box::leak(vec![0u8; blocks * BLOCK].into_boxed_slice()), 0);
    let mut pipeline = Pipeline::new(boot);
    // As the glasses: frames loud enough to be the wearer's own speech are marked.
    pipeline.mark_by_loudness();
    let mut opus = Box::new(io_local_celt::Encoder::new());
    let by_opus = codec == CODEC_OPUS && opus.start(kbps * 1000);
    let mut coder = |afresh: bool, frame: &[i16; FRAME], out: &mut [u8; PACKET_MOST]| {
        if afresh {
            opus.reset();
        }
        opus.encode(frame, out)
    };
    for (at, frame) in pcm.chunks_exact(FRAME).enumerate() {
        let mut frame: [i16; FRAME] = frame.try_into().unwrap();
        let coder: Option<io_local_hal::mic_stream::Coder> = if by_opus { Some(&mut coder) } else { None };
        pipeline.push_with(&mut frame, start_ms + at as u32 * FRAME_MS, &mut ring, coder);
    }
    pipeline.stop(&mut ring);
    (ring, pipeline)
}

/// Blocks back into sound, in order, as a phone does it.
pub struct Decoder {
    opus: Box<io_local_celt::Decoder>,
    /// The number of the last Opus block decoded, to know whether the next one follows it.
    last: Option<(u32, u32)>,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    pub fn new() -> Self {
        let mut opus = Box::new(io_local_celt::Decoder::new());
        assert!(opus.start(), "the Opus decoder starts");
        Self { opus, last: None }
    }

    /// The sound of one block: the time of its first sample, and its frames. `None` if it is
    /// not a block, or holds a frame that cannot be decoded.
    pub fn block(&mut self, block: &[u8]) -> Option<(u32, Vec<[i16; FRAME]>)> {
        let head = header(block)?;
        let mut out = Vec::new();
        if head.codec == CODEC_OPUS {
            // The decoder carries on from the block before; it starts afresh where the block
            // says the encoder did, or where the block before is not the one it had.
            let follows = self.last == Some((head.boot, head.seq.wrapping_sub(1)));
            if head.flags & FLAG_FRESH != 0 || !follows {
                self.opus.reset();
            }
            self.last = Some((head.boot, head.seq));
        }
        for frame in frames(block) {
            let mut pcm = [0i16; FRAME];
            match (frame, head.codec) {
                (Ok(bytes), CODEC_ADPCM) => Adpcm::decode(bytes, &mut pcm).then_some(())?,
                (Ok(bytes), CODEC_OPUS) => self.opus.decode(bytes, &mut pcm).then_some(())?,
                (Ok(_), _) => return None,
                (Err(silent), _) => {
                    out.extend(std::iter::repeat_n([0i16; FRAME], silent as usize));
                    continue;
                }
            }
            out.push(pcm);
        }
        Some((head.t0_ms, out))
    }
}

/// Every block of a ring as sound laid on a line of `samples` samples that starts at
/// `start_ms`, silence where there is no block. Returns the line and how many frames it got.
pub fn decode(ring: &Ring, start_ms: u32, samples: usize) -> (Vec<i16>, usize) {
    let mut out = vec![0i16; samples];
    let mut decoder = Decoder::new();
    let mut block = [0u8; BLOCK];
    let mut decoded = 0;
    for seq in ring.tail()..ring.head() {
        ring.read(seq, 0, &mut block);
        let (t0_ms, sound) = decoder.block(&block).expect("a whole block of frames that decode");
        for (n, frame) in sound.iter().enumerate() {
            let start = ((t0_ms - start_ms) as usize / FRAME_MS as usize + n) * FRAME;
            if start + FRAME <= out.len() {
                out[start..start + FRAME].copy_from_slice(frame);
            }
            decoded += 1;
        }
    }
    (out, decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice-like sound 250 high at the microphone, between two silences.
    fn talk() -> Vec<i16> {
        let mut phase = 0.0f64;
        (0..6 * 16_000)
            .map(|k| {
                let t = k as f64 / 16_000.0;
                phase += (120.0 + 30.0 * (t * 2.0).sin()) / 16_000.0;
                let buzz: f64 = (1..10).map(|h| (phase * h as f64 * std::f64::consts::TAU).sin() / h as f64).sum();
                if (16_000..64_000).contains(&k) { (buzz * 250.0) as i16 } else { 0 }
            })
            .collect()
    }

    #[test]
    fn opus_blocks_hold_the_same_talk_in_a_third_of_the_bytes() {
        let pcm = talk();
        let (adpcm_ring, adpcm) = encode(&pcm, 1, 0, CODEC_ADPCM, 24);
        let (opus_ring, opus) = encode(&pcm, 1, 0, CODEC_OPUS, 24);
        assert_eq!((adpcm.kept, adpcm.fell_back), (opus.kept, 0));
        assert_eq!(opus.fell_back, 0);
        let (adpcm_blocks, opus_blocks) = (adpcm_ring.head() - adpcm_ring.tail(), opus_ring.head() - opus_ring.tail());
        assert!(opus_blocks * 5 <= adpcm_blocks * 2, "{opus_blocks} Opus blocks, {adpcm_blocks} ADPCM");
        let kbit = opus.bytes as f64 * 8.0 / (opus.kept as f64 * 0.02) / 1000.0;
        // Under 24: the frames kept before and after the talk are silence here, which costs little.
        assert!((10.0..27.0).contains(&kbit), "{kbit} kbit/s");

        // Both come back as the talk made louder, where the talk is.
        let (from_adpcm, frames_adpcm) = decode(&adpcm_ring, 0, pcm.len());
        let (from_opus, frames_opus) = decode(&opus_ring, 0, pcm.len());
        assert_eq!(frames_adpcm as u32, adpcm.kept);
        assert_eq!(frames_opus as u32, opus.kept);
        let power = |sound: &[i16]| sound[20_000..60_000].iter().map(|s| (*s as f64).powi(2)).sum::<f64>();
        let ratio = power(&from_opus) / power(&from_adpcm);
        assert!((0.7..1.4).contains(&ratio), "Opus is as loud as ADPCM: {ratio}");
        // Opus delays sound by a few milliseconds; lined up, it is the same wave.
        let delay = (0..300)
            .max_by_key(|d| (20_000..40_000).map(|i| from_adpcm[i] as i64 * from_opus[i + d] as i64).sum::<i64>())
            .unwrap();
        let (mut signal, mut error) = (0f64, 0f64);
        for i in 20_000..60_000 {
            signal += (from_adpcm[i] as f64).powi(2);
            error += (from_adpcm[i] as f64 - from_opus[i + delay] as f64).powi(2);
        }
        assert!(error < 0.2 * signal, "delay {delay}: error {error} signal {signal}");
    }

    #[test]
    fn a_decoder_that_missed_a_block_starts_afresh_and_carries_on() {
        let (ring, _) = encode(&talk(), 1, 0, CODEC_OPUS, 24);
        let mut decoder = Decoder::new();
        let mut block = [0u8; BLOCK];
        let mut frames = 0;
        for seq in (ring.tail()..ring.head()).filter(|seq| *seq != ring.tail() + 1) {
            ring.read(seq, 0, &mut block);
            frames += decoder.block(&block).expect("still decodes").1.len();
        }
        assert!(frames > 100);
    }
}
