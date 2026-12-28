//! Native gamepads are decoded without issuing output reports.
use crate::battery::{Charge, Level, Method, Reading, Source};
#[derive(Clone, Copy, PartialEq, Debug, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Controller {
    DualSense,
    DualShock4,
    Switch,
}
impl Controller {
    pub fn title(self) -> &'static str {
        match self {
            Self::DualSense => "DualSense",
            Self::DualShock4 => "DualShock 4",
            Self::Switch => "Switch",
        }
    }
    pub fn parse(self, source: Source, data: &[u8]) -> Option<Reading> {
        let id = *data.first()?;
        let (index, bt) = match (self, source, id, data.len()) {
            (Self::DualSense, Source::Usb, 1, 64) => (53, false),
            (Self::DualSense, Source::Bluetooth, 0x31, 78..) => (54, true),
            (Self::DualShock4, Source::Usb, 1, 64) => (30, false),
            (Self::DualShock4, Source::Bluetooth, 0x11..=0x19, 78..) if data[1] & 0x80 != 0 => {
                (32, true)
            }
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
        if bt && data[74..78] != sony_crc(&data[..74]).to_le_bytes() {
            return None;
        }
        let status = data[index];
        let n = status & 15;
        let charging = match (self, status >> 4, n) {
            (Self::DualSense, 0, 0..=10) => Charge::Discharging,
            (Self::DualSense, 1, 0..=10) => Charge::Charging,
            (Self::DualSense, 2, 0..=10) => Charge::Full,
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
// No identity? Only accept a distinct Bluetooth header plus a valid Sony CRC.
// A name, a generic 0x01 report or a USB packet length alone is insufficient.
pub fn decode(profile: Option<Controller>, source: Source, data: &[u8]) -> Option<Reading> {
    let parser = match profile {
        Some(p) => p,
        None if source == Source::Bluetooth => match data.first()? {
            0x31 => Controller::DualSense,
            0x11..=0x19 => Controller::DualShock4,
            _ => return None,
        },
        None => return None,
    };
    parser.parse(source, data)
}
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub detail: String,
    pub note: &'static str,
    pub basic_sony: bool,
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
    }
    #[test]
    fn windows_ds4_large_input_preserves_crc_boundary() {
        let mut b = [0u8; 547];
        b[0] = 0x11;
        b[1] = 0x80;
        b[32] = 6;
        // Independently calculated with zlib.crc32([0xa1] + first 74 bytes).
        let crc = 0xbe73_a780u32.to_le_bytes();
        b[74..78].copy_from_slice(&crc);
        b[546] = 0xab;
        for len in [78, 547] {
            assert_eq!(
                decode(None, Source::Bluetooth, &b[..len]),
                Some(Reading::Live(
                    Level::Approx(65),
                    Charge::Discharging,
                    Method::Sony
                ))
            );
        }
        assert_eq!(
            decode(Some(Controller::DualSense), Source::Bluetooth, &b),
            None
        );
        b[32] ^= 1;
        assert_eq!(decode(None, Source::Bluetooth, &b), None);
        b[0] = 1;
        assert_eq!(decode(None, Source::Bluetooth, &b), None);
    }
    #[test]
    fn unknown_models_need_an_identifiable_crc_checked_bluetooth_report() {
        let mut b = [0u8; 78];
        b[0] = 0x31;
        b[54] = 0x14;
        let crc = 0xb2b7_11e1u32.to_le_bytes();
        b[74..].copy_from_slice(&crc);
        assert_eq!(
            decode(None, Source::Bluetooth, &b),
            Some(Reading::Live(
                Level::Approx(45),
                Charge::Charging,
                Method::Sony
            ))
        );
        assert_eq!(decode(None, Source::Usb, &b), None);
        assert_eq!(decode(None, Source::Bluetooth, &[0x30; 49]), None);
        assert_eq!(decode(None, Source::Usb, &[1; 64]), None);
    }
}
