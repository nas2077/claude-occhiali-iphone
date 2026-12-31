//! The microphone as a stream: a silence gate, an encoder, self-describing blocks and the ring
//! they wait in until the phone has them. No registers here; all of it runs on a desk.
//!
//! Sound arrives as 20 ms frames (320 samples at 16 kHz). The gate lets through what is speech,
//! with about 300 ms before it and 1.5 s after it; what is let through is encoded and packed
//! into blocks. Two encoders: Opus (codec 2; its CELT layer, about 24 kbit/s, given to the
//! pipeline from outside because it is C) and IMA ADPCM (codec 1, built in: four bits a sample,
//! 64 kbit/s, every frame decodable on its own), which is also what a frame falls back to when
//! the other gives nothing. A block holds frames of one codec and is
//! 2,048 bytes that say which start of the glasses they are from, their number, and the time of
//! their first sample. A block is closed when it is full or when a stretch of speech ends, and
//! goes into a ring that gives blocks up only when the phone says it has them; a full ring
//! writes over the oldest and counts it.

/// Samples in one frame: 20 ms at 16 kHz.
pub const FRAME: usize = 320;
/// Milliseconds in one frame.
pub const FRAME_MS: u32 = 20;
/// Bytes in one block.
pub const BLOCK: usize = 2048;
/// Where a block's frames start, and where they must end (the trailer follows).
const FRAMES_AT: usize = 24;
const FRAMES_END: usize = 2044;
/// The codec number of IMA ADPCM at 16 kHz.
pub const CODEC_ADPCM: u8 = 1;
/// One encoded ADPCM frame: predictor, step index, a zero, then four bits a sample.
pub const ADPCM_FRAME: usize = 4 + FRAME / 2;
/// The codec number of Opus: each frame is one whole Opus packet (CELT only, wideband, 20 ms,
/// mono). The encoder carries on from frame to frame, also from one block into the next, so
/// the decoder must too; where it started afresh the block says so (`FLAG_FRESH`).
pub const CODEC_OPUS: u8 = 2;
/// The longest frame another encoder may give (a frame's length is one byte in the block).
pub const PACKET_MOST: usize = 200;
/// Sound is missing before this block: capture started or resumed here.
pub const FLAG_GAP: u8 = 1;
/// The block was closed before it was full, at the end of a stretch of speech.
pub const FLAG_EARLY: u8 = 4;
/// The encoder started afresh with this block's first frame (a stretch of speech begins): the
/// decoder forgets what came before. Always set on ADPCM blocks, whose frames stand alone.
pub const FLAG_FRESH: u8 = 8;
/// The block says which of its frames were loud enough at the microphone to be the wearer's
/// own speech (`Loud`): one bit a frame, the first frame in bit 0 of byte 16, frames 32 to 55
/// in bytes 21 to 23. Those seven bytes are zero in a block without the flag, and nothing
/// that reads blocks looks at them, so whoever does not know the flag hears the same sound.
/// It is a hint, not who is speaking: someone else close and loud is marked too.
pub const FLAG_MARKS: u8 = 0x10;

/// The wearer's own speech by how loud it is at the microphone, which sits on the wearer's
/// head. Measured on the glasses (RMS of a 20 ms frame, out of 32,768, before the gain): the
/// wearer's speech frames 200 to 470; someone else at conversation distance 10 to 40, with
/// peaks to about 105. So a frame is loud from an RMS of...
pub const LOUD_ON_RMS: u32 = 150;
/// ...in this many frames running (one loud frame is a knock)...
pub const LOUD_ON_FRAMES: u8 = 2;
/// ...and stays loud until the RMS has been under this...
pub const LOUD_OFF_RMS: u32 = 90;
/// ...for this many frames (200 ms: the gaps between syllables are shorter).
pub const LOUD_OFF_FRAMES: u8 = 10;

/// Decides frame by frame whether the microphone's sound is loud enough to be the wearer's.
pub struct Loud {
    on: bool,
    /// Frames running over the one line (while not loud) or under the other (while loud).
    run: u8,
}

impl Loud {
    pub const fn new() -> Self {
        Self { on: false, run: 0 }
    }

    /// One frame of this RMS at the microphone (before the gain).
    pub fn frame(&mut self, rms: u32) -> bool {
        if self.on {
            self.run = if rms < LOUD_OFF_RMS { self.run + 1 } else { 0 };
            if self.run >= LOUD_OFF_FRAMES {
                (self.on, self.run) = (false, 0);
            }
        } else {
            self.run = if rms >= LOUD_ON_RMS { self.run + 1 } else { 0 };
            if self.run >= LOUD_ON_FRAMES {
                (self.on, self.run) = (true, 0);
            }
        }
        self.on
    }
}

/// How many frames were at each RMS, in steps of 1.5 dB, for the minute's log.
pub struct Levels {
    counts: [u16; 64],
}

impl Levels {
    pub const fn new() -> Self {
        Self { counts: [0; 64] }
    }

    /// The step an RMS falls in: half a power of two of its square.
    fn step(rms: u32) -> usize {
        let power = rms.min(46_340) * rms.min(46_340);
        if power < 2 {
            return power as usize;
        }
        let high = 31 - power.leading_zeros();
        (2 * high + ((power >> (high - 1)) & 1)) as usize
    }

    pub fn add(&mut self, rms: u32) {
        let at = Self::step(rms);
        self.counts[at] = self.counts[at].saturating_add(1);
    }

    pub fn frames(&self) -> u32 {
        self.counts.iter().map(|count| *count as u32).sum()
    }

    /// The RMS (the bottom of its step) that `percent` of the frames were at or under; 0
    /// without frames.
    pub fn percentile(&self, percent: u32) -> u32 {
        let all = self.frames();
        let mut under = 0;
        for (step, count) in self.counts.iter().enumerate() {
            under += *count as u32;
            if all != 0 && under * 100 >= all * percent {
                let high = step as u32 / 2;
                let power: u64 = if step < 2 { step as u64 } else if step % 2 == 0 { 1 << high } else { 3 << (high - 1) };
                return power.isqrt() as u32;
            }
        }
        0
    }
}
/// The most frames in a block that carries marks: one bit each in seven bytes.
pub const MARK_FRAMES: u32 = 56;

/// Which frames of a block are marked as the wearer's speech, the first frame in bit 0;
/// `None` for a block that does not say.
pub fn marks(block: &[u8]) -> Option<u64> {
    let head = header(block)?;
    (head.flags & FLAG_MARKS != 0).then(|| {
        let mut bits = [0u8; 8];
        bits[..4].copy_from_slice(&block[16..20]);
        bits[4..7].copy_from_slice(&block[21..24]);
        u64::from_le_bytes(bits)
    })
}

/// An encoder from outside, for codec 2: given whether to start afresh and one frame, it
/// writes a packet and returns its length, or 0 if it has none (the frame then goes as ADPCM).
pub type Coder<'a> = &'a mut dyn FnMut(bool, &[i16; FRAME], &mut [u8; PACKET_MOST]) -> usize;

const MAGIC: u16 = 0x4F41;
const VERSION: u8 = 1;

/// CRC-16/XMODEM (the one RNLink uses): polynomial 0x1021, start 0, not reflected.
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for byte in bytes {
        crc ^= (*byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

const STEPS: [i16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
const INDEX_MOVE: [i8; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// IMA ADPCM, both ways. The state runs on from frame to frame; each frame carries the state
/// it starts from, so a decoder needs nothing but the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Adpcm {
    pub predictor: i16,
    pub index: u8,
}

impl Adpcm {
    pub const fn new() -> Self {
        Self { predictor: 0, index: 0 }
    }

    /// The step a code makes, and the state after it: the same arithmetic for both directions.
    #[inline]
    fn step(&mut self, code: u8) {
        let step = STEPS[self.index as usize] as i32;
        let mut diff = step >> 3;
        if code & 4 != 0 {
            diff += step;
        }
        if code & 2 != 0 {
            diff += step >> 1;
        }
        if code & 1 != 0 {
            diff += step >> 2;
        }
        let next = if code & 8 != 0 { self.predictor as i32 - diff } else { self.predictor as i32 + diff };
        self.predictor = next.clamp(-32768, 32767) as i16;
        self.index = (self.index as i8 + INDEX_MOVE[(code & 7) as usize]).clamp(0, 88) as u8;
    }

    #[inline]
    fn encode_sample(&mut self, sample: i16) -> u8 {
        let step = STEPS[self.index as usize] as i32;
        let mut diff = sample as i32 - self.predictor as i32;
        let mut code = 0u8;
        if diff < 0 {
            code = 8;
            diff = -diff;
        }
        if diff >= step {
            code |= 4;
            diff -= step;
        }
        if diff >= step >> 1 {
            code |= 2;
            diff -= step >> 1;
        }
        if diff >= step >> 2 {
            code |= 1;
        }
        self.step(code);
        code
    }

    /// Encode one frame: the state it starts from, then its samples, low four bits first.
    pub fn encode(&mut self, pcm: &[i16; FRAME], out: &mut [u8; ADPCM_FRAME]) {
        out[..2].copy_from_slice(&self.predictor.to_le_bytes());
        out[2] = self.index;
        out[3] = 0;
        for (pair, byte) in pcm.chunks_exact(2).zip(out[4..].iter_mut()) {
            let low = self.encode_sample(pair[0]);
            let high = self.encode_sample(pair[1]);
            *byte = low | (high << 4);
        }
    }

    /// Decode one frame from the state it carries. `false` if it is not a frame.
    pub fn decode(frame: &[u8], pcm: &mut [i16; FRAME]) -> bool {
        if frame.len() != ADPCM_FRAME || frame[2] > 88 {
            return false;
        }
        let mut state = Adpcm { predictor: i16::from_le_bytes([frame[0], frame[1]]), index: frame[2] };
        for (pair, byte) in pcm.chunks_exact_mut(2).zip(frame[4..].iter()) {
            state.step(byte & 0xF);
            pair[0] = state.predictor;
            state.step(byte >> 4);
            pair[1] = state.predictor;
        }
        true
    }
}

/// Frames held back so that the start of speech is not cut: 300 ms.
pub const LEAD_FRAMES: usize = 15;
/// Frames kept after the last one that was speech: 1.5 s.
pub const TAIL_FRAMES: u32 = 75;
/// Frames at the start of capture that are never speech: the microphone settling.
const SETTLE_FRAMES: u32 = 8;
/// How much louder the sound is made before anything else is done with it: eight times (18 dB).
/// The microphone's own level is low: someone wearing the glasses and talking normally gives an
/// RMS of 30 to 250 out of 32,768, and the quiet between words 5 to 9. Made louder, speech is
/// where the phone's microphone puts it, where the encoder has steps fine enough for it, and
/// where what listens afterwards (the phone's sentence finder, the desktop's speech detector)
/// expects it. A sample too large for sixteen bits after that is held at the largest.
pub const GAIN: i32 = 8;
/// Speech is this many times the room's power (9 dB), in a room that is not loud...
const ABOVE_ROOM: u64 = 8;
/// ...and less in a loud one, where nobody speaks 9 dB over the noise and whole sentences were let go: 6 dB from
/// where the room is as loud as someone across a table (an RMS of 22 at the microphone, 8 times 16²), and 4 dB from
/// a street or a full bar (51). In between the line stays where it is. A steady noise still opens nothing.
const LOUD_ROOM: u64 = (16 * GAIN as u64) * (16 * GAIN as u64);
const LOUDER_ROOM: u64 = (40 * GAIN as u64) * (40 * GAIN as u64);

/// The power a frame must have to be speech in a room of this power.
fn speech_from(room: u64) -> u64 {
    (room.min(LOUD_ROOM) * ABOVE_ROOM).max(room.min(LOUDER_ROOM) * 4).max(room.saturating_mul(5) / 2)
}
/// ...and at least this power, after the gain: an RMS of 16 at the microphone, twice its quiet.
/// (It was 50. The wearer's own talk is above that in most frames, but not in all, and someone
/// across a table is below it.)
const LEAST_POWER: u64 = (16 * GAIN as u64) * (16 * GAIN as u64);
/// The room is never taken to be quieter than this, after the gain (an RMS of 4 at the
/// microphone, below its own noise).
const LEAST_ROOM: u64 = (4 * GAIN as u64) * (4 * GAIN as u64);

/// The gate opens only when this many of the last [`OPEN_OF`] frames were loud enough to be
/// speech: a knock, a tick or a click is one or two frames and opens nothing, a syllable is
/// five or more. Once open, any one such frame keeps it open. The 300 ms held back still
/// reach to before the first of them. (Each opening costs 1.8 s of sound sent and a pass of
/// the speech recogniser: glasses folded in a drawer opened it seven times a minute.)
const OPEN_NEED: u32 = 4;
const OPEN_OF: u32 = 10;
/// Frames the gate holds before letting them out: the 300 ms, and the frames it takes to be
/// sure, so that what is kept still starts 300 ms before the first loud frame. 360 ms.
pub const HOLD_FRAMES: usize = LEAD_FRAMES + OPEN_NEED as usize - 1;

/// The silence gate. Frames go in as they are recorded and come out 360 ms later, each with
/// whether it is kept.
pub struct Gate {
    held: [[i16; FRAME]; HOLD_FRAMES],
    at: usize,
    filled: usize,
    /// The room's power: drops at once, rises slowly (about 0.8 dB a second).
    room: u64,
    seen: u32,
    /// Frames still to be kept as they come out.
    keep: u32,
    /// Frames taken for speech, and the power of the last frame put in (after the gain).
    heard: u32,
    power: u64,
    /// The last [`OPEN_OF`] frames, newest in bit 0: set if loud enough to be speech.
    recent: u32,
    /// Times the gate went from shut to open.
    pub opened: u32,
}

impl Gate {
    pub const fn new() -> Self {
        Self { held: [[0; FRAME]; HOLD_FRAMES], at: 0, filled: 0, room: u64::MAX, seen: 0, keep: 0, heard: 0, power: 0, recent: 0, opened: 0 }
    }

    /// The power of a frame around its own mean.
    pub fn power(frame: &[i16; FRAME]) -> u64 {
        let (mut sum, mut squares) = (0i64, 0u64);
        for sample in frame {
            sum += *sample as i64;
            squares += (*sample as i64 * *sample as i64) as u64;
        }
        let mean = sum / FRAME as i64;
        (squares / FRAME as u64).saturating_sub((mean * mean) as u64)
    }

    /// Whether a frame of this power is speech, updating the room's level.
    fn speech(&mut self, power: u64) -> bool {
        self.seen = self.seen.saturating_add(1);
        if self.seen <= SETTLE_FRAMES {
            return false;
        }
        if power < self.room {
            self.room = power.max(LEAST_ROOM);
        } else {
            self.room = self.room.saturating_add((self.room >> 9) + 1);
        }
        power > LEAST_POWER && power > speech_from(self.room)
    }

    /// Put the newest frame in and take out the one from 360 ms ago, in place. `None` while the
    /// first 360 ms are still filling; otherwise whether the frame that came out is kept.
    pub fn push(&mut self, frame: &mut [i16; FRAME]) -> Option<bool> {
        self.power = Self::power(frame);
        let loud = self.speech(self.power);
        self.recent = ((self.recent << 1) | loud as u32) & ((1 << OPEN_OF) - 1);
        // Open already (the tail of something said is still coming out), or enough of it.
        if loud && (self.keep > 0 || self.recent.count_ones() >= OPEN_NEED) {
            if self.keep == 0 {
                self.opened += 1;
            }
            self.keep = HOLD_FRAMES as u32 + 1 + TAIL_FRAMES;
            self.heard += 1;
        }
        if self.seen <= SETTLE_FRAMES {
            // The microphone starting up is a bang as loud as sound gets: it is not passed on,
            // even as the 300 ms before something said straight away.
            frame.fill(0);
        }
        core::mem::swap(&mut self.held[self.at], frame);
        self.at = (self.at + 1) % HOLD_FRAMES;
        if self.filled < HOLD_FRAMES {
            self.filled += 1;
            return None;
        }
        if self.keep > 0 {
            self.keep -= 1;
            Some(true)
        } else {
            Some(false)
        }
    }
}

/// What a block says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub codec: u8,
    pub boot: u32,
    pub seq: u32,
    pub t0_ms: u32,
    pub flags: u8,
    pub used: u16,
}

/// Read a block's header, if it is a whole block with the right check.
pub fn header(block: &[u8]) -> Option<Header> {
    if block.len() != BLOCK
        || u16::from_le_bytes([block[0], block[1]]) != MAGIC
        || block[2] != VERSION
        || crc16(&block[..BLOCK - 2]) != u16::from_le_bytes([block[BLOCK - 2], block[BLOCK - 1]])
    {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
    let used = u16::from_le_bytes([block[FRAMES_END], block[FRAMES_END + 1]]);
    (used as usize <= FRAMES_END - FRAMES_AT).then_some(Header {
        codec: block[3],
        boot: word(4),
        seq: word(8),
        t0_ms: word(12),
        flags: block[20],
        used,
    })
}

/// The frames of a block, one after another: `Ok(bytes)` for a frame of sound, `Err(n)` for
/// `n` frames of silence.
pub fn frames(block: &[u8]) -> impl Iterator<Item = Result<&[u8], u8>> {
    let used = header(block).map_or(0, |h| h.used as usize);
    let mut rest = block.get(FRAMES_AT..FRAMES_AT + used).unwrap_or(&[]);
    core::iter::from_fn(move || match rest {
        [0, n, more @ ..] => {
            rest = more;
            Some(Err(*n))
        }
        [len, more @ ..] if *len != 0xFF && more.len() >= *len as usize => {
            let (frame, after) = more.split_at(*len as usize);
            rest = after;
            Some(Ok(frame))
        }
        _ => None,
    })
}

/// The block being filled.
struct Writer {
    bytes: [u8; BLOCK],
    used: usize,
    /// Frames in the block so far.
    frames: u32,
}

impl Writer {
    const fn new() -> Self {
        Self { bytes: [0; BLOCK], used: 0, frames: 0 }
    }

    fn is_empty(&self) -> bool {
        self.used == 0
    }

    fn codec(&self) -> u8 {
        self.bytes[3]
    }

    fn open(&mut self, codec: u8, boot: u32, seq: u32, t0_ms: u32, flags: u8) {
        self.bytes = [0; BLOCK];
        self.bytes[..2].copy_from_slice(&MAGIC.to_le_bytes());
        self.bytes[2] = VERSION;
        self.bytes[3] = codec;
        self.bytes[4..8].copy_from_slice(&boot.to_le_bytes());
        self.bytes[8..12].copy_from_slice(&seq.to_le_bytes());
        self.bytes[12..16].copy_from_slice(&t0_ms.to_le_bytes());
        self.bytes[20] = flags;
        self.used = 0;
        self.frames = 0;
    }

    fn fits(&self, len: usize) -> bool {
        FRAMES_AT + self.used + 1 + len <= FRAMES_END
    }

    fn frame(&mut self, frame: &[u8]) {
        let at = FRAMES_AT + self.used;
        self.bytes[at] = frame.len() as u8;
        self.bytes[at + 1..at + 1 + frame.len()].copy_from_slice(frame);
        self.used += 1 + frame.len();
        self.frames += 1;
    }

    /// The frame just put in was the wearer's speech. Only in a block opened with `FLAG_MARKS`.
    fn mark_last(&mut self) {
        let bit = self.frames as usize - 1;
        if bit < MARK_FRAMES as usize {
            self.bytes[if bit < 32 { 16 } else { 17 } + bit / 8] |= 1 << (bit % 8);
        }
    }

    fn close(&mut self, early: bool) -> &[u8; BLOCK] {
        if early {
            self.bytes[20] |= FLAG_EARLY;
        }
        self.bytes[FRAMES_AT + self.used..FRAMES_END].fill(0xFF);
        self.bytes[FRAMES_END..FRAMES_END + 2].copy_from_slice(&(self.used as u16).to_le_bytes());
        let crc = crc16(&self.bytes[..BLOCK - 2]);
        self.bytes[BLOCK - 2..].copy_from_slice(&crc.to_le_bytes());
        self.used = 0;
        &self.bytes
    }
}

/// Finished blocks, oldest first, in memory someone else owns. Blocks `tail..head` are held.
pub struct Ring {
    storage: &'static mut [u8],
    blocks: u32,
    tail: u32,
    head: u32,
    /// Blocks written over before the phone had them.
    pub lost: u32,
}

impl Ring {
    /// A ring over `storage`, whose first block will be number `first`.
    pub fn new(storage: &'static mut [u8], first: u32) -> Self {
        let blocks = (storage.len() / BLOCK) as u32;
        Self { storage, blocks, tail: first, head: first, lost: 0 }
    }

    pub fn tail(&self) -> u32 {
        self.tail
    }

    pub fn head(&self) -> u32 {
        self.head
    }

    pub fn capacity(&self) -> u32 {
        self.blocks
    }

    fn slot(&self, seq: u32) -> core::ops::Range<usize> {
        let at = (seq % self.blocks) as usize * BLOCK;
        at..at + BLOCK
    }

    /// Add the block numbered `head`. `true` if the oldest block had to go to make room.
    pub fn push(&mut self, block: &[u8; BLOCK]) -> bool {
        if self.blocks == 0 {
            return false;
        }
        let full = self.head - self.tail >= self.blocks;
        if full {
            self.tail += 1;
            self.lost += 1;
        }
        let slot = self.slot(self.head);
        self.storage[slot].copy_from_slice(block);
        self.head += 1;
        full
    }

    /// The phone has every block below `below`: they are given up.
    pub fn ack(&mut self, below: u32) {
        self.tail = below.clamp(self.tail, self.head);
    }

    /// Bytes of block `seq` from `off` into `out`. Returns the block and offset the bytes are
    /// really from, and how many: a block that is gone is answered with the oldest one held,
    /// from its start, and one not finished yet with nothing.
    pub fn read(&self, seq: u32, off: u32, out: &mut [u8]) -> (u32, u32, usize) {
        let (seq, off) = if seq < self.tail { (self.tail, 0) } else { (seq, off.min(BLOCK as u32)) };
        if seq >= self.head {
            return (seq.min(self.head), 0, 0);
        }
        let size = out.len().min(BLOCK - off as usize);
        let slot = self.slot(seq);
        out[..size].copy_from_slice(&self.storage[slot][off as usize..off as usize + size]);
        (seq, off, size)
    }
}

/// From frames of sound to finished blocks: the gate, the encoder and the block being filled.
pub struct Pipeline {
    gate: Gate,
    codec: Adpcm,
    writer: Writer,
    boot: u32,
    /// The next block's flags: a gap is said once.
    gap: bool,
    /// Whether the last frame out of the gate was kept.
    keeping: bool,
    /// Whether the outside encoder must start afresh with the next frame it is given: at the
    /// start of a stretch, and after a frame it did not encode.
    afresh: bool,
    /// Frames the outside encoder gave nothing for, which went as ADPCM.
    pub fell_back: u32,
    /// Bytes of encoded sound made, for the log.
    pub bytes: u32,
    /// The most frames a block is given before it is closed; 0 for as many as fit. Set while a
    /// phone is taking blocks as they are made, so that what is said reaches it soon.
    most: u32,
    /// Frames kept and frames let go, for the log.
    pub kept: u32,
    pub quiet: u32,
    /// Whether frames come with a mark (`mark`, or by `mark_by_loudness`), and the marks of
    /// the frames the gate still holds, the newest in bit 0.
    loud: Option<Loud>,
    marking: bool,
    marks_held: u32,
    /// Frames kept that came with a mark, and those of them marked the wearer's, for the log.
    pub marks_kept: u32,
    pub marks_own: u32,
}

impl Pipeline {
    pub const fn new(boot: u32) -> Self {
        Self {
            gate: Gate::new(),
            codec: Adpcm::new(),
            writer: Writer::new(),
            boot,
            gap: true,
            keeping: false,
            afresh: true,
            fell_back: 0,
            bytes: 0,
            most: 0,
            kept: 0,
            quiet: 0,
            loud: None,
            marking: false,
            marks_held: 0,
            marks_kept: 0,
            marks_own: 0,
        }
    }

    /// From here on each frame is marked by how loud it is at the microphone (`Loud`), and
    /// blocks carry `FLAG_MARKS`. It costs nothing: the gate has the frame's power already.
    pub fn mark_by_loudness(&mut self) {
        self.loud = Some(Loud::new());
    }

    /// Whether the last frame put in was marked.
    pub fn last_marked(&self) -> bool {
        self.marking && self.marks_held & 1 != 0
    }

    /// Before each frame is put in, for marks made elsewhere (the tests' own): whether the
    /// wearer was speaking in it. Blocks then carry `FLAG_MARKS`. `None` (or never calling
    /// this, nor `mark_by_loudness`) is a frame without a mark, and blocks as they once were.
    pub fn mark(&mut self, own: Option<bool>) {
        self.marking = own.is_some();
        self.marks_held = (self.marks_held << 1) | (own == Some(true)) as u32;
    }

    /// How many frames were taken for speech since the start, and how loud the last frame put
    /// in was at the microphone (before the gain): its RMS around its own mean. For the log.
    pub fn heard(&self) -> u32 {
        self.gate.heard
    }

    /// How many times the gate has opened since the start. For the log.
    pub fn opened(&self) -> u32 {
        self.gate.opened
    }

    pub fn last_rms(&self) -> u32 {
        self.gate.power.isqrt() as u32 / GAIN as u32
    }

    /// Capture starts again after a stop: what the gate held is from before, and the next block
    /// says there is a gap.
    pub fn restart(&mut self) {
        // The count of openings is for the log and goes on.
        let opened = self.gate.opened;
        self.gate = Gate::new();
        self.gate.opened = opened;
        self.codec = Adpcm::new();
        self.gap = true;
        self.keeping = false;
        self.afresh = true;
        self.marks_held = 0;
        if self.loud.is_some() {
            self.loud = Some(Loud::new());
        }
    }

    /// A ring that is full writes over its oldest block; the phone sees that in the ring's own
    /// numbers (its oldest block moves on, `lost` rises), not in a block's flags.
    fn finish(&mut self, ring: &mut Ring, early: bool) {
        if !self.writer.is_empty() {
            ring.push(self.writer.close(early));
        }
    }

    /// One frame, encoded as ADPCM. See `push_with`.
    pub fn push(&mut self, frame: &mut [i16; FRAME], at_ms: u32, ring: &mut Ring) -> u32 {
        self.push_with(frame, at_ms, ring, None)
    }

    /// Close blocks after `frames` frames (a phone is listening as it is said), or only when
    /// they are full (`None`: nobody is, and a block is best a full one).
    pub fn limit(&mut self, frames: Option<u32>) {
        self.most = frames.unwrap_or(0);
    }

    /// Whether a frame put in now would be encoded (it is speech, or near it), so that the one
    /// who calls can tell how much work the next frames are.
    pub fn keeping(&self) -> bool {
        self.keeping
    }

    /// One frame recorded at `at_ms` (the glasses' clock at its first sample), as the microphone
    /// gave it. `frame` is used as working space. With `coder` the frame is encoded by it (codec
    /// 2) and without it, or if it gives nothing, as ADPCM. Returns how many blocks were finished.
    pub fn push_with(&mut self, frame: &mut [i16; FRAME], at_ms: u32, ring: &mut Ring, coder: Option<Coder>) -> u32 {
        let before = ring.head();
        for sample in frame.iter_mut() {
            *sample = (*sample as i32 * GAIN).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        }
        // What comes out was recorded 360 ms before what went in.
        let out_ms = at_ms.wrapping_sub(HOLD_FRAMES as u32 * FRAME_MS);
        let out = self.gate.push(frame);
        if let Some(loud) = &mut self.loud {
            // The frame that went in, not the one that came out: its mark waits with it.
            let on = loud.frame(self.gate.power.isqrt() as u32 / GAIN as u32);
            self.marking = true;
            self.marks_held = (self.marks_held << 1) | on as u32;
        }
        match out {
            Some(true) => {
                self.kept += 1;
                self.keeping = true;
                let mut encoded = [0u8; PACKET_MOST];
                let (mut len, mut started) = (0, false);
                if let Some(coder) = coder {
                    len = coder(self.afresh, frame, &mut encoded).min(PACKET_MOST);
                    started = self.afresh && len != 0;
                    // What it did not encode it did not hear: it starts afresh when it is next used.
                    self.afresh = len == 0;
                    self.fell_back += (len == 0) as u32;
                } else {
                    // Not asked: it has not heard this frame, and starts afresh when next used.
                    self.afresh = true;
                }
                let codec = if len == 0 { CODEC_ADPCM } else { CODEC_OPUS };
                if len == 0 {
                    len = ADPCM_FRAME;
                    self.codec.encode(frame, (&mut encoded[..ADPCM_FRAME]).try_into().unwrap());
                }
                // Where the encoder starts afresh a block starts, so that the block can say so.
                // A block either says whose speech each of its frames is or does not.
                let marked = self.writer.bytes[20] & FLAG_MARKS != 0;
                if !self.writer.is_empty()
                    && (self.writer.codec() != codec
                        || started
                        || !self.writer.fits(len)
                        || marked != self.marking
                        || (marked && self.writer.frames >= MARK_FRAMES))
                {
                    self.finish(ring, false);
                }
                if self.writer.is_empty() {
                    let gap = if core::mem::take(&mut self.gap) { FLAG_GAP } else { 0 };
                    let fresh = if started || codec == CODEC_ADPCM { FLAG_FRESH } else { 0 };
                    let marks = if self.marking { FLAG_MARKS } else { 0 };
                    self.writer.open(codec, self.boot, ring.head(), out_ms, gap | fresh | marks);
                }
                self.bytes = self.bytes.wrapping_add(len as u32);
                self.writer.frame(&encoded[..len]);
                if self.marking {
                    // The frame that came out went in `HOLD_FRAMES` frames ago; so did its mark.
                    let own = self.marks_held & (1 << HOLD_FRAMES) != 0;
                    self.marks_kept += 1;
                    self.marks_own += own as u32;
                    if own {
                        self.writer.mark_last();
                    }
                }
                if self.most != 0 && self.writer.frames >= self.most {
                    self.finish(ring, false);
                }
            }
            Some(false) => {
                self.quiet += 1;
                if core::mem::take(&mut self.keeping) {
                    // The stretch is over: what there is of the block goes now, and the next
                    // stretch is a new start for the encoder (the quiet between is not sent).
                    self.finish(ring, true);
                    self.afresh = true;
                }
            }
            None => {}
        }
        ring.head() - before
    }

    /// Capture stops: what there is of the block goes, and what the gate still holds is let go.
    pub fn stop(&mut self, ring: &mut Ring) {
        self.finish(ring, true);
        self.restart();
    }
}

/// What the glasses say about the stream when asked.
#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    /// What the phone last asked for.
    pub want: bool,
    /// Whether sound is being captured now.
    pub capturing: bool,
    /// Why not, if it is wanted and is not: a word for the phone.
    pub why: &'static str,
    pub boot: u32,
    pub now_ms: u32,
    pub tail: u32,
    pub head: u32,
    pub lost: u32,
    /// Times the microphone's FIFO overflowed.
    pub overruns: u32,
    /// The codec frames are encoded with now (1 ADPCM, 2 Opus).
    pub codec: u8,
    /// Whether blocks are sent to the phone as they are made, without its asking for each.
    pub push: bool,
    /// Thousandths of the processor spent reading the microphone, and encoding.
    pub reader: u32,
    pub encoder: u32,
}

impl Status {
    /// The answer to a status or control request.
    pub fn write(&self, json: &mut impl core::fmt::Write) {
        let _ = write!(json, "{{\"ok\":1,\"want\":{},\"cap\":{}", self.want as u8, self.capturing as u8);
        if self.want && !self.capturing && !self.why.is_empty() {
            let _ = write!(json, ",\"why\":\"{}\"", self.why);
        }
        if self.push {
            let _ = json.write_str(",\"push\":1");
        }
        let _ = write!(
            json,
            ",\"boot\":{},\"now\":{},\"tail\":{},\"head\":{},\"lost\":{},\"over\":{},\"codec\":{},\"rd\":{},\"enc\":{}}}",
            self.boot,
            self.now_ms,
            self.tail,
            self.head,
            // Counts for a person to read: held to six digits so the answer always fits.
            self.lost.min(999_999),
            self.overruns.min(999_999),
            self.codec,
            self.reader.min(1000),
            self.encoder.min(1000)
        );
    }
}

/// Answer a read: free what the phone says it has (if it is talking about this start of the
/// glasses), then give bytes of the block it asks for. Returns how many bytes went into `data`.
pub fn answer_read(
    ring: &mut Ring,
    our_boot: u32,
    capturing: bool,
    (boot, ack, seq, off): (u32, u32, u32, u32),
    json: &mut impl core::fmt::Write,
    data: &mut [u8],
) -> usize {
    let (seq, off) = if boot == our_boot {
        ring.ack(ack);
        (seq, off)
    } else {
        (ring.tail(), 0)
    };
    let (seq, off, size) = ring.read(seq, off, data);
    let _ = write!(
        json,
        "{{\"ok\":1,\"boot\":{},\"seq\":{},\"off\":{},\"size\":{},\"tail\":{},\"head\":{},\"cap\":{}}}",
        our_boot,
        seq,
        off,
        size,
        ring.tail(),
        ring.head(),
        capturing as u8
    );
    size
}

/// The RNLink business number of a pushed piece.
pub const PUSH_BUSINESS: u8 = 0xF4;
/// What a pushed piece starts with: which piece of its block it is, the block's number, and
/// how many bytes the block is as sent.
pub const PUSH_HEADER: usize = 7;
/// Blocks sent beyond what the phone has said it has, at most: a phone that stops taking them
/// stops the sending.
pub const PUSH_WINDOW: u32 = 32;
/// A block is closed after this many frames (240 ms) while a phone takes blocks as they are made.
pub const LIVE_FRAMES: u32 = 12;

/// How many bytes a block is as sent: its header and frames, then its last four bytes; the
/// filling between is left out. 0 if it is not a block.
pub fn packed_len(block: &[u8]) -> usize {
    if block.len() != BLOCK {
        return 0;
    }
    let used = u16::from_le_bytes([block[FRAMES_END], block[FRAMES_END + 1]]) as usize;
    if used > FRAMES_END - FRAMES_AT { 0 } else { FRAMES_AT + used + 4 }
}

/// A block as it was sent, made whole again. `None` if it is not one, whole and with a good check.
pub fn unpack(packed: &[u8]) -> Option<[u8; BLOCK]> {
    if packed.len() < FRAMES_AT + 4 || packed.len() > BLOCK {
        return None;
    }
    let body = packed.len() - 4;
    let mut block = [0xFFu8; BLOCK];
    block[..body].copy_from_slice(&packed[..body]);
    block[FRAMES_END..].copy_from_slice(&packed[body..]);
    (packed_len(&block) == packed.len() && header(&block).is_some()).then_some(block)
}

/// Sends finished blocks to the phone without its asking: oldest first, each in pieces that
/// fit one notification, never more than `PUSH_WINDOW` blocks past what the phone has said it
/// has. What it has not acknowledged when the link drops is sent again from the start.
pub struct Pusher {
    /// The block being sent, the next piece of it, and the piece size it is being sent in.
    next: u32,
    piece: u32,
    chunk: usize,
    /// The connection it is sent on.
    link: u32,
    /// For the log: pieces, their bytes, and whole blocks sent.
    pub pieces: u32,
    pub bytes: u32,
    pub blocks: u32,
}

impl Pusher {
    pub const fn new() -> Self {
        Self { next: 0, piece: 0, chunk: 0, link: 0, pieces: 0, bytes: 0, blocks: 0 }
    }

    /// The link came up, or the phone asked to be sent blocks: start from the oldest it has not got.
    pub fn restart(&mut self) {
        self.next = 0;
        self.piece = 0;
    }

    /// Said before each round: which connection there is now. On another one, what was on its way over the last is not
    /// known to have arrived and is sent again, however short the time without one.
    pub fn on_link(&mut self, link: u32) {
        if self.link != link {
            self.link = link;
            self.restart();
        }
    }

    /// Whether every finished block has been sent.
    pub fn caught_up(&self, ring: &Ring) -> bool {
        self.next >= ring.head()
    }

    /// The next piece to send, into `out` (as long as one notification's payload). Returns its
    /// length, or 0 if there is nothing to send now. Call `sent` once it is on its way.
    pub fn piece(&mut self, ring: &Ring, out: &mut [u8]) -> usize {
        if out.len() < PUSH_HEADER + 16 {
            return 0;
        }
        let chunk = out.len() - PUSH_HEADER;
        if self.next < ring.tail() {
            // The phone has it, or it was written over.
            (self.next, self.piece) = (ring.tail(), 0);
        }
        if self.piece != 0 && chunk != self.chunk {
            // The link's packet size changed in the middle of a block: the block again.
            self.piece = 0;
        }
        self.chunk = chunk;
        if self.next >= ring.head() || self.next - ring.tail() >= PUSH_WINDOW {
            return 0;
        }
        let mut block = [0u8; BLOCK];
        ring.read(self.next, 0, &mut block);
        let total = packed_len(&block);
        let off = self.piece as usize * chunk;
        if total == 0 || off >= total || self.piece > 255 {
            // Not a block (it never is): pass over it.
            (self.next, self.piece) = (self.next + 1, 0);
            return 0;
        }
        let size = chunk.min(total - off);
        out[0] = self.piece as u8;
        out[1..5].copy_from_slice(&self.next.to_le_bytes());
        out[5..7].copy_from_slice(&(total as u16).to_le_bytes());
        // The block as sent is its start and, after what is used of it, its last four bytes.
        let body = total - 4;
        for (at, byte) in out[PUSH_HEADER..PUSH_HEADER + size].iter_mut().enumerate() {
            let from = off + at;
            *byte = if from < body { block[from] } else { block[FRAMES_END + from - body] };
        }
        PUSH_HEADER + size
    }

    /// The piece `piece` last gave is on its way.
    pub fn sent(&mut self, ring: &Ring, len: usize) {
        self.pieces += 1;
        self.bytes = self.bytes.wrapping_add(len as u32);
        self.piece += 1;
        let mut block = [0u8; BLOCK];
        ring.read(self.next, 0, &mut block);
        if self.piece as usize * self.chunk >= packed_len(&block) {
            (self.next, self.piece) = (self.next + 1, 0);
            self.blocks += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::boxed::Box;
    use std::vec;
    use std::vec::Vec;

    fn tone(at: usize, amplitude: f64) -> [i16; FRAME] {
        core::array::from_fn(|i| {
            let t = (at * FRAME + i) as f64 / 16_000.0;
            (amplitude * (2.0 * core::f64::consts::PI * 440.0 * t).sin()) as i16
        })
    }

    fn hiss(at: usize, size: i32) -> [i16; FRAME] {
        let mut x = (at as u32).wrapping_mul(2_654_435_761).wrapping_add(12_345);
        core::array::from_fn(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (((x >> 16) as i32 % (2 * size + 1)) - size) as i16
        })
    }

    fn ring(blocks: usize, first: u32) -> Ring {
        Ring::new(Box::leak(vec![0u8; blocks * BLOCK].into_boxed_slice()), first)
    }

    #[test]
    fn the_check_is_the_xmodem_one() {
        assert_eq!(crc16(b"123456789"), 0x31C3);
        assert_eq!(crc16(b""), 0);
    }

    #[test]
    fn a_frame_decodes_on_its_own_close_to_what_went_in() {
        let mut codec = Adpcm::new();
        let mut worst = 0f64;
        for at in 0..50 {
            let pcm = tone(at, 8000.0);
            let mut frame = [0u8; ADPCM_FRAME];
            let before = codec;
            codec.encode(&pcm, &mut frame);
            assert_eq!((i16::from_le_bytes([frame[0], frame[1]]), frame[2], frame[3]), (before.predictor, before.index, 0));
            let mut back = [0i16; FRAME];
            assert!(Adpcm::decode(&frame, &mut back));
            if at >= 2 {
                let (mut signal, mut noise) = (0f64, 0f64);
                for (a, b) in pcm.iter().zip(back.iter()) {
                    signal += (*a as f64).powi(2);
                    noise += (*a as f64 - *b as f64).powi(2);
                }
                worst = worst.max(noise / signal);
            }
        }
        // Better than 20 dB once the step has found the level.
        assert!(worst < 0.01, "noise to signal {worst}");
        assert!(!Adpcm::decode(&[0u8; 10], &mut [0; FRAME]));
        let mut bad = [0u8; ADPCM_FRAME];
        bad[2] = 89;
        assert!(!Adpcm::decode(&bad, &mut [0; FRAME]));
    }

    #[test]
    fn the_loudest_and_the_fastest_input_stays_inside_sixteen_bits() {
        let mut codec = Adpcm::new();
        let pcm: [i16; FRAME] = core::array::from_fn(|i| if i % 2 == 0 { i16::MAX } else { i16::MIN });
        let mut frame = [0u8; ADPCM_FRAME];
        for _ in 0..20 {
            codec.encode(&pcm, &mut frame);
            assert!(codec.index <= 88);
            assert!(Adpcm::decode(&frame, &mut [0; FRAME]));
        }
    }

    #[test]
    fn quiet_is_let_go_and_speech_is_kept_with_what_came_just_before_and_after() {
        let mut gate = Gate::new();
        let mut out = Vec::new();
        // 2 s of the microphone's quiet, 1 s of something at ten times that, 4 s of quiet.
        for at in 0..350usize {
            // As the gate sees them, after the gain: quiet at an RMS of about 70, talk at 1,700.
            let mut frame = if (100..150).contains(&at) { tone(at, 2400.0) } else { hiss(at, 120) };
            out.push(gate.push(&mut frame));
        }
        assert!(out[..HOLD_FRAMES].iter().all(|kept| kept.is_none()));
        // What comes out at `at` went in at `at - 15`.
        let kept: Vec<usize> =
            out.iter().enumerate().filter(|(_, kept)| **kept == Some(true)).map(|(at, _)| at - HOLD_FRAMES).collect();
        assert_eq!(*kept.first().unwrap(), 100 - LEAD_FRAMES, "300 ms before the first speech");
        assert_eq!(*kept.last().unwrap(), 149 + TAIL_FRAMES as usize, "1.5 s after the last");
        assert_eq!(kept.len(), LEAD_FRAMES + 50 + TAIL_FRAMES as usize);
    }

    #[test]
    fn normal_talk_at_this_microphone_is_kept_and_its_quiet_is_not() {
        // The levels the glasses' own clips show: quiet at an RMS of 5 to 9, talk from 30 up.
        let mut ring = ring(64, 0);
        let mut pipeline = Pipeline::new(1);
        for at in 0..500usize {
            let mut frame = if (200..300).contains(&at) { tone(at, 45.0) } else { hiss(at, 12) };
            pipeline.push(&mut frame, at as u32 * FRAME_MS, &mut ring);
        }
        // The hundred frames of talk (an RMS of 32), the 300 ms before and the 1.5 s after.
        assert_eq!(pipeline.kept, 100 + LEAD_FRAMES as u32 + TAIL_FRAMES);
        // Too loud for sixteen bits after the gain: held at the largest, not wrapped round.
        let mut loud = [i16::MAX; FRAME];
        loud[1] = i16::MIN;
        let mut gate_only = Pipeline::new(1);
        // The first frames after a start are let go as silence (the microphone's bang).
        for at in 0..9usize {
            let mut bang = [i16::MAX; FRAME];
            gate_only.push(&mut bang, at as u32 * FRAME_MS, &mut ring);
        }
        assert!(gate_only.gate.held[..8].iter().all(|frame| frame.iter().all(|sample| *sample == 0)));
        gate_only.push(&mut loud, 9 * FRAME_MS, &mut ring);
        assert_eq!((gate_only.gate.held[9][0], gate_only.gate.held[9][1]), (i16::MAX, i16::MIN));
    }

    #[test]
    fn knocks_and_ticks_open_nothing_and_someone_talking_far_off_still_does() {
        // Glasses in a drawer: the microphone's own noise (an RMS near 4), and every two seconds
        // a knock as loud as the loudest seen there (1,980), one frame long, then two, then three
        // with a frame of quiet in the middle. (All as the gate sees them, eight times louder.)
        let mut gate = Gate::new();
        let mut kept = 0;
        for at in 0..3000usize {
            let knock = match (at / 100) % 3 {
                0 => at % 100 == 50,
                1 => (50..52).contains(&(at % 100)),
                _ => [50, 51, 53].contains(&(at % 100)),
            };
            let mut frame = if knock { hiss(at, 27_000) } else { hiss(at, 55) };
            kept += (gate.push(&mut frame) == Some(true)) as usize;
        }
        assert_eq!((gate.opened, kept), (0, 0));
        // Someone across a table (an RMS of 30 at the microphone), in syllables of 100 ms with
        // 100 ms between: open from 300 ms before the first to 1.5 s after the last.
        let mut out = Vec::new();
        for at in 3000..3400usize {
            let said = (3100..3200).contains(&at) && (at / 5) % 2 == 0;
            let mut frame = if said { hiss(at, 415) } else { hiss(at, 55) };
            out.push(gate.push(&mut frame) == Some(true));
        }
        assert_eq!(gate.opened, 1);
        let first = out.iter().position(|kept| *kept).unwrap() + 3000 - HOLD_FRAMES;
        let last = out.iter().rposition(|kept| *kept).unwrap() + 3000 - HOLD_FRAMES;
        assert_eq!((first, last), (3100 - LEAD_FRAMES, 3194 + TAIL_FRAMES as usize));
    }

    #[test]
    fn a_steady_noise_is_let_go_once_the_room_has_risen_to_it_and_the_start_is_never_speech() {
        let mut gate = Gate::new();
        // A loud start (the microphone settling), then a steady hum well above the floor.
        let mut last = None;
        let mut kept = 0;
        for at in 0..3000usize {
            let mut frame = if at < 5 { tone(at, 6000.0) } else { hiss(at, 400) };
            last = gate.push(&mut frame);
            kept += (last == Some(true)) as usize;
        }
        assert_eq!(last, Some(false));
        assert_eq!(kept, 0, "a level that never changes is the room");
    }

    /// Dieci secondi per volta, di solo rumore o con qualcuno che parla: quanti fotogrammi su cento passano.
    fn passes(noise_rms: f64, voice_rms: f64) -> (u32, u32) {
        let mut gate = Gate::new();
        let (mut kept, mut all) = ([0u32; 2], [0u32; 2]);
        for at in 0..6_000usize {
            let talking = at / 500 % 2 == 1;
            // Una strada: il rumore va su e giù di un decibel e mezzo ogni pochi secondi.
            let wobble = 1.0 + 0.17 * (at as f64 / 40.0).sin();
            let noise = hiss(at, (noise_rms * wobble * 3f64.sqrt()) as i32);
            // Quattro sillabe al secondo, con le pause fra una e l'altra.
            let loud = [0.5, 1.0, 1.2, 1.0, 0.8, 0.5, 0.2, 0.0, 0.0, 0.1, 0.4, 0.9][at % 12];
            let voice = tone(at, voice_rms * 2f64.sqrt() * loud);
            let mut frame: [i16; FRAME] = core::array::from_fn(|i| {
                let sound = noise[i] as i32 + if talking { voice[i] as i32 } else { 0 };
                (sound * GAIN).clamp(-32_768, 32_767) as i16
            });
            let was = at.wrapping_sub(HOLD_FRAMES);
            // Il primo giro è il microfono che si assesta; il secondo e mezzo di coda non conta come silenzio.
            if let (Some(out), true) = (gate.push(&mut frame), at > 1_000 && was % 500 >= 110) {
                all[was / 500 % 2] += 1;
                kept[was / 500 % 2] += out as u32;
            }
        }
        (kept[0] * 100 / all[0], kept[1] * 100 / all[1])
    }

    #[test]
    fn in_a_loud_place_the_wearer_is_heard_whole_and_the_noise_alone_is_still_let_go() {
        // The room of the first evening on the glasses: 250 at the microphone, and someone speaking over it.
        for (noise, voice) in [(5.0, 60.0), (15.0, 60.0), (30.0, 90.0), (60.0, 140.0), (100.0, 220.0), (200.0, 400.0), (250.0, 470.0)] {
            let (quiet, talk) = passes(noise, voice);
            assert!(talk >= 98, "noise {noise}, voice {voice}: {talk} % of the talk");
            // I 300 ms prima di ogni frase sono quattro fotogrammi su cento.
            assert!(quiet <= 4, "noise {noise}: {quiet} % of the noise");
        }
    }

    #[test]
    fn the_wearer_is_loud_and_someone_across_the_table_is_not() {
        let mut loud = Loud::new();
        // Quiet; one loud frame (a knock); someone else, with a peak; the wearer, with a gap
        // of 120 ms between syllables; then quiet again.
        let rms = |at: u32| match at {
            10 => 4000,
            20..40 => 30 + (at % 4) * 25,
            50..60 | 66..80 => 200 + (at % 5) * 60,
            60..66 => 12,
            _ => 8,
        };
        let marked: Vec<u32> = (0..120).filter(|at| loud.frame(rms(*at))).collect();
        // From the wearer's second frame, through the gap, to the ninth quiet frame after.
        assert_eq!(marked, (51..89).collect::<Vec<u32>>());
        // The lines themselves: 150 is loud, 149 is not; 90 keeps it, 89 lets it go.
        let mut loud = Loud::new();
        assert!(!loud.frame(149) && !loud.frame(150) && loud.frame(150));
        assert!((0..30).all(|_| loud.frame(90)));
        assert_eq!((0..12).filter(|_| loud.frame(89)).count(), 9);
    }

    #[test]
    fn levels_give_back_the_rms_most_frames_were_at() {
        let mut levels = Levels::new();
        assert_eq!((levels.frames(), levels.percentile(50)), (0, 0));
        for n in 0..100u32 {
            levels.add(if n < 60 { 30 } else if n < 95 { 300 } else { 20_000 });
        }
        assert_eq!(levels.frames(), 100);
        // The bottom of the step each lies in: steps are a sixth apart (1.5 dB).
        let (median, high, top) = (levels.percentile(50), levels.percentile(90), levels.percentile(100));
        assert!((26..=30).contains(&median) && (256..=300).contains(&high) && (16_000..=20_000).contains(&top), "{median} {high} {top}");
        for rms in [0, 1, 2, 90, 150, 32_768, u32::MAX] {
            let mut one = Levels::new();
            one.add(rms);
            let back = one.percentile(50);
            assert!(back <= rms && (back as u64 * 5 >= rms.min(46_340) as u64 * 4), "{rms} came back {back}");
        }
    }

    #[test]
    fn frames_are_marked_by_loudness_as_they_go_in() {
        let mut ring = ring(16, 0);
        let mut pipeline = Pipeline::new(7);
        pipeline.mark_by_loudness();
        let mut said = Vec::new();
        for at in 0..200usize {
            // A voice across the table from 50 (an RMS of about 50 at the microphone), the
            // wearer from 70 to 90 (about 350).
            let mut frame = if (70..90).contains(&at) { tone(at, 500.0) } else if (50..70).contains(&at) { tone(at, 70.0) } else { hiss(at, 20) };
            pipeline.push(&mut frame, at as u32 * FRAME_MS, &mut ring);
            if pipeline.last_marked() {
                said.push(at as u32);
            }
        }
        assert_eq!(said, (71..99).collect::<Vec<u32>>());
        let mut found = Vec::new();
        for seq in ring.tail()..ring.head() {
            let mut block = [0u8; BLOCK];
            ring.read(seq, 0, &mut block);
            let (head, bits) = (header(&block).unwrap(), marks(&block).expect("every block says"));
            found.extend((0..frames(&block).count() as u32).filter(|n| bits & (1 << n) != 0).map(|n| head.t0_ms / FRAME_MS + n));
        }
        // The marks in the blocks are the same frames, by the frames' own times.
        assert_eq!(found, said);
        assert_eq!((pipeline.marks_kept, pipeline.marks_own), (pipeline.kept, 28));
    }

    #[test]
    fn marks_ride_with_their_frames_through_the_gate() {
        // The same sound twice: without marks, and with the frames 60 to 69 marked.
        let run = |marking: bool| {
            let mut ring = ring(16, 0);
            let mut pipeline = Pipeline::new(7);
            for at in 0..200usize {
                let mut frame = if (50..90).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
                if marking {
                    pipeline.mark(Some((60..70).contains(&at)));
                }
                pipeline.push(&mut frame, at as u32 * FRAME_MS, &mut ring);
            }
            let mut blocks = Vec::new();
            for seq in ring.tail()..ring.head() {
                let mut block = [0u8; BLOCK];
                assert_eq!(ring.read(seq, 0, &mut block).2, BLOCK);
                blocks.push(block);
            }
            (blocks, pipeline.marks_kept, pipeline.marks_own)
        };
        let (plain, kept, _) = run(false);
        assert_eq!(kept, 0);
        for block in &plain {
            assert_eq!(marks(block), None);
            assert_eq!(header(block).unwrap().flags & FLAG_MARKS, 0);
            assert!(block[16..20].iter().chain(&block[21..24]).all(|byte| *byte == 0), "as blocks have always been");
        }
        let (marked, kept, own) = run(true);
        assert_eq!((kept, own), (130, 10));
        assert_eq!(marked.len(), plain.len());
        let mut found = Vec::new();
        for (block, before) in marked.iter().zip(&plain) {
            let head = header(block).unwrap();
            // The sound is the same, frame for frame: whoever does not know the flag loses nothing.
            assert!(frames(block).eq(frames(before)));
            assert_eq!((head.t0_ms, head.used, head.flags), {
                let b = header(before).unwrap();
                (b.t0_ms, b.used, b.flags | FLAG_MARKS)
            });
            let bits = marks(block).unwrap();
            for n in 0..frames(block).count() {
                if bits & (1 << n) != 0 {
                    found.push(head.t0_ms / FRAME_MS + n as u32);
                }
            }
            assert_eq!(bits >> frames(block).count(), 0);
        }
        // The frames' own times (a kept frame's time is when it was recorded).
        assert_eq!(found, (60..70).collect::<Vec<u32>>());
    }

    #[test]
    fn a_block_of_small_frames_stops_where_its_marks_do() {
        let mut ring = ring(16, 0);
        let mut pipeline = Pipeline::new(7);
        // An encoder from outside that gives ten bytes a frame: 183 would fit a block.
        let mut tiny = |_: bool, _: &[i16; FRAME], out: &mut [u8; PACKET_MOST]| {
            out[..10].fill(0x55);
            10
        };
        for at in 0..200usize {
            let mut frame = if (20..120).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.mark(Some(at % 2 == 0));
            pipeline.push_with(&mut frame, at as u32 * FRAME_MS, &mut ring, Some(&mut tiny));
        }
        let mut most = 0;
        for seq in ring.tail()..ring.head() {
            let mut block = [0u8; BLOCK];
            ring.read(seq, 0, &mut block);
            let count = frames(&block).count();
            most = most.max(count);
            assert!(count <= MARK_FRAMES as usize);
            let (head, bits) = (header(&block).unwrap(), marks(&block).unwrap());
            for n in 0..count as u32 {
                assert_eq!(bits & (1 << n) != 0, (head.t0_ms / FRAME_MS + n) % 2 == 0, "block {seq} frame {n}");
            }
        }
        assert_eq!(most, MARK_FRAMES as usize);
    }

    #[test]
    fn a_block_says_what_it_is_and_its_frames_come_back_out() {
        let mut ring = ring(8, 40);
        let mut pipeline = Pipeline::new(0xB007_1D00);
        let mut finished = 0;
        let mut source = Vec::new();
        for at in 0..200usize {
            let mut frame = if (50..90).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
            source.push(frame);
            finished += pipeline.push(&mut frame, 10_000 + at as u32 * FRAME_MS, &mut ring);
        }
        // 15 + 40 + 75 frames kept, 12 to a block: ten full blocks and one closed early... but the
        // ring holds eight, so the first three were written over.
        assert_eq!(finished, 11);
        assert_eq!((ring.tail(), ring.head(), ring.lost), (43, 51, 3));
        let mut block = [0u8; BLOCK];
        let mut decoded = 0;
        for seq in ring.tail()..ring.head() {
            let mut at = 0;
            while at < BLOCK {
                let (got_seq, got_off, size) = ring.read(seq, at as u32, &mut block[at..(at + 480).min(BLOCK)]);
                assert_eq!((got_seq, got_off as usize), (seq, at));
                at += size;
            }
            let head = header(&block).expect("a whole block with a good check");
            assert_eq!((head.codec, head.boot, head.seq), (CODEC_ADPCM, 0xB007_1D00, seq));
            // The first kept frame went in at frame 35 (300 ms before the tone); block n starts 12 n later.
            let first_frame = 35 + 12 * (seq - 40) as usize;
            assert_eq!(head.t0_ms, 10_000 + first_frame as u32 * FRAME_MS);
            assert_eq!(head.flags & FLAG_EARLY != 0, seq == 50);
            assert_eq!(head.flags & FLAG_GAP != 0, seq == 40, "only the first block of a capture says gap");
            assert!(head.flags & FLAG_FRESH != 0, "every ADPCM block stands alone");
            for (n, frame) in frames(&block).enumerate() {
                let mut pcm = [0i16; FRAME];
                assert!(Adpcm::decode(frame.expect("sound, not a silence run"), &mut pcm));
                // What comes back is what went in, made louder.
                let want = source[first_frame + n].map(|sample| sample as f64 * GAIN as f64);
                let noise: f64 = want.iter().zip(pcm.iter()).map(|(a, b)| (*a - *b as f64).powi(2)).sum();
                let signal: f64 = want.iter().map(|a| a.powi(2)).sum();
                if (52..90).contains(&(first_frame + n)) {
                    assert!(noise < 0.02 * signal, "frame {} noise {noise} signal {signal}", first_frame + n);
                }
                decoded += 1;
            }
        }
        assert_eq!(decoded, 130 - 36, "every frame of the eight blocks still held");
        // A changed byte is not a block.
        block[100] ^= 1;
        assert!(header(&block).is_none());
    }

    #[test]
    fn the_ring_gives_blocks_up_only_when_told_and_answers_for_what_it_no_longer_has() {
        let mut ring = ring(4, 0);
        let mut block = [0u8; BLOCK];
        for seq in 0..6u8 {
            block.fill(seq);
            assert_eq!(ring.push(&block), seq >= 4);
        }
        assert_eq!((ring.tail(), ring.head(), ring.lost), (2, 6, 2));
        let mut out = [0u8; 480];
        // Gone: answered with the oldest held, from its start.
        assert_eq!(ring.read(0, 1000, &mut out), (2, 0, 480));
        assert!(out.iter().all(|byte| *byte == 2));
        // The end of a block is shorter than what was asked for.
        assert_eq!(ring.read(5, 1920, &mut out), (5, 1920, 128));
        assert_eq!(ring.read(5, 2048, &mut out), (5, 2048, 0));
        // Not finished yet: nothing.
        assert_eq!(ring.read(6, 0, &mut out), (6, 0, 0));
        assert_eq!(ring.read(900, 7, &mut out), (6, 0, 0));
        // An acknowledgement frees, never un-frees, and never passes the head.
        ring.ack(4);
        assert_eq!(ring.tail(), 4);
        ring.ack(1);
        assert_eq!(ring.tail(), 4);
        ring.ack(99);
        assert_eq!((ring.tail(), ring.head()), (6, 6));
        assert!(!ring.push(&block));
        assert_eq!((ring.tail(), ring.head(), ring.lost), (6, 7, 2));
    }

    #[test]
    fn the_answers_fit_the_space_they_are_given_and_a_stranger_is_started_from_the_oldest_block() {
        let status = Status {
            want: true,
            capturing: false,
            why: "blocked",
            boot: u32::MAX,
            now_ms: u32::MAX,
            tail: u32::MAX,
            head: u32::MAX,
            lost: u32::MAX,
            overruns: u32::MAX,
            codec: CODEC_OPUS,
            push: true,
            reader: 5000,
            encoder: 1000,
        };
        let mut json = std::string::String::new();
        status.write(&mut json);
        assert!(json.len() <= 192, "{} bytes: {json}", json.len());
        assert!(json.starts_with("{\"ok\":1,\"want\":1,\"cap\":0,\"why\":\"blocked\",\"push\":1,\"boot\":4294967295,"));
        assert!(json.ends_with(",\"codec\":2,\"rd\":1000,\"enc\":1000}"));

        let mut ring = ring(4, 10);
        let mut block = [0u8; BLOCK];
        for seq in 10..13u8 {
            block.fill(seq);
            ring.push(&block);
        }
        let mut data = [0u8; 480];
        // Another start of the glasses in the phone's memory: nothing is freed, the oldest is given.
        let mut json = std::string::String::new();
        assert_eq!(answer_read(&mut ring, 7, true, (6, 12, 12, 100), &mut json, &mut data), 480);
        assert_eq!(json, "{\"ok\":1,\"boot\":7,\"seq\":10,\"off\":0,\"size\":480,\"tail\":10,\"head\":13,\"cap\":1}");
        // This start: freed up to the acknowledgement, and the block asked for.
        let mut json = std::string::String::new();
        assert_eq!(answer_read(&mut ring, 7, false, (7, 12, 12, 2000), &mut json, &mut data), 48);
        assert_eq!(json, "{\"ok\":1,\"boot\":7,\"seq\":12,\"off\":2000,\"size\":48,\"tail\":12,\"head\":13,\"cap\":0}");
        assert!(data[..48].iter().all(|byte| *byte == 12));
        let mut json = std::string::String::new();
        assert_eq!(answer_read(&mut ring, 7, false, (7, 13, 13, 0), &mut json, &mut data), 0);
        assert!(json.len() <= 192 && json.contains("\"seq\":13,\"off\":0,\"size\":0,\"tail\":13,\"head\":13"));
    }

    #[test]
    fn a_stop_sends_what_there_is_and_the_next_start_says_gap() {
        let mut ring = ring(8, 0);
        let mut pipeline = Pipeline::new(7);
        for at in 0..40usize {
            let mut frame = if at >= 20 { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.push(&mut frame, at as u32 * FRAME_MS, &mut ring);
        }
        // Speech began at frame 20 (minus the lead, minus the settling frames that are never kept):
        // the frames out so far are in a block that is not full.
        let before = ring.head();
        pipeline.stop(&mut ring);
        assert_eq!(ring.head(), before + 1);
        let mut block = [0u8; BLOCK];
        ring.read(before, 0, &mut block);
        let head = header(&block).unwrap();
        assert!(head.flags & FLAG_EARLY != 0);
        for at in 0..60usize {
            let mut frame = if at >= 20 { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.push(&mut frame, 100_000 + at as u32 * FRAME_MS, &mut ring);
        }
        ring.read(before + 1, 0, &mut block);
        let head = header(&block).unwrap();
        assert!(head.flags & FLAG_GAP != 0);
        assert!(head.t0_ms >= 100_000);
    }

    /// A stand-in for the outside encoder: 60 bytes a frame, the first of which says whether
    /// it was told to start afresh, the second which frame of its own this is.
    fn stand_in(refuse: core::ops::Range<u32>) -> impl FnMut(bool, &[i16; FRAME], &mut [u8; PACKET_MOST]) -> usize {
        let (mut calls, mut made) = (0u32, 0u8);
        move |afresh, _frame, out| {
            calls += 1;
            if refuse.contains(&calls) {
                return 0;
            }
            if afresh {
                made = 0;
            }
            out[0] = afresh as u8;
            out[1] = made;
            made = made.wrapping_add(1);
            60
        }
    }

    fn blocks_of(ring: &Ring) -> Vec<(Header, Vec<Vec<u8>>)> {
        (ring.tail()..ring.head())
            .map(|seq| {
                let mut block = [0u8; BLOCK];
                assert_eq!(ring.read(seq, 0, &mut block), (seq, 0, BLOCK));
                let frames = frames(&block).map(|frame| frame.unwrap().to_vec()).collect();
                (header(&block).unwrap(), frames)
            })
            .collect()
    }

    #[test]
    fn the_other_encoder_fills_blocks_of_its_own_and_starts_afresh_with_each_stretch() {
        let mut ring = ring(16, 0);
        let mut pipeline = Pipeline::new(9);
        let mut coder = stand_in(0..0);
        // Two stretches of speech with quiet between: 15 + 40 + 75 = 130 frames each.
        for at in 0..500usize {
            let speech = (50..90).contains(&at) || (300..340).contains(&at);
            let mut frame = if speech { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.push_with(&mut frame, at as u32 * FRAME_MS, &mut ring, Some(&mut coder));
        }
        let blocks = blocks_of(&ring);
        // 61 bytes a frame with its length: 33 to a block, so 33 + 33 + 33 + 31 for a stretch.
        let sizes: Vec<usize> = blocks.iter().map(|(_, frames)| frames.len()).collect();
        assert_eq!(sizes, [33, 33, 33, 31, 33, 33, 33, 31]);
        assert_eq!(pipeline.fell_back, 0);
        assert_eq!(pipeline.bytes, 260 * 60);
        let mut expected = 0u8;
        for (n, (head, frames)) in blocks.iter().enumerate() {
            assert_eq!(head.codec, CODEC_OPUS);
            let first_of_stretch = n % 4 == 0;
            assert_eq!(head.flags & FLAG_FRESH != 0, first_of_stretch, "block {n}");
            assert_eq!(head.flags & FLAG_EARLY != 0, n % 4 == 3, "block {n}");
            if first_of_stretch {
                expected = 0;
            }
            for (at, frame) in frames.iter().enumerate() {
                assert_eq!(frame.len(), 60);
                assert_eq!(frame[0] == 1, first_of_stretch && at == 0, "told to start afresh only at a stretch's start");
                assert_eq!(frame[1], expected, "the encoder carries on from block to block");
                expected = expected.wrapping_add(1);
            }
        }
        // The second stretch's first block starts 300 ms before its speech.
        assert_eq!(blocks[4].0.t0_ms, 285 * FRAME_MS);
    }

    #[test]
    fn a_frame_the_other_encoder_gives_nothing_for_goes_as_adpcm_in_a_block_of_its_own() {
        let mut ring = ring(16, 0);
        let mut pipeline = Pipeline::new(9);
        // Its 11th to 13th frames are refused.
        let mut coder = stand_in(11..14);
        let mut source = Vec::new();
        for at in 0..200usize {
            let mut frame = if (50..90).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
            source.push(frame);
            pipeline.push_with(&mut frame, at as u32 * FRAME_MS, &mut ring, Some(&mut coder));
        }
        let blocks = blocks_of(&ring);
        let what: Vec<(u8, usize, bool)> =
            blocks.iter().map(|(head, frames)| (head.codec, frames.len(), head.flags & FLAG_FRESH != 0)).collect();
        assert_eq!(
            what,
            [
                (CODEC_OPUS, 10, true),
                (CODEC_ADPCM, 3, true),
                (CODEC_OPUS, 33, true),
                (CODEC_OPUS, 33, false),
                (CODEC_OPUS, 33, false),
                (CODEC_OPUS, 18, false)
            ]
        );
        assert_eq!(pipeline.fell_back, 3);
        // Nothing is missing: the times run on, and the ADPCM frames are the sound of their place.
        assert_eq!(blocks[1].0.t0_ms, (35 + 10) * FRAME_MS);
        assert_eq!(blocks[2].0.t0_ms, (35 + 13) * FRAME_MS);
        let mut pcm = [0i16; FRAME];
        assert!(Adpcm::decode(&blocks[1].1[2], &mut pcm));
        let want = source[35 + 12].map(|sample| sample as i32 * GAIN);
        let noise: f64 = want.iter().zip(pcm.iter()).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum();
        let signal: f64 = want.iter().map(|a| (*a as f64).powi(2)).sum();
        assert!(noise < 0.05 * signal + 1e6, "noise {noise} signal {signal}");
        // It came back told to start afresh, and its block says so.
        assert_eq!((blocks[2].1[0][0], blocks[2].1[0][1]), (1, 0));
    }

    /// What a phone does with pushed pieces: piece 0 starts a block, the rest must follow in order.
    fn take_pushed(pusher: &mut Pusher, ring: &Ring, room: usize, most: usize) -> Vec<[u8; BLOCK]> {
        let mut got = Vec::new();
        let mut partial: Option<(u32, usize, Vec<u8>)> = None;
        let mut out = vec![0u8; room];
        for _ in 0..most {
            let len = pusher.piece(ring, &mut out);
            if len == 0 {
                break;
            }
            pusher.sent(ring, len);
            let (index, seq) = (out[0], u32::from_le_bytes(out[1..5].try_into().unwrap()));
            let total = u16::from_le_bytes([out[5], out[6]]) as usize;
            if index == 0 {
                partial = Some((seq, total, Vec::new()));
            }
            let (of, total, bytes) = partial.as_mut().expect("a first piece came first");
            assert_eq!((*of, bytes.len()), (seq, index as usize * (room - PUSH_HEADER)));
            bytes.extend_from_slice(&out[PUSH_HEADER..len]);
            if bytes.len() == *total {
                got.push(unpack(bytes).expect("a whole block with a good check"));
                partial = None;
            }
        }
        got
    }

    #[test]
    fn blocks_are_pushed_whole_without_their_filling_and_only_so_far_past_what_the_phone_has() {
        let mut ring = ring(512, 5);
        let mut pipeline = Pipeline::new(3);
        let mut coder = stand_in(0..0);
        // A phone is listening: blocks of twelve frames. 130 frames kept: ten of 12 and one of 10.
        pipeline.limit(Some(LIVE_FRAMES));
        for at in 0..200usize {
            let mut frame = if (50..90).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.push_with(&mut frame, at as u32 * FRAME_MS, &mut ring, Some(&mut coder));
        }
        assert_eq!((ring.tail(), ring.head()), (5, 16));
        let mut pusher = Pusher::new();
        let got = take_pushed(&mut pusher, &ring, 234, 1000);
        assert_eq!(got.len(), 11);
        assert!(pusher.caught_up(&ring));
        for (n, block) in got.iter().enumerate() {
            let mut held = [0u8; BLOCK];
            ring.read(5 + n as u32, 0, &mut held);
            assert_eq!(block, &held, "block {n} came as it is held");
        }
        // Twelve frames of 61 bytes, 24 of header and 4 at the end: 760 bytes in four pieces.
        assert_eq!(packed_len(&got[0]), 24 + 12 * 61 + 4);
        assert_eq!((pusher.pieces, pusher.blocks), (10 * 4 + 3, 11));
        assert_eq!(pusher.bytes as usize, 10 * 760 + (24 + 10 * 61 + 4) + 43 * PUSH_HEADER);

        // With nobody listening blocks are full, and a phone far behind is sent 32 and no more
        // until it says it has some.
        pipeline.limit(None);
        for at in 0..3000usize {
            let mut frame = tone(at, 3000.0 + (at % 7) as f64 * 500.0);
            pipeline.push_with(&mut frame, 100_000 + at as u32 * FRAME_MS, &mut ring, None);
        }
        ring.ack(16);
        let got = take_pushed(&mut pusher, &ring, 234, 10_000);
        assert_eq!(got.len() as u32, PUSH_WINDOW);
        assert_eq!(header(&got[31]).unwrap().seq, 16 + 31);
        assert_eq!(pusher.piece(&ring, &mut [0u8; 234]), 0);
        ring.ack(20);
        assert_eq!(take_pushed(&mut pusher, &ring, 234, 10_000).len(), 4);
        // A full ADPCM block is 2,008 bytes as sent: nine pieces of at most 227.
        assert_eq!(packed_len(&got[0]), 24 + 12 * 165 + 4);
    }

    #[test]
    fn after_a_dropped_link_or_a_change_of_packet_size_the_block_is_sent_again_from_its_start() {
        let mut ring = ring(16, 0);
        let mut pipeline = Pipeline::new(3);
        for at in 0..200usize {
            let mut frame = if (50..90).contains(&at) { tone(at, 3000.0) } else { hiss(at, 20) };
            pipeline.push(&mut frame, at as u32 * FRAME_MS, &mut ring);
        }
        let mut pusher = Pusher::new();
        // Three pieces of the first block, then the link drops.
        let mut out = [0u8; 234];
        for _ in 0..3 {
            let len = pusher.piece(&ring, &mut out);
            pusher.sent(&ring, len);
        }
        pusher.restart();
        assert_eq!(pusher.piece(&ring, &mut out), 234);
        assert_eq!((out[0], u32::from_le_bytes(out[1..5].try_into().unwrap())), (0, 0));
        pusher.sent(&ring, 234);
        // The packet size changes in the middle: piece 0 again, in the new size.
        let mut small = [0u8; 30];
        assert_eq!(pusher.piece(&ring, &mut small), 30);
        assert_eq!(small[0], 0);
        let got = take_pushed(&mut pusher, &ring, 30, 100_000);
        assert_eq!(got.len(), 11);
        let mut held = [0u8; BLOCK];
        ring.read(10, 0, &mut held);
        // What the phone has is not sent again.
        ring.ack(11);
        pusher.restart();
        assert_eq!(pusher.piece(&ring, &mut out), 0);
        // A changed or cut packed block is not a block.
        let total = packed_len(&held);
        let mut packed = held[..total - 4].to_vec();
        packed.extend_from_slice(&held[BLOCK - 4..]);
        assert!(unpack(&packed) == Some(held));
        assert!(unpack(&packed[..total - 1]).is_none());
        packed[40] ^= 1;
        assert!(unpack(&packed).is_none());
    }
}
