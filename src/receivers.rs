use crate::{
    battery::{
        Charge, Level, Method,
        Reading::{self, Live},
    },
    hid::Device,
};
use std::sync::atomic::{AtomicU8, Ordering};
fn logi_matches(reply: &[u8], request: &[u8; 20]) -> bool {
    reply.len() == 20 && reply[..4] == request[..4]
}

pub fn logi(d: &Device) -> Option<Reading> {
    // A late reply to a previous lookup must never identify another feature.
    let call = |feature: u8, func: u8, param: u16, tag: u8| {
        let mut msg = [0; 20];
        let [hi, lo] = param.to_be_bytes();
        msg[..6].copy_from_slice(&[0x11, 1, feature, func << 4 | tag, hi, lo]);
        d.query(&msg, |r| logi_matches(r, &msg))
    };
    for (id, f, tag) in [(0x1004, 1, 10), (0x1000, 0, 12)] {
        let i = call(0, 0, id, tag).or_else(|| call(0, 0, id, tag))?[4];
        if i == 0 {
            continue;
        }
        let r = call(i, f, 0, tag + 1)?;
        if (1..=100).contains(&r[4]) {
            let charge = match r[6] {
                0 => Charge::Discharging,
                1 | 2 => Charge::Charging,
                3 => Charge::Full,
                4 if id == 0x1000 => Charge::Charging,
                _ => Charge::Unknown,
            };
            return Some(Live(Level::Percent(r[4]), charge, Method::Receiver));
        }
    }
    None
}

static SEQ: AtomicU8 = AtomicU8::new(0);
fn razer_matches(r: &[u8], seq: u8, op: u8) -> bool {
    r.len() == 64
        && r[0] == 2
        && r[2] == seq
        && r[10] == op
        && r[11] == 1
        && r[12] >= 1
        && r[1..62].iter().fold(0, |v, b| v ^ b) == r[62]
}
pub fn razer(d: &Device) -> Option<Reading> {
    let get = |op| {
        let mut msg = [0u8; 64];
        msg[0] = 2;
        msg[2] = 0x60 | (SEQ.fetch_add(1, Ordering::Relaxed) & 31);
        msg[6] = 4;
        msg[9] = 0x80;
        msg[10] = op;
        msg[62] = msg[..62].iter().fold(0, |v, b| v ^ b);
        d.query(&msg, |r| razer_matches(r, msg[2], op))
            .map(|r| r[13])
    };
    let level = get(0x21)?;
    if level > 100 {
        return None;
    }
    let charge = match get(0x2a) {
        Some(1) => Charge::Charging,
        Some(0) => Charge::Discharging,
        _ => Charge::Unknown,
    };
    Some(Live(Level::Percent(level), charge, Method::Receiver))
}

pub fn evo(d: &Device) -> Option<Reading> {
    let cmd = [0, 8, 0, 7];
    let v = d.query(&cmd, |r| r.len() >= 5 && r[..4] == cmd)?[4];
    (1..=100)
        .contains(&v)
        .then_some(Live(Level::Percent(v), Charge::Unknown, Method::Receiver))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mouse_rejects_late_discovery_and_wrong_function() {
        let mut request = [0; 20];
        request[..4].copy_from_slice(&[0x11, 1, 6, 0x1b]);
        let mut response = request;
        response[4] = 70;
        assert!(logi_matches(&response, &request));
        response[3] = 0x0b;
        assert!(!logi_matches(&response, &request));
        response[..4].copy_from_slice(&[0x11, 1, 0, 0x0a]);
        assert!(!logi_matches(&response, &request));
        assert!(!logi_matches(&[], &request));
    }
    #[test]
    fn headset_rejects_truncated_corrupt_or_unrelated_packets() {
        let mut r = [0; 64];
        r[..14].copy_from_slice(&[2, 2, 0x60, 0, 0, 0, 5, 0, 0x80, 0x80, 0x21, 1, 1, 81]);
        r[62] = r[1..62].iter().fold(0, |v, b| v ^ b);
        assert!(razer_matches(&r, 0x60, 0x21));
        assert!(!razer_matches(&r, 0x61, 0x21));
        assert!(!razer_matches(&r, 0x60, 0x2a));
        assert!(!razer_matches(&r[..13], 0x60, 0x21));
        r[13] ^= 1;
        assert!(!razer_matches(&r, 0x60, 0x21));
    }
}
