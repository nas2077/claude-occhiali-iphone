//! RNLink `B81D` BLE framing codec for RayNeo iO phone companion communication.
//!
//! Wire format verified against `emulator/scripts/rnlink.py`:
//!
//! ```text
//! +-----------+-----------+----------------------------------------+----------+
//! | Magic (2) | LenBE (2) | Body (LenBE bytes, >= 4)               | CRC16(2) |
//! +-----------+-----------+----------------------------------------+----------+
//!                           | SeqBE (2) | Flags (1) | [Ext] | Biz(1) | Payload |
//! ```
//!
//! - **Magic**: `0xAA 0x55` for normal data/command frames; `0x55 0xAA` for ACK frames.
//! - **Body length**: Big-endian `u16`, minimum 4 bytes (`seq + flags + business`).
//! - **Flags**:
//!   - Bit 0 (`0x01`): ACK required (peer responds with `0x55 0xAA` frame for `(seq, business)`).
//!   - Bit 1 (`(flags >> 1) & 1`) and Bits `7:5` (`flags >> 5`): optional extension byte count
//!     inserted between `flags` and `business` (`business_offset = 3 + ((flags >> 1) & 1) + (flags >> 5)`).
//! - **CRC-16**: Big-endian `u16`, CRC-16/XMODEM (poly `0x1021`, init `0x0000`, matching
//!   Python's `binascii.crc_hqx(body, 0)`) computed over `Body`.

/// 16-bit BLE GATT service UUID for RNLink.
pub const SERVICE_UUID_16: u16 = 0xB81D;

/// Phone -> Glasses GATT write characteristic UUID (`EA8B70D5-2BD3-49AB-9C31-9C38B2C3C4F9`).
pub const CHAR_WRITE_UUID: [u8; 16] = [
    0xEA, 0x8B, 0x70, 0xD5, 0x2B, 0xD3, 0x49, 0xAB, 0x9C, 0x31, 0x9C, 0x38, 0xB2, 0xC3, 0xC4, 0xF9,
];

/// Glasses -> Phone GATT notify characteristic UUID (`7DB3E235-3608-41F3-A03C-955FCBD2EA4B`).
pub const CHAR_NOTIFY_UUID: [u8; 16] = [
    0x7D, 0xB3, 0xE2, 0x35, 0x36, 0x08, 0x41, 0xF3, 0xA0, 0x3C, 0x95, 0x5F, 0xCB, 0xD2, 0xEA, 0x4B,
];

/// Frame sync magic for normal data / command frames (`0xAA55`).
pub const MAGIC_DATA: [u8; 2] = [0xAA, 0x55];

/// Frame sync magic for acknowledgment frames (`0x55AA`).
pub const MAGIC_ACK: [u8; 2] = [0x55, 0xAA];

/// Flag bit requesting an ACK frame from the receiver.
pub const FLAG_ACK_REQUIRED: u8 = 0x01;

/// Fixed overhead outside `payload` for a standard frame (`2 magic + 2 len + 4 hdr + 2 crc = 10`).
pub const FRAME_OVERHEAD: usize = 10;

/// Minimum wire size of any valid RNLink frame (`4 header + 4 min body + 2 crc`).
pub const MIN_FRAME_BYTES: usize = 10;

/// RNLink business channel identifiers on the RayNeo iO `B81D` service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Business {
    /// `0x09` — Over-the-air firmware updates.
    Ota,
    /// `0x0D` — Audio control / streaming channel.
    Audio,
    /// `0x0E` — Voice recorder control and Opus audio upload.
    Recorder,
    /// `0x0F` — System management (clock sync, wear state, preview).
    System,
    /// `0x10` — Control & companion registration / pairing (TLV payload).
    Control,
    /// `0x15` — Phone notifications.
    Notification,
    /// `0xF0` — Phone lens page projection / UI sync.
    PhoneLensPage,
    /// `0xF1` — Native app data channel.
    NativeAppData,
    /// `0xF2` — Versioned dashboard miniapp updates.
    AppUpdate,
    /// `0xF3` — Telemetry / glasses status report.
    Telemetry,
    /// Any other / vendor-defined business ID.
    Other(u8),
}

impl Business {
    /// Convert a raw business ID byte into [`Business`].
    #[inline]
    pub const fn from_u8(id: u8) -> Self {
        match id {
            0x09 => Self::Ota,
            0x0D => Self::Audio,
            0x0E => Self::Recorder,
            0x0F => Self::System,
            0x10 => Self::Control,
            0x15 => Self::Notification,
            0xF0 => Self::PhoneLensPage,
            0xF1 => Self::NativeAppData,
            0xF2 => Self::AppUpdate,
            0xF3 => Self::Telemetry,
            other => Self::Other(other),
        }
    }

    /// Convert [`Business`] back into its wire byte ID.
    #[inline]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Ota => 0x09,
            Self::Audio => 0x0D,
            Self::Recorder => 0x0E,
            Self::System => 0x0F,
            Self::Control => 0x10,
            Self::Notification => 0x15,
            Self::PhoneLensPage => 0xF0,
            Self::NativeAppData => 0xF1,
            Self::AppUpdate => 0xF2,
            Self::Telemetry => 0xF3,
            Self::Other(id) => id,
        }
    }
}

/// Errors returned by RNLink encoding and decoding routines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RnLinkError {
    /// Leading two bytes did not match `0xAA55` or `0x55AA`.
    InvalidMagic,
    /// Input buffer does not yet contain a complete frame.
    Incomplete { needed: usize },
    /// Frame body length field is `< 4` or header offset exceeds body length.
    InvalidLength,
    /// CRC-16/XMODEM verification failed.
    CrcMismatch { expected: u16, actual: u16 },
    /// Destination buffer is too small for the encoded output.
    BufferTooSmall,
    /// Payload exceeds the `u16` length encoding limit.
    PayloadTooLarge,
    /// Truncated or invalid TLV field.
    MalformedTlv,
    /// Truncated or invalid protobuf-lite envelope.
    MalformedEnvelope,
}

/// Decoded or to-be-encoded RNLink frame borrowing its payload slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// `true` for `0x55AA` ACK frames, `false` for `0xAA55` data frames.
    pub is_ack: bool,
    /// 16-bit sequence number.
    pub sequence: u16,
    /// Flags byte (bit 0 = [`FLAG_ACK_REQUIRED`]).
    pub flags: u8,
    /// Business channel identifier.
    pub business: Business,
    /// Business payload bytes (after the `business` byte, before CRC-16).
    pub payload: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Construct a standard data frame (`0xAA55`).
    #[inline]
    pub const fn data(
        sequence: u16,
        business: Business,
        ack_required: bool,
        payload: &'a [u8],
    ) -> Self {
        Self {
            is_ack: false,
            sequence,
            flags: if ack_required { FLAG_ACK_REQUIRED } else { 0 },
            business,
            payload,
        }
    }

    /// Construct an acknowledgment frame (`0x55AA`) with empty payload.
    #[inline]
    pub const fn ack(sequence: u16, business: Business) -> Self {
        Self {
            is_ack: true,
            sequence,
            flags: 0,
            business,
            payload: &[],
        }
    }

    /// Returns `true` if the sender requested an ACK frame (`flags & 0x01 != 0`).
    #[inline]
    pub const fn ack_required(&self) -> bool {
        (self.flags & FLAG_ACK_REQUIRED) != 0
    }

    /// Encode this frame into `out`, returning total bytes written.
    #[inline]
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, RnLinkError> {
        encode_frame(self, out)
    }
}

/// Compute CRC-16/XMODEM (polynomial `0x1021`, MSB-first, no final XOR),
/// bit-identical to Python's `binascii.crc_hqx(data, init)`.
pub fn crc16_hqx(data: &[u8], init: u16) -> u16 {
    let mut crc = init;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Encode an [`Frame`] into `out`, returning the total encoded byte count.
pub fn encode_frame(frame: &Frame<'_>, out: &mut [u8]) -> Result<usize, RnLinkError> {
    let ext_len = (((frame.flags >> 1) & 1) + (frame.flags >> 5)) as usize;
    let body_len = 4usize
        .checked_add(ext_len)
        .and_then(|v| v.checked_add(frame.payload.len()))
        .ok_or(RnLinkError::PayloadTooLarge)?;
    if body_len > u16::MAX as usize {
        return Err(RnLinkError::PayloadTooLarge);
    }
    let total_len = body_len + 6;
    if out.len() < total_len {
        return Err(RnLinkError::BufferTooSmall);
    }

    let magic = if frame.is_ack { MAGIC_ACK } else { MAGIC_DATA };
    out[0] = magic[0];
    out[1] = magic[1];
    let len_be = (body_len as u16).to_be_bytes();
    out[2] = len_be[0];
    out[3] = len_be[1];

    // Body starts at index 4
    let seq_be = frame.sequence.to_be_bytes();
    out[4] = seq_be[0];
    out[5] = seq_be[1];
    out[6] = frame.flags;
    for b in &mut out[7..7 + ext_len] {
        *b = 0;
    }
    let biz_idx = 7 + ext_len;
    out[biz_idx] = frame.business.to_u8();
    let payload_start = biz_idx + 1;
    out[payload_start..payload_start + frame.payload.len()].copy_from_slice(frame.payload);

    let crc = crc16_hqx(&out[4..4 + body_len], 0).to_be_bytes();
    out[4 + body_len] = crc[0];
    out[5 + body_len] = crc[1];
    Ok(total_len)
}

/// Convenience helper: encode a normal data frame (`0xAA55`).
#[inline]
pub fn encode_data_frame(
    sequence: u16,
    business: Business,
    ack_required: bool,
    payload: &[u8],
    out: &mut [u8],
) -> Result<usize, RnLinkError> {
    encode_frame(&Frame::data(sequence, business, ack_required, payload), out)
}

/// Convenience helper: encode an ACK frame (`0x55AA`).
#[inline]
pub fn encode_ack_frame(
    sequence: u16,
    business: Business,
    out: &mut [u8],
) -> Result<usize, RnLinkError> {
    encode_frame(&Frame::ack(sequence, business), out)
}

/// Decode and CRC-verify a single RNLink frame from the start of `input`.
///
/// On success, returns `(frame, consumed_bytes)` where `consumed_bytes == body_len + 6`.
pub fn decode_frame(input: &[u8]) -> Result<(Frame<'_>, usize), RnLinkError> {
    if input.len() < 4 {
        return Err(RnLinkError::Incomplete {
            needed: 4 - input.len(),
        });
    }
    let magic = [input[0], input[1]];
    let is_ack = if magic == MAGIC_DATA {
        false
    } else if magic == MAGIC_ACK {
        true
    } else {
        return Err(RnLinkError::InvalidMagic);
    };

    let body_len = u16::from_be_bytes([input[2], input[3]]) as usize;
    if body_len < 4 {
        return Err(RnLinkError::InvalidLength);
    }
    let total_len = body_len + 6;
    if input.len() < total_len {
        return Err(RnLinkError::Incomplete {
            needed: total_len - input.len(),
        });
    }

    let body = &input[4..4 + body_len];
    let expected_crc = u16::from_be_bytes([input[4 + body_len], input[5 + body_len]]);
    let actual_crc = crc16_hqx(body, 0);
    if actual_crc != expected_crc {
        return Err(RnLinkError::CrcMismatch {
            expected: expected_crc,
            actual: actual_crc,
        });
    }

    let sequence = u16::from_be_bytes([body[0], body[1]]);
    let flags = body[2];
    let biz_offset = 3usize + (((flags >> 1) & 1) as usize) + ((flags >> 5) as usize);
    if biz_offset >= body.len() {
        return Err(RnLinkError::InvalidLength);
    }

    let business = Business::from_u8(body[biz_offset]);
    let payload = &body[biz_offset + 1..];

    Ok((
        Frame {
            is_ack,
            sequence,
            flags,
            business,
            payload,
        },
        total_len,
    ))
}

/// Encode a single big-endian RNLink TLV field (`[tag: u8, len: u16 BE, value...]`).
pub fn encode_tlv(tag: u8, value: &[u8], out: &mut [u8]) -> Result<usize, RnLinkError> {
    if value.len() > u16::MAX as usize {
        return Err(RnLinkError::PayloadTooLarge);
    }
    let total = 3 + value.len();
    if out.len() < total {
        return Err(RnLinkError::BufferTooSmall);
    }
    let len_be = (value.len() as u16).to_be_bytes();
    out[0] = tag;
    out[1] = len_be[0];
    out[2] = len_be[1];
    out[3..total].copy_from_slice(value);
    Ok(total)
}

/// Zero-copy iterator over RNLink big-endian TLV fields (`tag: u8, len: u16 BE, value`).
pub struct TlvIter<'a> {
    data: &'a [u8],
    offset: usize,
}

impl<'a> TlvIter<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, offset: 0 }
    }
}

impl<'a> Iterator for TlvIter<'a> {
    type Item = Result<(u8, &'a [u8]), RnLinkError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.offset >= self.data.len() {
            return None;
        }
        if self.offset + 3 > self.data.len() {
            self.offset = self.data.len();
            return Some(Err(RnLinkError::MalformedTlv));
        }
        let tag = self.data[self.offset];
        let size = u16::from_be_bytes([self.data[self.offset + 1], self.data[self.offset + 2]])
            as usize;
        self.offset += 3;
        if self.offset + size > self.data.len() {
            self.offset = self.data.len();
            return Some(Err(RnLinkError::MalformedTlv));
        }
        let val = &self.data[self.offset..self.offset + size];
        self.offset += size;
        Some(Ok((tag, val)))
    }
}

/// Decoded RNLink protobuf-lite business envelope (used by OTA, System, Recorder, Telemetry).
///
/// Wire format: `0x08 0x01 0x10 <kind: varint> 0x1A <meta_len> <meta_json> [0x22 <bin_len> <binary>]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope<'a> {
    pub version: u32,
    pub kind: u32,
    pub meta_json: &'a [u8],
    pub binary: &'a [u8],
}

/// Encode an unsigned 32-bit integer as protobuf base-128 varint.
pub fn encode_varint(mut value: u32, out: &mut [u8]) -> Result<usize, RnLinkError> {
    let mut i = 0usize;
    loop {
        if i >= out.len() {
            return Err(RnLinkError::BufferTooSmall);
        }
        if value < 0x80 {
            out[i] = value as u8;
            return Ok(i + 1);
        }
        out[i] = 0x80 | ((value & 0x7F) as u8);
        value >>= 7;
        i += 1;
    }
}

/// Decode a protobuf base-128 varint from `input`, returning `(value, bytes_consumed)`.
pub fn decode_varint(input: &[u8]) -> Result<(u32, usize), RnLinkError> {
    let mut value = 0u32;
    for (i, &b) in input.iter().take(5).enumerate() {
        value |= ((b & 0x7F) as u32) << (i * 7);
        if b < 0x80 {
            return Ok((value, i + 1));
        }
    }
    Err(RnLinkError::MalformedEnvelope)
}

/// Encode an RNLink protobuf-lite envelope (`kind`, UTF-8 JSON metadata, optional binary blob).
pub fn encode_envelope(
    kind: u32,
    meta_json: &[u8],
    binary: &[u8],
    out: &mut [u8],
) -> Result<usize, RnLinkError> {
    let mut pos = 0usize;
    if out.len() < 3 {
        return Err(RnLinkError::BufferTooSmall);
    }
    // Field 1 (version = 1): 0x08 0x01
    out[pos] = 0x08;
    out[pos + 1] = 0x01;
    // Field 2 (kind): tag 0x10 + varint
    out[pos + 2] = 0x10;
    pos += 3;
    pos += encode_varint(kind, &mut out[pos..])?;

    // Field 3 (meta_json): tag 0x1A + len + bytes
    if pos >= out.len() {
        return Err(RnLinkError::BufferTooSmall);
    }
    out[pos] = 0x1A;
    pos += 1;
    pos += encode_varint(meta_json.len() as u32, &mut out[pos..])?;
    if pos + meta_json.len() > out.len() {
        return Err(RnLinkError::BufferTooSmall);
    }
    out[pos..pos + meta_json.len()].copy_from_slice(meta_json);
    pos += meta_json.len();

    // Field 4 (binary): tag 0x22 + len + bytes
    if pos >= out.len() {
        return Err(RnLinkError::BufferTooSmall);
    }
    out[pos] = 0x22;
    pos += 1;
    pos += encode_varint(binary.len() as u32, &mut out[pos..])?;
    if pos + binary.len() > out.len() {
        return Err(RnLinkError::BufferTooSmall);
    }
    out[pos..pos + binary.len()].copy_from_slice(binary);
    pos += binary.len();

    Ok(pos)
}

/// Decode an RNLink protobuf-lite envelope from a frame's `payload`.
pub fn decode_envelope(payload: &[u8]) -> Result<Envelope<'_>, RnLinkError> {
    let mut version = 1u32;
    let mut kind = 0u32;
    let mut meta_json: Option<&[u8]> = None;
    let mut binary: &[u8] = &[];

    let mut cursor = 0usize;
    while cursor < payload.len() {
        let tag = payload[cursor];
        cursor += 1;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        let (val, used) = decode_varint(&payload[cursor..])?;
        cursor += used;

        match wire_type {
            0 => match field_num {
                1 => version = val,
                2 => kind = val,
                _ => {}
            },
            2 => {
                let len = val as usize;
                // Una differenza, non una somma: sugli occhiali un numero è di 32 bit, e una lunghezza sbagliata di
                // quattro miliardi, sommata, torna piccola e passa.
                if len > payload.len() - cursor {
                    return Err(RnLinkError::MalformedEnvelope);
                }
                let slice = &payload[cursor..cursor + len];
                cursor += len;
                match field_num {
                    3 => meta_json = Some(slice),
                    4 => binary = slice,
                    _ => {}
                }
            }
            _ => return Err(RnLinkError::MalformedEnvelope),
        }
    }

    let meta_json = meta_json.ok_or(RnLinkError::MalformedEnvelope)?;
    Ok(Envelope {
        version,
        kind,
        meta_json,
        binary,
    })
}

/// Streaming reassembly buffer for fragmented BLE GATT writes carrying RNLink frames.
pub struct FrameDecoder<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> FrameDecoder<N> {
    /// Create an empty streaming frame decoder with `N`-byte internal capacity.
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0u8; N],
            len: 0,
        }
    }

    /// Clear all buffered bytes.
    #[inline]
    pub fn reset(&mut self) {
        self.len = 0;
    }

    /// Number of currently buffered unread bytes.
    #[inline]
    pub const fn buffered_len(&self) -> usize {
        self.len
    }

    /// Append a received BLE GATT fragment into the reassembly buffer.
    pub fn push(&mut self, chunk: &[u8]) -> Result<(), RnLinkError> {
        // Un messaggio intero mentre se ne aspettava il resto di un altro: quel resto si è perso, e aspettandolo si
        // terrebbero fermi quelli buoni che arrivano dopo.
        if self.len > 0
            && decode_frame(chunk).is_ok()
            && matches!(decode_frame(&self.buf[..self.len]), Err(RnLinkError::Incomplete { .. }))
        {
            self.len = 0;
        }
        if self.len + chunk.len() > N {
            return Err(RnLinkError::BufferTooSmall);
        }
        self.buf[self.len..self.len + chunk.len()].copy_from_slice(chunk);
        self.len += chunk.len();
        Ok(())
    }

    /// Attempt to parse the next complete, CRC-verified RNLink frame.
    ///
    /// Copies the frame payload into `payload_out` and shifts remaining bytes in
    /// the internal buffer so the caller can repeatedly drain frames in a loop.
    pub fn next_frame<'a>(
        &mut self,
        payload_out: &'a mut [u8],
    ) -> Result<Option<Frame<'a>>, RnLinkError> {
        if self.len < 4 {
            return Ok(None);
        }
        match decode_frame(&self.buf[..self.len]) {
            Ok((frame, consumed)) => {
                if frame.payload.len() > payload_out.len() {
                    // Consume the full oversized frame so streaming callers do not spin
                    // forever on the same bytes and can decode the next valid frame.
                    self.consume(consumed);
                    return Err(RnLinkError::BufferTooSmall);
                }
                let payload_len = frame.payload.len();
                payload_out[..payload_len].copy_from_slice(frame.payload);
                let out_frame = Frame {
                    is_ack: frame.is_ack,
                    sequence: frame.sequence,
                    flags: frame.flags,
                    business: frame.business,
                    payload: &payload_out[..payload_len],
                };
                self.consume(consumed);
                Ok(Some(out_frame))
            }
            Err(RnLinkError::Incomplete { needed }) => {
                if self.len.saturating_add(needed) > N {
                    // Frame header declares more bytes than this decoder can ever buffer;
                    // look for the next one so streaming callers resynchronize cleanly.
                    self.resync();
                    Err(RnLinkError::InvalidLength)
                } else {
                    Ok(None)
                }
            }
            Err(e) => {
                self.resync();
                Err(e)
            }
        }
    }

    /// Quello che comincia qui non è un messaggio: si salta in un colpo dove potrebbe cominciarne un altro. Un byte per
    /// volta ci vorrebbero decine di pacchetti per tornare a capire.
    fn resync(&mut self) {
        let next = (1..self.len).find(|&at| {
            let two = &self.buf[at..self.len.min(at + 2)];
            two == &MAGIC_DATA[..two.len()] || two == &MAGIC_ACK[..two.len()]
        });
        self.consume(next.unwrap_or(self.len));
    }

    fn consume(&mut self, n: usize) {
        if n >= self.len {
            self.len = 0;
        } else {
            self.buf.copy_within(n..self.len, 0);
            self.len -= n;
        }
    }
}

impl<const N: usize> Default for FrameDecoder<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_decoder_recovers_after_oversized_frame() {
        let mut decoder: FrameDecoder<1024> = FrameDecoder::new();

        // Encode a valid RNLink frame whose payload (520 B) exceeds the 512 B decode buffer.
        let oversized_payload = [0xA5u8; 520];
        let mut oversized_wire = [0u8; 540];
        let oversized_len =
            encode_data_frame(1, Business::Telemetry, false, &oversized_payload, &mut oversized_wire)
                .expect("encode oversized frame");
        assert_eq!(oversized_len, 520 + FRAME_OVERHEAD);

        // Encode a normal follow-up frame immediately after the oversized frame.
        let next_payload = b"hello-next";
        let mut next_wire = [0u8; 64];
        let next_len =
            encode_data_frame(42, Business::Telemetry, true, next_payload, &mut next_wire)
                .expect("encode follow-up frame");

        decoder
            .push(&oversized_wire[..oversized_len])
            .expect("push oversized frame");
        decoder
            .push(&next_wire[..next_len])
            .expect("push follow-up frame");

        let mut payload_buf = [0u8; 512];
        let err = decoder.next_frame(&mut payload_buf);
        assert_eq!(err, Err(RnLinkError::BufferTooSmall));
        // Complete oversized frame must have been consumed, leaving only the follow-up frame.
        assert_eq!(decoder.buffered_len(), next_len);

        let frame = decoder
            .next_frame(&mut payload_buf)
            .expect("decode follow-up frame")
            .expect("follow-up frame present");
        assert!(!frame.is_ack);
        assert_eq!(frame.sequence, 42);
        assert!(frame.ack_required());
        assert_eq!(frame.business, Business::Telemetry);
        assert_eq!(frame.payload, next_payload);
        assert_eq!(decoder.buffered_len(), 0);
        assert_eq!(decoder.next_frame(&mut payload_buf), Ok(None));
    }

    #[test]
    fn frame_decoder_resyncs_after_impossible_header_length() {
        let mut decoder: FrameDecoder<1024> = FrameDecoder::new();

        // Corrupt header claiming body_len = 2000 (total 2006 > decoder capacity 1024),
        // followed immediately by a valid frame.
        let corrupt_hdr = [0xAA, 0x55, 0x07, 0xD0];
        let next_payload = b"resync-ok";
        let mut next_wire = [0u8; 64];
        let next_len =
            encode_data_frame(7, Business::System, false, next_payload, &mut next_wire)
                .expect("encode valid frame");

        decoder.push(&corrupt_hdr).expect("push corrupt header");
        decoder.push(&next_wire[..next_len]).expect("push valid frame");

        let mut payload_buf = [0u8; 512];
        let mut decoded_seq = None;
        for _ in 0..8 {
            match decoder.next_frame(&mut payload_buf) {
                Ok(Some(frame)) => {
                    assert_eq!(frame.business, Business::System);
                    assert_eq!(frame.payload, next_payload);
                    decoded_seq = Some(frame.sequence);
                    break;
                }
                Ok(None) => break,
                Err(_) => continue,
            }
        }
        assert_eq!(decoded_seq, Some(7));
        assert_eq!(decoder.buffered_len(), 0);
    }

    #[test]
    fn a_length_of_four_billion_is_refused_wherever_it_stands() {
        for len in [u32::MAX, u32::MAX - 1, u32::MAX - 9, 1 << 31, 0xFFFF_0000] {
            let mut wire = [0u8; 32];
            wire[..4].copy_from_slice(&[0x08, 0x01, 0x10, 0x05]);
            wire[4] = 0x1A;
            let used = encode_varint(len, &mut wire[5..]).unwrap();
            assert_eq!(decode_envelope(&wire[..5 + used + 6]), Err(RnLinkError::MalformedEnvelope), "{len:#x}");
        }
    }

    #[test]
    fn whole_frames_get_through_whatever_is_lost_or_broken_between_them() {
        extern crate std;
        let mut state = 0x9E37_79B9u32;
        let mut n = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 4) as usize % below
        };
        for _ in 0..3_000 {
            let mut decoder: FrameDecoder<1024> = FrameDecoder::new();
            let (mut wanted, mut got) = (std::vec::Vec::new(), std::vec::Vec::new());
            let mut out = [0u8; 512];
            let mut drain = |decoder: &mut FrameDecoder<1024>, got: &mut std::vec::Vec<u16>| {
                for _ in 0..1_024 {
                    match decoder.next_frame(&mut out) {
                        Ok(Some(frame)) => got.push(frame.sequence),
                        Ok(None) => return,
                        Err(_) => {}
                    }
                }
                panic!("the frames never end");
            };
            for sequence in 0..20u16 {
                let payload: std::vec::Vec<u8> = (0..n(500)).map(|_| [0xAA, 0x55, 0x01, n(256) as u8][n(4)]).collect();
                let mut wire = [0u8; 540];
                let len = encode_data_frame(sequence, Business::Telemetry, false, &payload, &mut wire).unwrap();
                let whole = len <= 244;
                let (what, which) = (n(10), n(len.div_ceil(244)));
                let hurt = what < 3;
                for (i, write) in wire[..len].chunks_mut(244).enumerate() {
                    if hurt && i == which {
                        match what {
                            0 => continue,
                            1 => write[n(write.len())] ^= 1 << n(8),
                            // Mozzo.
                            _ => {
                                let _ = decoder.push(&write[..n(write.len())]);
                                drain(&mut decoder, &mut got);
                                continue;
                            }
                        }
                    }
                    if decoder.push(write).is_err() {
                        decoder.reset();
                        let _ = decoder.push(write);
                    }
                    drain(&mut decoder, &mut got);
                }
                if !hurt && whole {
                    wanted.push(sequence);
                    // Arrived in one piece, it is understood at once: nothing broken before it holds it up.
                    assert_eq!(got.last(), Some(&sequence));
                }
            }
            // Sixteen bits of check, tried from hundreds of false beginnings: once in a while one passes.
            got.retain(|&sequence| sequence < 20);
            assert!(got.windows(2).all(|pair| pair[0] < pair[1]), "in order and once: {got:?}");
            assert!(wanted.iter().all(|sequence| got.contains(sequence)));
        }
    }
}
