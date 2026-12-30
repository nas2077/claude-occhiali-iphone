//! RNLink/AA55 framing recovered from the stock Android APK and read-only probes.

pub const MARS_FOTA: u8 = 0x09;

pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

pub fn frame(sequence: u16, business: u8, payload: &[u8]) -> Vec<u8> {
    let body_len = 4 + payload.len();
    let mut body = Vec::with_capacity(body_len);
    body.extend_from_slice(&sequence.to_be_bytes());
    body.push(0);
    body.push(business);
    body.extend_from_slice(payload);

    let mut out = Vec::with_capacity(4 + body.len() + 2);
    out.extend_from_slice(&[0xAA, 0x55]);
    out.extend_from_slice(&(body.len() as u16).to_be_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc16_ccitt(&body).to_be_bytes());
    out
}

pub fn decode_frame(bytes: &[u8]) -> Option<(u16, u8, Vec<u8>)> {
    if bytes.len() < 8 || bytes[0] != 0xAA || bytes[1] != 0x55 {
        return None;
    }
    let body_len = u16::from_be_bytes([bytes[2], bytes[3]]) as usize;
    if body_len < 4 || bytes.len() != body_len + 6 {
        return None;
    }
    let body = &bytes[4..4 + body_len];
    let expected = u16::from_be_bytes([bytes[4 + body_len], bytes[5 + body_len]]);
    if crc16_ccitt(body) != expected {
        return None;
    }
    let sequence = u16::from_be_bytes([body[0], body[1]]);
    let business = body[3];
    Some((sequence, business, body[4..].to_vec()))
}

/// Protobuf envelope used by the read-only MARS_FOTA version query.
pub fn fota_envelope(message_type: u8, trailer: bool) -> Vec<u8> {
    let mut data = vec![0x08, 0x01, 0x10, message_type, 0x1A, 0x02, 0x7B, 0x7D];
    if trailer {
        data.extend_from_slice(&[0x22, 0x00]);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known_vector() {
        assert_eq!(crc16_ccitt(b"123456789"), 0x31C3);
    }

    #[test]
    fn fota_query_matches_stock_probe() {
        let payload = fota_envelope(1, false);
        let packet = frame(0, MARS_FOTA, &payload);
        let expected = [
            0xAA, 0x55, 0x00, 0x0C, 0x00, 0x00, 0x00, 0x09, 0x08, 0x01, 0x10, 0x01,
            0x1A, 0x02, 0x7B, 0x7D, 0xB2, 0x47,
        ];
        assert_eq!(packet, expected);
        let (sequence, business, decoded) = decode_frame(&packet).unwrap();
        assert_eq!(sequence, 0);
        assert_eq!(business, MARS_FOTA);
        assert_eq!(decoded, payload);
    }

    #[test]
    fn rejects_bad_crc() {
        let mut packet = frame(7, MARS_FOTA, &fota_envelope(1, true));
        let last = packet.len() - 1;
        packet[last] ^= 0xFF;
        assert!(decode_frame(&packet).is_none());
    }
}
