//! Pairing with the phone: the Security Manager Protocol, as the responder (the glasses are the
//! peripheral), LE legacy pairing, Just Works.
//!
//! An iPhone only shares its notifications (see [`crate::ancs`]) with an accessory it is bonded
//! to over an encrypted link, so this is what stands between io-local and phone notifications.
//!
//! Nothing here touches the radio. [`Smp`] takes the PDUs and controller events the link layer
//! hands it and says what to send back; [`crate::ble`] does the sending.
//!
//! The bond is kept without storing anything: the long-term key the phone is given is derived
//! from a root key that never leaves the glasses and from the two numbers (EDIV and Rand) the
//! phone presents again whenever it reconnects. All multi-byte values are little-endian, as they
//! are on the air.

/// SMP opcodes.
pub const SMP_PAIRING_REQUEST: u8 = 0x01;
pub const SMP_PAIRING_RESPONSE: u8 = 0x02;
pub const SMP_PAIRING_CONFIRM: u8 = 0x03;
pub const SMP_PAIRING_RANDOM: u8 = 0x04;
pub const SMP_PAIRING_FAILED: u8 = 0x05;
pub const SMP_ENCRYPTION_INFORMATION: u8 = 0x06;
pub const SMP_MASTER_IDENTIFICATION: u8 = 0x07;
pub const SMP_SECURITY_REQUEST: u8 = 0x0B;

/// Pairing Failed reasons.
pub const REASON_CONFIRM_VALUE_FAILED: u8 = 0x04;
pub const REASON_PAIRING_NOT_SUPPORTED: u8 = 0x05;
pub const REASON_ENCRYPTION_KEY_SIZE: u8 = 0x06;
pub const REASON_COMMAND_NOT_SUPPORTED: u8 = 0x07;
pub const REASON_UNSPECIFIED: u8 = 0x08;
pub const REASON_INVALID_PARAMETERS: u8 = 0x0A;

/// AuthReq: bonding, with no man-in-the-middle protection and no Secure Connections, which
/// makes the phone fall back to legacy Just Works.
const AUTH_REQ_BONDING: u8 = 0x01;
const IO_NO_INPUT_NO_OUTPUT: u8 = 0x03;
/// Key distribution: the long-term key and its EDIV and Rand.
const DIST_ENC_KEY: u8 = 0x01;
/// What a phone may hand over: its long-term key, and the key and address that identify it.
const DIST_PHONE_KEYS: u8 = 0x03;

/// How many random bytes one pairing uses: Srand, then the Rand and EDIV of the bond.
pub const RANDOM_NEEDED: usize = 16 + 8 + 2;

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

#[inline]
fn xtime(value: u8) -> u8 {
    (value << 1) ^ if value & 0x80 != 0 { 0x1b } else { 0 }
}

/// AES-128 encryption of one block, in the byte order of FIPS-197.
pub fn aes128_encrypt(key: &[u8; 16], block: &[u8; 16]) -> [u8; 16] {
    let mut round_key = *key;
    let mut state = *block;
    let add = |state: &mut [u8; 16], key: &[u8; 16]| {
        for (byte, k) in state.iter_mut().zip(key) {
            *byte ^= k;
        }
    };
    add(&mut state, &round_key);
    let mut rcon = 1u8;
    for round in 1..=10 {
        for byte in state.iter_mut() {
            *byte = SBOX[*byte as usize];
        }
        // Shift rows: row r of the column-major state turns left by r.
        let old = state;
        for column in 0..4 {
            for row in 0..4 {
                state[column * 4 + row] = old[((column + row) % 4) * 4 + row];
            }
        }
        if round != 10 {
            for column in state.chunks_exact_mut(4) {
                let all = column[0] ^ column[1] ^ column[2] ^ column[3];
                let first = column[0];
                for row in 0..4 {
                    let next = if row == 3 { first } else { column[row + 1] };
                    column[row] ^= all ^ xtime(column[row] ^ next);
                }
            }
        }
        // The next round key.
        let last = [round_key[12], round_key[13], round_key[14], round_key[15]];
        round_key[0] ^= SBOX[last[1] as usize] ^ rcon;
        round_key[1] ^= SBOX[last[2] as usize];
        round_key[2] ^= SBOX[last[3] as usize];
        round_key[3] ^= SBOX[last[0] as usize];
        for at in 4..16 {
            round_key[at] ^= round_key[at - 4];
        }
        rcon = xtime(rcon);
        add(&mut state, &round_key);
    }
    state
}

/// The security function `e`, on little-endian values.
fn e(key: &[u8; 16], data: &[u8; 16]) -> [u8; 16] {
    let mut k = *key;
    let mut d = *data;
    k.reverse();
    d.reverse();
    let mut out = aes128_encrypt(&k, &d);
    out.reverse();
    out
}

/// The confirm value function `c1` (Core spec Vol 3, Part H, 2.2.3). `preq` and `pres` are the
/// Pairing Request and Response as sent, opcode first; `ia` and `ra` are the initiator's and the
/// responder's addresses, `iat` and `rat` their types (0 public, 1 random).
#[allow(clippy::too_many_arguments)]
pub fn c1(
    k: &[u8; 16],
    r: &[u8; 16],
    preq: &[u8; 7],
    pres: &[u8; 7],
    iat: u8,
    ia: &[u8; 6],
    rat: u8,
    ra: &[u8; 6],
) -> [u8; 16] {
    let mut p1 = [0u8; 16];
    p1[0] = iat & 1;
    p1[1] = rat & 1;
    p1[2..9].copy_from_slice(preq);
    p1[9..16].copy_from_slice(pres);
    let mut p2 = [0u8; 16];
    p2[0..6].copy_from_slice(ra);
    p2[6..12].copy_from_slice(ia);
    let mut block = *r;
    for (byte, p) in block.iter_mut().zip(&p1) {
        *byte ^= p;
    }
    let mut block = e(k, &block);
    for (byte, p) in block.iter_mut().zip(&p2) {
        *byte ^= p;
    }
    e(k, &block)
}

/// The key generation function `s1` (Core spec Vol 3, Part H, 2.2.4).
pub fn s1(k: &[u8; 16], r1: &[u8; 16], r2: &[u8; 16]) -> [u8; 16] {
    let mut block = [0u8; 16];
    block[0..8].copy_from_slice(&r2[0..8]);
    block[8..16].copy_from_slice(&r1[0..8]);
    e(k, &block)
}

/// A root key for this pair of glasses, made from data only they hold. `material` is read from
/// the factory record; it never goes over the air and is not the advertised address.
pub fn root_key(material: &[u8]) -> [u8; 16] {
    // A Davies-Meyer chain over the material: each 16 bytes key the cipher once.
    // The word "Orange" is the firmware's old name. It stays: other bytes here would make other
    // keys, and every phone would have to pair again.
    let mut state = *b"Orange bond root";
    for chunk in material.chunks(16) {
        let mut key = [0u8; 16];
        key[..chunk.len()].copy_from_slice(chunk);
        let out = aes128_encrypt(&key, &state);
        for (byte, o) in state.iter_mut().zip(&out) {
            *byte ^= o;
        }
    }
    // And once more keyed by the length, so short and padded inputs differ.
    let mut key = [0x5Au8; 16];
    key[..8].copy_from_slice(&(material.len() as u64).to_le_bytes());
    let out = aes128_encrypt(&key, &state);
    for (byte, o) in state.iter_mut().zip(&out) {
        *byte ^= o;
    }
    state
}

/// The long-term key that goes with `ediv` and `rand`.
pub fn long_term_key(root: &[u8; 16], ediv: u16, rand: &[u8; 8]) -> [u8; 16] {
    // "Orange" stays here for the same reason as in `root_key`.
    let mut block = *b"Orange LTK\0\0\0\0\0\0";
    block[0..8].copy_from_slice(rand);
    block[8..10].copy_from_slice(&ediv.to_le_bytes());
    aes128_encrypt(root, &block)
}

/// What the controller should be told about the key the phone asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyReply {
    /// Encrypt with this key.
    Key([u8; 16]),
    /// There is no such key; the phone will report that pairing was lost.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Nothing in progress.
    Idle,
    /// The response went out; the phone's confirm value is next.
    AwaitConfirm,
    /// Our confirm went out; the phone's random is next.
    AwaitRandom,
    /// Both randoms are known; the phone starts encryption with the short-term key next.
    AwaitEncryption,
}

/// Up to two PDUs to send on the Security Manager channel, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outgoing {
    pdus: [[u8; 17]; 2],
    lens: [u8; 2],
}

impl Outgoing {
    pub const NONE: Self = Self { pdus: [[0; 17]; 2], lens: [0; 2] };

    fn one(pdu: &[u8]) -> Self {
        let mut out = Self::NONE;
        out.push(pdu);
        out
    }

    fn push(&mut self, pdu: &[u8]) {
        let slot = if self.lens[0] == 0 { 0 } else { 1 };
        self.pdus[slot][..pdu.len()].copy_from_slice(pdu);
        self.lens[slot] = pdu.len() as u8;
    }

    pub fn iter(&self) -> impl Iterator<Item = &[u8]> {
        self.pdus.iter().zip(self.lens).filter(|(_, len)| *len > 0).map(|(pdu, len)| &pdu[..len as usize])
    }

    pub fn is_empty(&self) -> bool {
        self.lens[0] == 0
    }
}

/// The pairing state of the one link the glasses have.
pub struct Smp {
    stage: Stage,
    root: [u8; 16],
    /// Our address as advertised (public), and the phone's as it connected.
    own_addr: [u8; 6],
    peer_addr: [u8; 6],
    peer_addr_random: bool,
    preq: [u8; 7],
    pres: [u8; 7],
    peer_confirm: [u8; 16],
    srand: [u8; 16],
    stk: [u8; 16],
    /// Whether the phone asked for our long-term key, and the bond numbers for it.
    distribute: bool,
    ediv: u16,
    rand: [u8; 8],
    random: [u8; RANDOM_NEEDED],
    random_len: usize,
    encrypted: bool,
    /// Set once a bond made in this pairing still has to be handed over, after encryption.
    keys_due: bool,
}

impl Smp {
    pub const fn new() -> Self {
        Self {
            stage: Stage::Idle,
            root: [0; 16],
            own_addr: [0; 6],
            peer_addr: [0; 6],
            peer_addr_random: false,
            preq: [0; 7],
            pres: [0; 7],
            peer_confirm: [0; 16],
            srand: [0; 16],
            stk: [0; 16],
            distribute: false,
            ediv: 0,
            rand: [0; 8],
            random: [0; RANDOM_NEEDED],
            random_len: 0,
            encrypted: false,
            keys_due: false,
        }
    }

    pub fn set_root_key(&mut self, root: [u8; 16]) {
        self.root = root;
    }

    pub fn set_own_address(&mut self, addr: [u8; 6]) {
        self.own_addr = addr;
    }

    /// A phone connected. `addr` is as in the connection event, least significant byte first.
    pub fn connected(&mut self, addr: [u8; 6], random: bool) {
        self.stage = Stage::Idle;
        self.peer_addr = addr;
        self.peer_addr_random = random;
        self.encrypted = false;
        self.keys_due = false;
    }

    pub fn disconnected(&mut self) {
        self.stage = Stage::Idle;
        self.encrypted = false;
        self.keys_due = false;
    }

    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// Random bytes from the controller. Pairing waits until there are enough.
    pub fn add_random(&mut self, bytes: &[u8]) {
        for byte in bytes {
            if self.random_len < RANDOM_NEEDED {
                self.random[self.random_len] = *byte;
                self.random_len += 1;
            }
        }
    }

    /// Whether more random bytes should be asked for.
    pub fn wants_random(&self) -> bool {
        self.random_len < RANDOM_NEEDED
    }

    /// The request that makes the phone pair, or encrypt with the bond it already has.
    pub fn security_request(&self) -> [u8; 2] {
        [SMP_SECURITY_REQUEST, AUTH_REQ_BONDING]
    }

    fn failed(&mut self, reason: u8) -> Outgoing {
        self.stage = Stage::Idle;
        Outgoing::one(&[SMP_PAIRING_FAILED, reason])
    }

    /// A PDU from the phone on the Security Manager channel.
    pub fn on_pdu(&mut self, pdu: &[u8]) -> Outgoing {
        let Some(&code) = pdu.first() else {
            return Outgoing::NONE;
        };
        match code {
            SMP_PAIRING_REQUEST => {
                if pdu.len() != 7 {
                    return self.failed(REASON_INVALID_PARAMETERS);
                }
                if pdu[4] < 16 {
                    return self.failed(REASON_ENCRYPTION_KEY_SIZE);
                }
                if self.wants_random() {
                    // The controller has not handed over its random numbers yet.
                    return self.failed(REASON_UNSPECIFIED);
                }
                self.preq.copy_from_slice(pdu);
                self.distribute = pdu[6] & DIST_ENC_KEY != 0;
                self.pres = [
                    SMP_PAIRING_RESPONSE,
                    IO_NO_INPUT_NO_OUTPUT,
                    0,
                    AUTH_REQ_BONDING,
                    16,
                    // The phone's own keys are taken, though the glasses have no use for them:
                    // an iPhone hangs up as soon as the link is encrypted if they are turned down.
                    pdu[5] & DIST_PHONE_KEYS,
                    pdu[6] & DIST_ENC_KEY,
                ];
                self.srand.copy_from_slice(&self.random[0..16]);
                self.rand.copy_from_slice(&self.random[16..24]);
                self.ediv = u16::from_le_bytes([self.random[24], self.random[25]]);
                // Each pairing needs fresh numbers.
                self.random_len = 0;
                self.stage = Stage::AwaitConfirm;
                Outgoing::one(&self.pres)
            }
            SMP_PAIRING_CONFIRM => {
                if self.stage != Stage::AwaitConfirm || pdu.len() != 17 {
                    return self.failed(REASON_UNSPECIFIED);
                }
                self.peer_confirm.copy_from_slice(&pdu[1..17]);
                let confirm = self.confirm(&self.srand);
                self.stage = Stage::AwaitRandom;
                let mut out = [SMP_PAIRING_CONFIRM; 17];
                out[1..].copy_from_slice(&confirm);
                Outgoing::one(&out)
            }
            SMP_PAIRING_RANDOM => {
                if self.stage != Stage::AwaitRandom || pdu.len() != 17 {
                    return self.failed(REASON_UNSPECIFIED);
                }
                let mut mrand = [0u8; 16];
                mrand.copy_from_slice(&pdu[1..17]);
                if self.confirm(&mrand) != self.peer_confirm {
                    return self.failed(REASON_CONFIRM_VALUE_FAILED);
                }
                self.stk = s1(&[0; 16], &self.srand, &mrand);
                self.stage = Stage::AwaitEncryption;
                let mut out = [SMP_PAIRING_RANDOM; 17];
                out[1..].copy_from_slice(&self.srand);
                Outgoing::one(&out)
            }
            SMP_PAIRING_FAILED => {
                self.stage = Stage::Idle;
                Outgoing::NONE
            }
            // Keys the phone hands over are not needed: the glasses never look a phone up.
            0x06..=0x0A => Outgoing::NONE,
            _ => Outgoing::one(&[SMP_PAIRING_FAILED, REASON_COMMAND_NOT_SUPPORTED]),
        }
    }

    fn confirm(&self, random: &[u8; 16]) -> [u8; 16] {
        c1(
            &[0; 16],
            random,
            &self.preq,
            &self.pres,
            self.peer_addr_random as u8,
            &self.peer_addr,
            0,
            &self.own_addr,
        )
    }

    /// The controller asks for the key that goes with `ediv` and `rand` (both zero while pairing).
    pub fn key_requested(&mut self, ediv: u16, rand: &[u8; 8]) -> KeyReply {
        if ediv == 0 && *rand == [0; 8] {
            if self.stage == Stage::AwaitEncryption {
                self.keys_due = self.distribute;
                return KeyReply::Key(self.stk);
            }
            return KeyReply::None;
        }
        self.keys_due = false;
        KeyReply::Key(long_term_key(&self.root, ediv, rand))
    }

    /// The link's encryption was switched on or off. Returns the bond to hand to the phone, if
    /// this pairing made one.
    pub fn encryption_changed(&mut self, on: bool) -> Outgoing {
        self.encrypted = on;
        self.stage = Stage::Idle;
        if !on || !self.keys_due {
            return Outgoing::NONE;
        }
        self.keys_due = false;
        let mut out = Outgoing::NONE;
        let mut info = [SMP_ENCRYPTION_INFORMATION; 17];
        info[1..].copy_from_slice(&long_term_key(&self.root, self.ediv, &self.rand));
        out.push(&info);
        let mut id = [SMP_MASTER_IDENTIFICATION; 11];
        id[1..3].copy_from_slice(&self.ediv.to_le_bytes());
        id[3..11].copy_from_slice(&self.rand);
        out.push(&id);
        out
    }
}

impl Default for Smp {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex<const N: usize>(text: &str) -> [u8; N] {
        let mut out = [0u8; N];
        for (at, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).unwrap();
        }
        out
    }

    /// A value the specification prints most significant byte first, as it is on the air.
    fn le<const N: usize>(text: &str) -> [u8; N] {
        let mut out = hex::<N>(text);
        out.reverse();
        out
    }

    #[test]
    fn aes_matches_the_standards_example() {
        // FIPS-197 appendix C.1.
        let key = hex::<16>("000102030405060708090a0b0c0d0e0f");
        let plain = hex::<16>("00112233445566778899aabbccddeeff");
        assert_eq!(aes128_encrypt(&key, &plain), hex::<16>("69c4e0d86a7b0430d8cdb78070b4c55a"));
        // FIPS-197 appendix B.
        let key = hex::<16>("2b7e151628aed2a6abf7158809cf4f3c");
        let plain = hex::<16>("3243f6a8885a308d313198a2e0370734");
        assert_eq!(aes128_encrypt(&key, &plain), hex::<16>("3925841d02dc09fbdc118597196a0b32"));
    }

    #[test]
    fn c1_and_s1_match_the_bluetooth_specifications_examples() {
        // Core specification Vol 3, Part H, 2.2.3.
        let confirm = c1(
            &[0; 16],
            &le::<16>("5783D52156AD6F0E6388274EC6702EE0"),
            &le::<7>("07071000000101"),
            &le::<7>("05000800000302"),
            1,
            &le::<6>("A1A2A3A4A5A6"),
            0,
            &le::<6>("B1B2B3B4B5B6"),
        );
        assert_eq!(confirm, le::<16>("1e1e3fef878988ead2a74dc5bef13b86"));
        // 2.2.4.
        let stk = s1(
            &[0; 16],
            &le::<16>("000F0E0D0C0B0A091122334455667788"),
            &le::<16>("010203040506070899AABBCCDDEEFF00"),
        );
        assert_eq!(stk, le::<16>("9a1fe1f0e8b0f49b5b4216ae796da062"));
    }

    /// The phone's half of a pairing, written from the specification and not from the code above.
    struct Phone {
        addr: [u8; 6],
        preq: [u8; 7],
        mrand: [u8; 16],
    }

    impl Phone {
        fn new() -> Self {
            Self {
                addr: le::<6>("5A11223344C6"),
                // KeyboardDisplay, bonding + MITM + Secure Connections, both sides' keys wanted.
                preq: [SMP_PAIRING_REQUEST, 0x04, 0x00, 0x0D, 16, 0x03, 0x03],
                mrand: hex::<16>("0f1e2d3c4b5a69788796a5b4c3d2e1f0"),
            }
        }
    }

    fn glasses() -> Smp {
        let mut smp = Smp::new();
        smp.set_root_key(root_key(b"factory record of one pair of glasses"));
        smp.set_own_address(le::<6>("C0FFEE123456"));
        smp
    }

    /// Runs a whole pairing and returns the bond the phone is left with.
    fn pair(smp: &mut Smp, phone: &Phone, seed: u8) -> (u16, [u8; 8], [u8; 16]) {
        smp.connected(phone.addr, true);
        let random: std::vec::Vec<u8> = (0..RANDOM_NEEDED as u8).map(|n| n.wrapping_mul(37) ^ seed).collect();
        smp.add_random(&random);
        assert!(!smp.wants_random());

        let out = smp.on_pdu(&phone.preq);
        let pres: [u8; 7] = out.iter().next().unwrap().try_into().unwrap();
        assert_eq!(pres, [SMP_PAIRING_RESPONSE, 0x03, 0x00, 0x01, 16, 0x03, 0x01], "Just Works, bonding, our key and the phone's");

        let own = le::<6>("C0FFEE123456");
        let mconfirm = c1(&[0; 16], &phone.mrand, &phone.preq, &pres, 1, &phone.addr, 0, &own);
        let mut pdu = [SMP_PAIRING_CONFIRM; 17];
        pdu[1..].copy_from_slice(&mconfirm);
        let out = smp.on_pdu(&pdu);
        let sconfirm: [u8; 16] = out.iter().next().unwrap()[1..].try_into().unwrap();

        let mut pdu = [SMP_PAIRING_RANDOM; 17];
        pdu[1..].copy_from_slice(&phone.mrand);
        let out = smp.on_pdu(&pdu);
        let reply = out.iter().next().unwrap();
        assert_eq!(reply[0], SMP_PAIRING_RANDOM);
        let srand: [u8; 16] = reply[1..].try_into().unwrap();
        assert_eq!(c1(&[0; 16], &srand, &phone.preq, &pres, 1, &phone.addr, 0, &own), sconfirm, "the glasses kept to their confirm value");

        // The phone encrypts with the short-term key, then is handed the bond.
        let stk = s1(&[0; 16], &srand, &phone.mrand);
        assert_eq!(smp.key_requested(0, &[0; 8]), KeyReply::Key(stk));
        assert!(!smp.is_encrypted());
        let out = smp.encryption_changed(true);
        assert!(smp.is_encrypted());
        let pdus: std::vec::Vec<&[u8]> = out.iter().collect();
        assert_eq!(pdus.len(), 2);
        assert_eq!((pdus[0][0], pdus[0].len()), (SMP_ENCRYPTION_INFORMATION, 17));
        assert_eq!((pdus[1][0], pdus[1].len()), (SMP_MASTER_IDENTIFICATION, 11));
        let ltk: [u8; 16] = pdus[0][1..].try_into().unwrap();
        let ediv = u16::from_le_bytes([pdus[1][1], pdus[1][2]]);
        let rand: [u8; 8] = pdus[1][3..].try_into().unwrap();
        // The phone then hands over its keys, which need no answer.
        for (code, len) in [(0x06u8, 17usize), (0x07, 11), (0x08, 17), (0x09, 8)] {
            let mut key = [0u8; 17];
            key[0] = code;
            assert!(smp.on_pdu(&key[..len]).is_empty());
        }
        (ediv, rand, ltk)
    }

    #[test]
    fn a_phone_pairs_and_its_bond_still_works_after_the_glasses_restart() {
        let phone = Phone::new();
        let mut smp = glasses();
        let (ediv, rand, ltk) = pair(&mut smp, &phone, 0x11);
        assert_ne!(ltk, [0; 16]);

        // Reconnecting: the phone presents the numbers it was given.
        smp.disconnected();
        smp.connected(phone.addr, true);
        assert_eq!(smp.key_requested(ediv, &rand), KeyReply::Key(ltk));
        assert!(smp.encryption_changed(true).is_empty(), "nothing is handed over twice");

        // After a restart nothing is remembered but the root key, and the same key comes back.
        let mut restarted = glasses();
        restarted.connected(phone.addr, true);
        assert_eq!(restarted.key_requested(ediv, &rand), KeyReply::Key(ltk));

        // Other glasses, or other numbers, give another key.
        let mut other = Smp::new();
        other.set_root_key(root_key(b"factory record of another pair of glasses"));
        assert_ne!(other.key_requested(ediv, &rand), KeyReply::Key(ltk));
        assert_ne!(restarted.key_requested(ediv ^ 1, &rand), KeyReply::Key(ltk));
    }

    #[test]
    fn each_pairing_gets_its_own_bond_and_needs_fresh_random_numbers() {
        let phone = Phone::new();
        let mut smp = glasses();
        let first = pair(&mut smp, &phone, 0x11);
        assert!(smp.wants_random(), "the numbers of one pairing are not used for the next");
        smp.disconnected();
        smp.connected(phone.addr, true);
        let out = smp.on_pdu(&phone.preq);
        assert_eq!(out.iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_UNSPECIFIED][..]);
        let second = pair(&mut smp, &phone, 0x77);
        assert_ne!(first, second);
    }

    #[test]
    fn a_wrong_confirm_value_or_a_step_out_of_order_ends_the_pairing() {
        let phone = Phone::new();
        let mut smp = glasses();
        smp.connected(phone.addr, true);
        smp.add_random(&[7; RANDOM_NEEDED]);
        smp.on_pdu(&phone.preq);
        let mut pdu = [SMP_PAIRING_CONFIRM; 17];
        pdu[1..].copy_from_slice(&[0xAB; 16]);
        smp.on_pdu(&pdu);
        let mut pdu = [SMP_PAIRING_RANDOM; 17];
        pdu[1..].copy_from_slice(&phone.mrand);
        assert_eq!(smp.on_pdu(&pdu).iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_CONFIRM_VALUE_FAILED][..]);
        assert_eq!(smp.key_requested(0, &[0; 8]), KeyReply::None, "no key without a finished pairing");

        // A random with no request before it.
        let mut smp = glasses();
        smp.connected(phone.addr, true);
        assert_eq!(smp.on_pdu(&pdu).iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_UNSPECIFIED][..]);
        // A request for a short key, a cut-off request, and something unknown.
        smp.add_random(&[7; RANDOM_NEEDED]);
        let mut short = phone.preq;
        short[4] = 7;
        assert_eq!(smp.on_pdu(&short).iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_ENCRYPTION_KEY_SIZE][..]);
        assert_eq!(smp.on_pdu(&phone.preq[..5]).iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_INVALID_PARAMETERS][..]);
        assert_eq!(smp.on_pdu(&[0x0C, 0]).iter().next().unwrap(), &[SMP_PAIRING_FAILED, REASON_COMMAND_NOT_SUPPORTED][..]);
        assert!(smp.on_pdu(&[]).is_empty());
    }

    #[test]
    fn a_phone_that_wants_no_key_from_the_glasses_is_given_none() {
        let mut phone = Phone::new();
        phone.preq[6] = 0x00;
        let mut smp = glasses();
        smp.connected(phone.addr, false);
        smp.add_random(&[9; RANDOM_NEEDED]);
        let out = smp.on_pdu(&phone.preq);
        assert_eq!(out.iter().next().unwrap()[6], 0);
        let pres: [u8; 7] = out.iter().next().unwrap().try_into().unwrap();
        let own = le::<6>("C0FFEE123456");
        let mut pdu = [SMP_PAIRING_CONFIRM; 17];
        pdu[1..].copy_from_slice(&c1(&[0; 16], &phone.mrand, &phone.preq, &pres, 0, &phone.addr, 0, &own));
        smp.on_pdu(&pdu);
        let mut pdu = [SMP_PAIRING_RANDOM; 17];
        pdu[1..].copy_from_slice(&phone.mrand);
        assert_eq!(smp.on_pdu(&pdu).iter().next().unwrap()[0], SMP_PAIRING_RANDOM);
        assert!(matches!(smp.key_requested(0, &[0; 8]), KeyReply::Key(_)));
        assert!(smp.encryption_changed(true).is_empty());
    }
}
