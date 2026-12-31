//! E-book reader sub-app (`CHANNEL_APP = 0xF1`, `APP_TAG_READER = 0x03`) binary messages.
//!
//! Wire envelope on RNLink `Business::NativeAppData (0xF1)`:
//! ```text
//! [version: u8 = 0x01][app_tag: u8 = 0x03][msg_tag: u8][payload...]
//! ```
//!
//! Message tags:
//! - `0x01`: [`BookMeta`] (Phone -> Glasses, max 131 bytes)
//! - `0x02`: [`BookTextChunk`] (Phone -> Glasses, max 373 bytes)
//! - `0x03`: [`ReaderProgress`] (Glasses -> Phone, 13 bytes)
//! - `0x04`: `ReaderMessage::RequestChunk` (Glasses -> Phone, 11 bytes)
//! - `0x05`: `ReaderMessage::Segui` (Phone -> Glasses, 11 bytes)

use heapless::String;

use crate::PROTOCOL_VERSION;
use crate::wire::{ProtoError, Reader, Writer};

/// Sub-app identifier on [`crate::CHANNEL_APP`] (`0xF1`) for E-Book Reader.
pub const APP_TAG_READER: u8 = 0x03;

/// `ReaderMessage` wire tags.
pub const TAG_META: u8 = 0x01;
pub const TAG_CHUNK: u8 = 0x02;
pub const TAG_PROGRESS: u8 = 0x03;
pub const TAG_REQUEST_CHUNK: u8 = 0x04;
pub const TAG_SEGUI: u8 = 0x05;

/// Active book metadata & chapter header (`msg_tag = 0x01`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookMeta {
    pub book_id: u32,
    pub total_bytes: u32,
    pub cur_offset: u32,
    pub title: String<64>,
    pub chapter: String<48>,
    /// Un testo da leggere ad alta voce: scorre da solo, una parola alla volta. Un telefono vecchio non lo manda.
    pub lettura: Option<Lettura>,
}

/// Come scorre un testo da leggere ad alta voce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lettura {
    pub parole_min: u16,
    /// In pixel.
    pub carattere: u8,
    /// Chi lo fa andare avanti. Un telefono vecchio non lo dice: va da solo.
    pub modo: Modo,
}

/// Chi fa andare avanti un testo da leggere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Modo {
    /// Il tempo, al passo chiesto.
    #[default]
    DaSolo = 0,
    /// La rotella.
    AMano = 1,
    /// La voce di chi legge: il telefono la sente e dice a che parola è.
    Voce = 2,
}

impl Modo {
    pub const fn da(n: u8) -> Self {
        match n {
            1 => Self::AMano,
            2 => Self::Voce,
            _ => Self::DaSolo,
        }
    }
}

/// UTF-8 text chunk starting at byte `offset` inside `book_id` (`msg_tag = 0x02`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookTextChunk {
    pub book_id: u32,
    pub offset: u32,
    pub text: String<360>,
}

/// Reading position report from Glasses to Phone (`msg_tag = 0x03`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderProgress {
    pub book_id: u32,
    pub offset: u32,
    pub progress_permille: u16,
}

/// E-book reader message enum (`CHANNEL_APP = 0xF1`, `APP_TAG_READER = 0x03`).
#[allow(clippy::large_enum_variant)] // `no_std` crate without `alloc`; inline fixed-capacity buffers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReaderMessage {
    Meta(BookMeta),
    Chunk(BookTextChunk),
    Progress(ReaderProgress),
    RequestChunk { book_id: u32, offset: u32 },
    /// La voce è arrivata a `offset`: la prossima parola da dire comincia lì.
    Segui { book_id: u32, offset: u32 },
}

impl ReaderMessage {
    /// Encode this message with its full `0xF1` header `[PROTOCOL_VERSION, APP_TAG_READER, msg_tag, ...]`.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, ProtoError> {
        let mut w = Writer::new(out);
        w.write_u8(PROTOCOL_VERSION)?;
        w.write_u8(APP_TAG_READER)?;
        self.encode_body(&mut w)?;
        Ok(w.pos())
    }

    /// Decode a [`ReaderMessage`] from a full `0xF1` payload slice.
    pub fn decode(buf: &[u8]) -> Result<Self, ProtoError> {
        let mut r = Reader::new(buf);
        let ver = r.read_u8()?;
        if ver != PROTOCOL_VERSION {
            return Err(ProtoError::UnsupportedVersion);
        }
        let app_tag = r.read_u8()?;
        if app_tag != APP_TAG_READER {
            return Err(ProtoError::InvalidTag);
        }
        Self::decode_body(&mut r)
    }

    /// Encode only `[msg_tag, payload...]` (used by [`crate::AppPayload`]).
    pub fn encode_body(&self, w: &mut Writer<'_>) -> Result<(), ProtoError> {
        match self {
            Self::Meta(m) => {
                w.write_u8(TAG_META)?;
                w.write_u32(m.book_id)?;
                w.write_u32(m.total_bytes)?;
                w.write_u32(m.cur_offset)?;
                w.write_str(&m.title)?;
                w.write_str(&m.chapter)?;
                if let Some(l) = m.lettura {
                    w.write_u16(l.parole_min)?;
                    w.write_u8(l.carattere)?;
                    w.write_u8(l.modo as u8)?;
                }
            }
            Self::Chunk(c) => {
                w.write_u8(TAG_CHUNK)?;
                w.write_u32(c.book_id)?;
                w.write_u32(c.offset)?;
                w.write_str(&c.text)?;
            }
            Self::Progress(p) => {
                w.write_u8(TAG_PROGRESS)?;
                w.write_u32(p.book_id)?;
                w.write_u32(p.offset)?;
                w.write_u16(p.progress_permille)?;
            }
            Self::RequestChunk { book_id, offset } | Self::Segui { book_id, offset } => {
                w.write_u8(if matches!(self, Self::Segui { .. }) { TAG_SEGUI } else { TAG_REQUEST_CHUNK })?;
                w.write_u32(*book_id)?;
                w.write_u32(*offset)?;
            }
        }
        Ok(())
    }

    /// Decode `[msg_tag, payload...]` after `[version, app_tag]` have been consumed.
    pub fn decode_body(r: &mut Reader<'_>) -> Result<Self, ProtoError> {
        let tag = r.read_u8()?;
        match tag {
            TAG_META => Ok(Self::Meta(BookMeta {
                book_id: r.read_u32()?,
                total_bytes: r.read_u32()?,
                cur_offset: r.read_u32()?,
                title: r.read_str()?,
                chapter: r.read_str()?,
                lettura: if r.is_empty() {
                    None
                } else {
                    Some(Lettura { parole_min: r.read_u16()?, carattere: r.read_u8()?, modo: if r.is_empty() { Modo::DaSolo } else { Modo::da(r.read_u8()?) } })
                },
            })),
            TAG_CHUNK => {
                let (book_id, offset, bytes) = (r.read_u32()?, r.read_u32()?, r.read_bytes()?);
                // Text before what the glasses hold is asked for by byte, which may fall inside a
                // letter: the piece then begins with the next one.
                let cut = bytes.iter().take(3).take_while(|&&b| b & 0xC0 == 0x80).count();
                let text = core::str::from_utf8(&bytes[cut..]).map_err(|_| ProtoError::InvalidUtf8)?;
                let text = String::try_from(text).map_err(|_| ProtoError::BufferTooSmall)?;
                Ok(Self::Chunk(BookTextChunk { book_id, offset: offset.saturating_add(cut as u32), text }))
            }
            TAG_PROGRESS => Ok(Self::Progress(ReaderProgress {
                book_id: r.read_u32()?,
                offset: r.read_u32()?,
                progress_permille: r.read_u16()?,
            })),
            TAG_REQUEST_CHUNK => Ok(Self::RequestChunk {
                book_id: r.read_u32()?,
                offset: r.read_u32()?,
            }),
            TAG_SEGUI => Ok(Self::Segui { book_id: r.read_u32()?, offset: r.read_u32()? }),
            _ => Err(ProtoError::InvalidTag),
        }
    }
}
