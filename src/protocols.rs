//! Ordered registry. A reader that has no evidence returns None so later
//! readers can try. All vendor writes go through the built-in receiver table.
use crate::{
    battery::{Adapter, Charge, Method, Peripheral, Reading, Source},
    database::Id,
    hid::{Device, Port},
    receivers,
};
use std::collections::HashMap;

pub struct ReceiverAdapter {
    id: &'static str,
    pub legacy: Option<usize>,
    report_timeout: bool,
    read: fn(&Device) -> Option<Reading>,
}
const RECEIVERS: &[ReceiverAdapter] = &[
    ReceiverAdapter {
        id: "logitech_hidpp",
        legacy: Some(0),
        read: receivers::logi,
        report_timeout: false,
    },
    ReceiverAdapter {
        id: "razer_blackshark",
        legacy: Some(1),
        read: receivers::razer,
        report_timeout: false,
    },
    ReceiverAdapter {
        id: "evo_via",
        legacy: Some(2),
        read: receivers::evo,
        report_timeout: true,
    },
];
pub fn receiver(id: &str) -> Option<&'static ReceiverAdapter> {
    RECEIVERS.iter().find(|r| r.id == id)
}

struct BatteryAdapter {
    id: &'static str,
    read: fn(&Scan, &mut Peripheral) -> Option<Reading>,
}
const REGISTRY: &[BatteryAdapter] = &[
    BatteryAdapter {
        id: "bluetooth_gatt",
        read: ble,
    },
    BatteryAdapter {
        id: "gamepad_hid",
        read: controller,
    },
    BatteryAdapter {
        id: "system",
        read: system,
    },
    BatteryAdapter {
        id: "standard_hid",
        read: standard,
    },
    BatteryAdapter {
        id: "windows_game_controller",
        read: windows_pad,
    },
    BatteryAdapter {
        id: "receiver",
        read: vendor,
    },
];

pub struct Scan<'a> {
    ports: &'a [Port],
    ble: &'a HashMap<String, u64>,
    previous: &'a [Peripheral],
    debug: bool,
    retry: bool,
    raw: std::cell::OnceCell<HashMap<Id, Reading>>,
}
impl<'a> Scan<'a> {
    pub fn new(
        ports: &'a [Port],
        ble: &'a HashMap<String, u64>,
        previous: &'a [Peripheral],
        debug: bool,
        retry: bool,
    ) -> Self {
        Self {
            ports,
            ble,
            previous,
            debug,
            retry,
            raw: Default::default(),
        }
    }
    pub fn read(&self, d: &mut Peripheral) {
        if d.reading == Reading::Offline {
            return;
        }
        for adapter in REGISTRY {
            if let Some(r) = (adapter.read)(self, d) {
                if self.debug {
                    println!("{} · {}", adapter.id, d.name)
                }
                d.reading = r;
                break;
            }
        }
        if self.debug {
            if let Some(diag) = &d.diagnostic {
                println!("{} · {}", diag.detail, diag.note)
            }
        }
    }
}
fn ble(s: &Scan, d: &mut Peripheral) -> Option<Reading> {
    let n = crate::ble::read(*s.ble.get(&d.key)?)?;
    Some(Reading::Live(n, Charge::Unknown, Method::Ble))
}
fn controller(s: &Scan, d: &mut Peripheral) -> Option<Reading> {
    if d.adapter != Some(Adapter::Controller) {
        return None;
    }
    for port in s.ports.iter().filter(|p| p.container == d.key && p.gamepad) {
        if let Some(r) = port.controller_reading(d.source, &mut d.diagnostic) {
            return Some(r);
        }
    }
    None
}
fn system(_: &Scan, d: &mut Peripheral) -> Option<Reading> {
    matches!(d.reading, Reading::Live(..)).then_some(d.reading)
}
fn standard(s: &Scan, d: &mut Peripheral) -> Option<Reading> {
    s.ports
        .iter()
        .filter(|p| p.container == d.key && p.standard)
        .find_map(Port::level)
}
fn windows_pad(s: &Scan, d: &mut Peripheral) -> Option<Reading> {
    if d.adapter != Some(Adapter::Controller) || d.source != Source::Bluetooth {
        return None;
    }
    let mut ids = s
        .ports
        .iter()
        .filter(|p| p.container == d.key && p.gamepad)
        .filter_map(|p| p.id);
    let id = ids.next()?;
    // WGI has no container key. Skip ambiguous pairs instead of guessing by order.
    if ids.any(|other| other != id)
        || s.ports
            .iter()
            .any(|p| p.gamepad && p.container != d.key && p.id == Some(id))
    {
        return None;
    }
    s.raw
        .get_or_init(crate::gamepad::wireless_reports)
        .get(&id)
        .copied()
}
fn vendor(s: &Scan, d: &mut Peripheral) -> Option<Reading> {
    let Adapter::Receiver(profile) = d.adapter? else {
        return None;
    };
    let protocol = receiver(&profile.protocol)?;
    if !s.retry
        && s.previous
            .iter()
            .any(|old| old.key == d.key && old.reading == Reading::Timeout)
    {
        return Some(Reading::Timeout);
    }
    let mut result = Reading::Unknown;
    for p in s
        .ports
        .iter()
        .filter(|p| p.container == d.key && profile.matches(p.page, p.usage, p.input, p.output))
    {
        if let Some(handle) = p.connect(s.debug) {
            if let Some(value) = (protocol.read)(&handle) {
                return Some(value);
            }
            if handle.timed_out() && protocol.report_timeout {
                result = Reading::Timeout
            }
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_registration_and_windows_fallback() {
        let mut keys = std::collections::HashSet::new();
        for id in REGISTRY
            .iter()
            .map(|a| a.id)
            .chain(RECEIVERS.iter().map(|a| a.id))
        {
            assert!(keys.insert(id))
        }
        let live = Reading::Live(
            crate::battery::Level::Percent(18),
            Charge::Unknown,
            Method::Windows,
        );
        let mut d = Peripheral {
            key: "test".into(),
            name: "Wireless Controller".into(),
            kind: crate::battery::Kind::Gamepad,
            adapter: Some(Adapter::Controller),
            source: Source::Bluetooth,
            reading: live,
            cached: None,
            diagnostic: None,
        };
        let map = HashMap::new();
        let scan = Scan::new(&[], &map, &[], false, false);
        scan.read(&mut d);
        assert_eq!(d.reading, live);
        d.reading = Reading::Offline;
        scan.read(&mut d);
        assert_eq!(d.reading, Reading::Offline);
    }
}
