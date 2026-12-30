//! What the Bluetooth link is running at, and whether a long transfer wants it fast.

use core::fmt::Write;

use heapless::String;

/// How many questions about storage the phone may have in the air at once, now that answers
/// leave faster than they are asked for. Firmware that does not say gets eight.
pub const STORAGE_WINDOW: u32 = 12;

/// What the connection is running at, as the controller reported it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkFacts {
    /// ATT MTU.
    pub mtu: u16,
    /// Connection interval in units of 1.25 ms; 0 when not known.
    pub interval: u16,
    /// Connection events the glasses may skip.
    pub latency: u16,
    /// Supervision timeout in units of 10 ms.
    pub timeout: u16,
    /// Most bytes in one radio packet the glasses send, and how long it may take, microseconds.
    pub tx_octets: u16,
    pub tx_time: u16,
    /// The same for packets the glasses receive.
    pub rx_octets: u16,
    pub rx_time: u16,
    /// Radio speed each way: 1 = 1M, 2 = 2M, 3 = coded; 0 when the controller has not said.
    pub tx_phy: u8,
    pub rx_phy: u8,
    /// How many packets the controller holds for sending.
    pub credits: u16,
}

impl LinkFacts {
    /// What a connection starts with before anything is agreed.
    pub const fn at_connect() -> Self {
        Self {
            mtu: 23,
            interval: 0,
            latency: 0,
            timeout: 0,
            tx_octets: 27,
            tx_time: 328,
            rx_octets: 27,
            rx_time: 328,
            tx_phy: 0,
            rx_phy: 0,
            credits: 0,
        }
    }

    /// The facts as JSON members, with a leading comma: `,"mtu":247,"int":24,...`.
    pub fn write_members<const N: usize>(&self, out: &mut String<N>) {
        let _ = write!(
            out,
            ",\"mtu\":{},\"int\":{},\"lat\":{},\"to\":{},\"txo\":{},\"txt\":{},\"rxo\":{},\"rxt\":{},\"phy\":{},\"rphy\":{},\"pkts\":{}",
            self.mtu,
            self.interval,
            self.latency,
            self.timeout,
            self.tx_octets,
            self.tx_time,
            self.rx_octets,
            self.rx_time,
            self.tx_phy,
            self.rx_phy,
            self.credits
        );
    }
}

/// The name of a radio speed for the log.
pub const fn phy_name(phy: u8) -> &'static str {
    match phy {
        1 => "1M",
        2 => "2M",
        3 => "coded",
        _ => "?",
    }
}

/// The link's facts, and whether the fast connection interval is wanted.
pub struct LinkSpeed {
    facts: LinkFacts,
    /// A long transfer asked for the link to be made fast. Reading it clears it.
    wants_fast: bool,
}

impl Default for LinkSpeed {
    fn default() -> Self {
        Self::new()
    }
}

impl LinkSpeed {
    pub const fn new() -> Self {
        Self { facts: LinkFacts::at_connect(), wants_fast: false }
    }

    /// A new connection: nothing agreed, nothing asked for.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub const fn facts(&self) -> &LinkFacts {
        &self.facts
    }

    pub fn facts_mut(&mut self) -> &mut LinkFacts {
        &mut self.facts
    }

    /// A long transfer is under way (a backup, an update): the link should be fast.
    pub fn busy(&mut self) {
        self.wants_fast = true;
    }

    /// Whether a long transfer has asked for the fast connection interval since this was last
    /// read.
    pub fn take_wants_fast(&mut self) -> bool {
        core::mem::take(&mut self.wants_fast)
    }

    /// Whether the fast interval has been asked for and not yet read.
    pub const fn wants_fast(&self) -> bool {
        self.wants_fast
    }
}
