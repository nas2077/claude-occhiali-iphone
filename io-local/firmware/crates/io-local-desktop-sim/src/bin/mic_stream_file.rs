//! What the glasses' listening makes of a recording, on a desk: a 16 kHz, one channel, 16-bit
//! WAV goes through the firmware's own gain, gate, encoder, blocks and ring, comes back out
//! through the reference decoder, and is written as a WAV with silence where the gate let the
//! sound go. Prints counts only.
//!
//! `mic_stream_file <in.wav> <out.wav> [codec [kbps]]`: codec 2 (Opus, the default; 24 kbit/s
//! unless said) or 1 (ADPCM).

use io_local_desktop_sim::mic_reference;
use io_local_hal::mic_stream::{BLOCK, FRAME};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !(3..=5).contains(&args.len()) {
        eprintln!("usage: mic_stream_file <in.wav> <out.wav> [codec [kbps]]");
        std::process::exit(2);
    }
    let (from, to) = (&args[1], &args[2]);
    let codec: u8 = args.get(3).map_or(2, |codec| codec.parse().expect("codec 1 or 2"));
    let kbps: u32 = args.get(4).map_or(24, |kbps| kbps.parse().expect("kbit/s"));
    let bytes = std::fs::read(from).expect("the recording can be read");
    let at = bytes.windows(4).position(|tag| tag == b"data").expect("a WAV file with a data part") + 8;
    let mut pcm: Vec<i16> = bytes[at..].chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
    let source_frames = pcm.len() / FRAME;
    // Two seconds of nothing, so that the last words come out of the gate.
    pcm.extend(std::iter::repeat_n(0i16, 2 * 16_000));

    let (ring, pipeline) = mic_reference::encode(&pcm, 1, 0, codec, kbps);
    let (out, decoded) = mic_reference::decode(&ring, 0, pcm.len());

    let mut wav = Vec::with_capacity(44 + out.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + out.len() as u32 * 2).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(out.len() as u32 * 2).to_le_bytes());
    for sample in &out {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(to, wav).expect("the result can be written");
    println!(
        "frames in {} kept {} let go {} blocks {} ({} bytes) decoded {} codec {} bit/s while kept {} went as ADPCM {} gate opened {}",
        source_frames,
        pipeline.kept,
        pipeline.quiet,
        ring.head() - ring.tail(),
        (ring.head() - ring.tail()) as usize * BLOCK,
        decoded,
        codec,
        pipeline.bytes as u64 * 8 * 50 / pipeline.kept.max(1) as u64,
        pipeline.fell_back,
        pipeline.opened()
    );
}
