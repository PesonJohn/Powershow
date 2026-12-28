//! Only decode native input reports. No output commands, mode changes or
//! feature requests. See docs/v0.4.md for formats and hardware coverage.
use crate::battery::{Charge, Level, Method, Reading, Source};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Controller {
    DualSense,
    DualShock4,
    Switch,
}
impl Controller {
    pub fn identify(vendor: u16, product: u16, page: u16, usage: u16) -> Option<Self> {
        if page != 1 || !matches!(usage, 4 | 5) {
            return None;
        }
        match (vendor, product) {
            (0x054c, 0x0ce6 | 0x0df2) => Some(Self::DualSense),
            (0x054c, 0x05c4 | 0x09cc) => Some(Self::DualShock4),
            (0x057e, 0x2006 | 0x2007 | 0x2009) => Some(Self::Switch),
            _ => None,
        }
    }
    pub fn parse(self, source: Source, data: &[u8]) -> Option<Reading> {
        let id = *data.first()?;
        let (index, bt) = match (self, source, id, data.len()) {
            (Self::DualSense, Source::Usb, 1, 64) => (53, false),
            (Self::DualSense, Source::Bluetooth, 0x31, 78) => (54, true),
            (Self::DualShock4, Source::Usb, 1, 64) => (30, false),
            (Self::DualShock4, Source::Bluetooth, 0x11, 78) => (32, true),
            (Self::Switch, Source::Bluetooth | Source::Usb, 0x21 | 0x30, 49 | 64 | 362) => {
                let v = data[2];
                let stage = v >> 5;
                if stage > 4 {
                    return None;
                }
                let charge = if v & 16 != 0 {
                    Charge::Charging
                } else if v & 1 == 0 {
                    Charge::Discharging
                } else {
                    Charge::Unknown
                };
                return Some(Reading::Live(
                    Level::Steps(stage, 4),
                    charge,
                    Method::Nintendo,
                ));
            }
            _ => return None,
        };
        if bt && data[74..] != sony_crc(&data[..74]).to_le_bytes() {
            return None;
        }
        let status = data[index];
        let n = status & 15;
        let charging = match (self, status >> 4, n) {
            (Self::DualSense, 0, 0..=10) => Charge::Discharging,
            (Self::DualSense, 1, 0..=10) => Charge::Charging,
            (Self::DualSense, 2, _) => Charge::Full,
            (Self::DualShock4, _, 11) if status & 16 != 0 => Charge::Full,
            (Self::DualShock4, _, 0..=10) if status & 16 != 0 => Charge::Charging,
            (Self::DualShock4, _, 0..=10) => Charge::Discharging,
            _ => return None,
        };
        let level = if charging == Charge::Full {
            Level::Percent(100)
        } else {
            Level::Approx((n * 10 + 5).min(100))
        };
        Some(Reading::Live(level, charging, Method::Sony))
    }
}
// Bluetooth input CRC includes the transaction byte removed by Windows.
fn sony_crc(report: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for b in std::iter::once(0xa1).chain(report.iter().copied()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 0 {
                crc >> 1
            } else {
                (crc >> 1) ^ 0xedb88320
            };
        }
    }
    !crc
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_partial_and_corrupt_reports() {
        let mut report = [0; 78];
        report[0] = 0x31;
        report[54] = 0x17;
        let crc = sony_crc(&report[..74]);
        report[74..].copy_from_slice(&crc.to_le_bytes());
        let read = |b: &[u8]| Controller::DualSense.parse(Source::Bluetooth, b);
        assert_eq!(
            read(&report),
            Some(Reading::Live(
                Level::Approx(75),
                Charge::Charging,
                Method::Sony
            ))
        );
        assert_eq!(read(&report[..64]), None);
        report[54] = 0x16;
        assert_eq!(read(&report), None);
        assert_eq!(read(&[1; 10]), None);
    }
    #[test]
    fn sony_status_and_usb_offsets() {
        let mut b = [0; 64];
        b[0] = 1;
        b[53] = 0xa0;
        b[30] = 0x1b;
        assert_eq!(Controller::DualSense.parse(Source::Usb, &b), None);
        assert_eq!(
            Controller::DualShock4.parse(Source::Usb, &b),
            Some(Reading::Live(
                Level::Percent(100),
                Charge::Full,
                Method::Sony
            ))
        );
        b[53] = 0;
        assert_eq!(
            Controller::DualSense.parse(Source::Usb, &b),
            Some(Reading::Live(
                Level::Approx(5),
                Charge::Discharging,
                Method::Sony
            ))
        );
    }
    #[test]
    fn nintendo_keeps_five_steps() {
        let mut b = [0; 49];
        b[0] = 0x30;
        b[2] = 0x70;
        assert_eq!(
            Controller::Switch.parse(Source::Bluetooth, &b),
            Some(Reading::Live(
                Level::Steps(3, 4),
                Charge::Charging,
                Method::Nintendo
            ))
        );
        b[2] = 0xf0;
        assert_eq!(Controller::Switch.parse(Source::Bluetooth, &b), None);
        b[0] = 0x3f;
        b[2] = 0;
        assert_eq!(Controller::Switch.parse(Source::Bluetooth, &b), None);
        assert_eq!(Controller::identify(0x054c, 0x0ce6, 1, 2), None);
        assert_eq!(Controller::identify(0xffff, 0x0ce6, 1, 5), None);
    }
}
