//! Xbox Wireless uses a separate device container for each live controller.
//! Never use the Bluetooth pairing's cached battery for a receiver connection.
use crate::battery::{Charge, Kind, Level, Method, Peripheral, Reading, Source};
use std::{thread, time::Duration};
use windows::{
    Gaming::Input::{Gamepad, RawGameController},
    System::Power::BatteryStatus,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

fn percent(remaining: i32, full: i32) -> Option<u8> {
    if full <= 0 || remaining < 0 || remaining > full {
        return None;
    }
    let full = i64::from(full);
    Some(((i64::from(remaining) * 100 + full / 2) / full) as u8)
}

fn report(battery: windows::Devices::Power::BatteryReport, method: Method) -> Option<Reading> {
    let status = battery.Status().ok()?;
    if status == BatteryStatus::NotPresent {
        return None;
    }
    let remaining = battery
        .RemainingCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    let full = battery
        .FullChargeCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    Some(Reading::Live(
        Level::Approx(percent(remaining, full)?),
        match status {
            BatteryStatus::Charging => Charge::Charging,
            BatteryStatus::Discharging => Charge::Discharging,
            _ => Charge::Unknown,
        },
        method,
    ))
}

// RawGameController covers wireless controllers beyond the Xbox receiver.
// Keys with more than one WGI candidate are deliberately left unassigned.
pub fn wireless_reports() -> std::collections::HashMap<crate::database::Id, Reading> {
    use std::collections::{HashMap, HashSet};
    let mut output = HashMap::new();
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return output;
    }
    let _apartment = Apartment;
    let mut seen = HashSet::new();
    for attempt in 0..=3 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(40))
        }
        let Ok(list) = RawGameController::RawGameControllers() else {
            break;
        };
        let Ok(len) = list.Size() else { break };
        if len == 0 {
            continue;
        }
        for i in 0..len {
            let Ok(p) = list.GetAt(i) else { continue };
            if p.IsWireless().ok() != Some(true) {
                continue;
            }
            let (Ok(v), Ok(m)) = (p.HardwareVendorId(), p.HardwareProductId()) else {
                continue;
            };
            let id = crate::database::Id(v, m);
            if !seen.insert(id) {
                output.remove(&id);
                continue;
            }
            if let Some(value) = p
                .TryGetBatteryReport()
                .ok()
                .and_then(|b| report(b, Method::GameController))
            {
                output.insert(id, value);
            }
        }
        break;
    }
    output
}
struct Pad {
    pid: u16,
    id: String,
    battery: Reading,
}

fn collect(targets: &[(String, u16)]) -> Vec<Pad> {
    if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
        return Vec::new();
    }
    let _apartment = Apartment;
    let mut result = Vec::new();
    // Windows.Gaming.Input populates the first snapshot asynchronously.
    // Wait only on this worker and only if PnP has already seen a controller.
    for attempt in 0..=10 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(40))
        }
        let Ok(pads) = Gamepad::Gamepads() else { break };
        let mut scan = Vec::new();
        for i in 0..pads.Size().unwrap_or(0) {
            let Ok(pad) = pads.GetAt(i) else { continue };
            let Ok(raw) = RawGameController::FromGameController(&pad) else {
                continue;
            };
            if raw.IsWireless().ok() != Some(true) || raw.HardwareVendorId().ok() != Some(0x045e) {
                continue;
            }
            let Ok(pid) = raw.HardwareProductId() else {
                continue;
            };
            if !targets.iter().any(|t| t.1 == pid) {
                continue;
            }
            let id = raw
                .NonRoamableId()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            scan.push(Pad {
                pid,
                id,
                battery: pad
                    .TryGetBatteryReport()
                    .ok()
                    .and_then(|b| report(b, Method::Xbox))
                    .unwrap_or(Reading::Connected),
            });
        }
        result = scan;
        if result.len() >= targets.len()
            && result
                .iter()
                .all(|p| matches!(p.battery, Reading::Live(..)))
        {
            break;
        }
    }
    result
}

pub fn read(targets: Vec<(String, u16)>) -> Vec<Peripheral> {
    if targets.is_empty() {
        return Vec::new();
    }
    let pads = collect(&targets);
    associate(targets, pads)
}
fn associate(targets: Vec<(String, u16)>, mut pads: Vec<Pad>) -> Vec<Peripheral> {
    // A Gamepad index can change. Use its persistent identifier for ordering
    // controllers of the same model; never reuse one report for two slots.
    pads.sort_by(|a, b| a.id.cmp(&b.id));
    let multiple = targets.len() > 1;
    targets
        .into_iter()
        .enumerate()
        .map(|(index, (container, pid))| {
            let pad = pads
                .iter()
                .position(|p| p.pid == pid)
                .map(|i| pads.remove(i));
            let (key, reading) = match pad {
                Some(p) if !p.id.is_empty() => (format!("xbox:{}", p.id), p.battery),
                Some(p) => (container, p.battery),
                None => (format!("xbox-pending:{container}"), Reading::Connected),
            };
            Peripheral {
                key,
                name: if multiple {
                    format!("Xbox 无线手柄 {}", index + 1)
                } else {
                    "Xbox 无线手柄".into()
                },
                kind: Kind::Gamepad,
                source: Source::Xbox,
                adapter: None,
                diagnostic: None,
                reading,
                cached: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reported_capacity() {
        assert_eq!(percent(700, 1000), Some(70));
        assert_eq!(percent(2, 3), Some(67));
        assert_eq!(percent(0, 1000), Some(0));
        assert_eq!(percent(0, 0), None);
        assert_eq!(percent(-1, 1000), None);
        assert_eq!(percent(1100, 1000), None);
    }
    #[test]
    fn adapter_alone_or_missing_report_never_invents_battery() {
        assert!(read(Vec::new()).is_empty());
        let pads = associate(
            vec![("a".into(), 1), ("b".into(), 1), ("c".into(), 2)],
            vec![Pad {
                pid: 1,
                id: "one".into(),
                battery: Reading::Live(Level::Approx(70), Charge::Discharging, Method::Xbox),
            }],
        );
        assert_eq!(
            pads[0].reading,
            Reading::Live(Level::Approx(70), Charge::Discharging, Method::Xbox)
        );
        assert_eq!(pads[1].reading, Reading::Connected);
        assert_eq!(pads[2].reading, Reading::Connected);
    }
    #[test]
    fn same_model_keeps_identity_after_other_pad_disconnects() {
        let first = || Pad {
            pid: 1,
            id: "first".into(),
            battery: Reading::Live(Level::Approx(95), Charge::Discharging, Method::Xbox),
        };
        let second = || Pad {
            pid: 1,
            id: "second".into(),
            battery: Reading::Live(Level::Approx(28), Charge::Discharging, Method::Xbox),
        };
        let both = associate(
            vec![("a".into(), 1), ("b".into(), 1)],
            vec![second(), first()],
        );
        let only = associate(vec![("b".into(), 1)], vec![second()]);
        assert_eq!(both[1].key, only[0].key);
        assert_eq!(
            only[0].reading,
            Reading::Live(Level::Approx(28), Charge::Discharging, Method::Xbox)
        );
    }
}
