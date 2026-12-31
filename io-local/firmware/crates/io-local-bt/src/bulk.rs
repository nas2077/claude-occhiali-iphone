//! Bulk data for the phone (recorded audio, mostly), queued by any task and sent by the
//! Bluetooth task behind everything else.
//!
//! A task hands over whole RNLink frames with [`try_send`] or [`send`]. The Bluetooth task takes
//! them a few at a time, after packets from the phone and after dashboard traffic, and sends each
//! as soon as the controller has a buffer free. The queue is short on purpose: a full queue is how
//! a sender learns the radio is the slower one.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;

use crate::gatt::ATT_MAX_MTU;
use crate::rnlink::{Business, FRAME_OVERHEAD};

/// The most payload one frame carries: what fits in one notification at the largest MTU.
pub const FRAME_MAX: usize = ATT_MAX_MTU as usize - 3 - FRAME_OVERHEAD;
/// How many frames wait at most.
pub const QUEUE_DEPTH: usize = 8;

/// Why a frame was not queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkError {
    /// The queue is full: keep the data and offer it again.
    Full,
    /// More than [`FRAME_MAX`] bytes.
    TooLong,
    /// No phone is listening, or a firmware update has the link.
    LinkDown,
}

/// One queued frame.
#[derive(Clone)]
pub struct BulkFrame {
    business: u8,
    len: u8,
    data: [u8; FRAME_MAX],
}

impl BulkFrame {
    fn new(business: Business, payload: &[u8]) -> Result<Self, BulkError> {
        if payload.len() > FRAME_MAX {
            return Err(BulkError::TooLong);
        }
        let mut data = [0u8; FRAME_MAX];
        data[..payload.len()].copy_from_slice(payload);
        Ok(Self { business: business.to_u8(), len: payload.len() as u8, data })
    }

    /// The RNLink business the frame goes out on.
    pub fn business(&self) -> Business {
        Business::from_u8(self.business)
    }

    /// The frame's payload.
    pub fn payload(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

static QUEUE: Channel<CriticalSectionRawMutex, BulkFrame, QUEUE_DEPTH> = Channel::new();
static READY: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static MAX_PAYLOAD: AtomicU32 = AtomicU32::new(0);
static EPOCH: AtomicU32 = AtomicU32::new(0);

/// Whether a phone is connected and listening and no firmware update is running.
pub fn link_ready() -> bool {
    READY.load(Ordering::Relaxed) && !PAUSED.load(Ordering::Relaxed)
}

/// The most payload that goes out as one notification on this connection; 0 with no link.
pub fn max_payload() -> usize {
    if link_ready() { MAX_PAYLOAD.load(Ordering::Relaxed) as usize } else { 0 }
}

/// Changes whenever the phone connects or goes: what was queued before may not have arrived.
pub fn epoch() -> u32 {
    EPOCH.load(Ordering::Relaxed)
}

/// How many more frames fit right now.
pub fn free_slots() -> usize {
    QUEUE.free_capacity()
}

/// Queue a frame without waiting.
pub fn try_send(business: Business, payload: &[u8]) -> Result<(), BulkError> {
    if !link_ready() {
        return Err(BulkError::LinkDown);
    }
    let frame = BulkFrame::new(business, payload)?;
    QUEUE.try_send(frame).map_err(|_| BulkError::Full)
}

/// Queue a frame, waiting for room. Does not wait for a phone: with none it fails at once.
pub async fn send(business: Business, payload: &[u8]) -> Result<(), BulkError> {
    if !link_ready() {
        return Err(BulkError::LinkDown);
    }
    let frame = BulkFrame::new(business, payload)?;
    let before = epoch();
    QUEUE.send(frame).await;
    if epoch() == before { Ok(()) } else { Err(BulkError::LinkDown) }
}

/// Stop or allow sending while a firmware update is received. Queued frames stay queued.
pub fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::Relaxed);
}

/// Whether sending is stopped for a firmware update.
pub fn paused() -> bool {
    PAUSED.load(Ordering::Relaxed)
}

// The rest is the Bluetooth task's side.

/// The link came up or went, or its MTU changed. A change of `ready` empties the queue.
pub(crate) fn set_link(ready: bool, mtu: u16) {
    let payload = (mtu as usize).saturating_sub(3 + FRAME_OVERHEAD).min(FRAME_MAX);
    MAX_PAYLOAD.store(payload as u32, Ordering::Relaxed);
    if READY.swap(ready, Ordering::Relaxed) != ready {
        EPOCH.fetch_add(1, Ordering::Relaxed);
        QUEUE.clear();
    }
}

/// How many frames are waiting.
pub(crate) fn waiting() -> usize {
    QUEUE.len()
}

/// The next frame to send, if one is waiting. It stays in the queue until [`sent`].
pub(crate) fn next() -> Option<BulkFrame> {
    QUEUE.try_peek().ok()
}

/// The frame [`next`] gave has gone.
pub(crate) fn sent() {
    let _ = QUEUE.try_receive();
}

/// Wait until a frame is waiting. Takes nothing, so it can be abandoned at any time.
pub(crate) async fn wait_frame() {
    QUEUE.ready_to_receive().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hci::with_test_lock;

    #[test]
    fn frames_queue_only_with_a_link_and_the_queue_fills() {
        with_test_lock(|| {
            set_link(false, 23);
            set_paused(false);
            assert_eq!(try_send(Business::Other(0xF4), &[1, 2, 3]), Err(BulkError::LinkDown));
            assert_eq!(max_payload(), 0);

            let before = epoch();
            set_link(true, 247);
            assert_ne!(epoch(), before);
            assert_eq!(max_payload(), 234);
            assert_eq!(try_send(Business::Other(0xF4), &[0u8; FRAME_MAX + 1]), Err(BulkError::TooLong));
            for i in 0..QUEUE_DEPTH {
                assert_eq!(try_send(Business::Other(0xF4), &[i as u8; 10]), Ok(()));
            }
            assert_eq!(try_send(Business::Other(0xF4), &[9]), Err(BulkError::Full));
            assert_eq!(free_slots(), 0);

            // In order, and unchanged.
            let first = next().expect("a frame");
            assert_eq!(waiting(), QUEUE_DEPTH, "still there until it has gone");
            sent();
            assert_eq!(first.business(), Business::Other(0xF4));
            assert_eq!(first.payload(), &[0u8; 10]);
            assert_eq!(waiting(), QUEUE_DEPTH - 1);

            // An update pauses sending without losing what waits.
            set_paused(true);
            assert!(!link_ready());
            assert_eq!(try_send(Business::Other(0xF4), &[1]), Err(BulkError::LinkDown));
            assert_eq!(waiting(), QUEUE_DEPTH - 1);
            set_paused(false);

            // The phone goes: the queue is emptied and the count of connections moves on.
            let before = epoch();
            set_link(false, 23);
            assert_ne!(epoch(), before);
            assert_eq!(waiting(), 0);
        });
    }
}
