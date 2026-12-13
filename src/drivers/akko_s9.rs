//! Akko Verge S9 Ultra headset on its 2.4 GHz receiver (36EB:1087).
//!
//! The receiver exposes a vendor HID collection (008C:0001, 64 byte input/output
//! reports). Akko Sound Studio reads the headset battery with command 0x12/0x01:
//!
//!   request: 02 12 01 00 ... 71 12
//!   reply:   02 12 01 SS LL ... CRC (SS = power state, LL = percentage on battery)
//!
//! The last two bytes store the checksum of the first 62 bytes, high byte first.
//! Only the battery query is sent.
use crate::device::{DeviceKind, DeviceStatus, PollContext};
use crate::hid::{HidColl, HidDev};

const VID: u16 = 0x36EB;
const PID: u16 = 0x1087;
const PAGE: u16 = 0x008C;
const USAGE: u16 = 0x0001;
const REPORT_ID: u8 = 0x02;
const LEN: usize = 64;
const COMMAND: u8 = 0x12;
const CHECKSUM_START: usize = LEN - 2;
const REPLY_MS: u64 = 750;

fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0x8005 } else { crc >> 1 };
        }
    }
    crc
}

fn request() -> [u8; LEN] {
    let mut out = [0u8; LEN];
    out[0] = REPORT_ID;
    out[1] = COMMAND;
    out[2] = 0x01;
    let crc = crc16(&out[..CHECKSUM_START]);
    out[CHECKSUM_START..].copy_from_slice(&crc.to_be_bytes());
    out
}

/// Returns `(percentage, charging, full)`, with -1 when the report contains no level.
fn parse(reply: &[u8]) -> Option<(i32, bool, bool)> {
    if reply.len() != LEN || !reply.starts_with(&[REPORT_ID, COMMAND, 0x01]) || reply == request() {
        return None;
    }
    let crc = crc16(&reply[..CHECKSUM_START]);
    if reply[CHECKSUM_START..] != crc.to_be_bytes() {
        return None;
    }
    match reply[3] {
        0 if reply[4] <= 100 => Some((i32::from(reply[4]), false, false)),
        1 => Some((-1, true, false)),
        2 => Some((100, false, true)),
        _ => None,
    }
}

fn collection(c: &HidColl) -> bool {
    c.page() == PAGE && c.usage() == USAGE && c.in_len() as usize == LEN && c.out_len() as usize == LEN
}

pub fn poll(ctx: &mut PollContext) {
    if ctx.is_claimed(VID, PID) {
        return;
    }
    let colls = ctx.find(VID, PID, collection);
    let Some(c) = colls.first() else { return };
    let base = DeviceStatus {
        key: "akko:s9:1087".into(),
        name: "Akko Verge S9 Ultra".into(),
        kind: DeviceKind::Headset,
        via: "2.4 GHz receiver".into(),
        hw: Some((VID, PID)),
        grace_sec: 1800,
        ..Default::default()
    };
    let reading = HidDev::open(c).and_then(|d| d.ask(&request(), REPLY_MS, parse));
    let s = match reading {
        Some((percent, charging, full)) => DeviceStatus { percent, charging, full, ..base },
        None => DeviceStatus { connected: false, ..base },
    };
    ctx.add(s, VID, PID);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_request_uses_the_receivers_checksum_order() {
        let mut expected = [0; LEN];
        expected[..3].copy_from_slice(&[0x02, 0x12, 0x01]);
        expected[62..].copy_from_slice(&[0x71, 0x12]);
        assert_eq!(request(), expected);
    }

    #[test]
    fn parses_a_captured_level_and_rejects_invalid_replies() {
        let mut r = [0; LEN];
        r[..5].copy_from_slice(&[0x02, 0x12, 0x01, 0, 27]);
        r[62..].copy_from_slice(&[0x41, 0xD2]);
        assert_eq!(parse(&r), Some((27, false, false)));
        assert_eq!(parse(&r[..5]), None);
        assert_eq!(parse(&request()), None);
        r[4] = 28;
        assert_eq!(parse(&r), None);
    }

    #[test]
    fn charging_reply_has_no_percentage() {
        let mut r = [0; LEN];
        r[..5].copy_from_slice(&[0x02, 0x12, 0x01, 1, 0]);
        r[62..].copy_from_slice(&[0x3F, 0x2A]);
        assert_eq!(parse(&r), Some((-1, true, false)));
    }
}
