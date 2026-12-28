use std::{
    ptr::{null, null_mut},
    slice,
};
use windows_sys::{
    core::GUID,
    Win32::Devices::{DeviceQuery::*, Properties::*},
};
const BAT: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const LIFE: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x49cd1f76_5626_4b17_a4e8_18b4aa1a2213),
    pid: 10,
};
struct Objects(u32, *mut DEV_OBJECT);
impl Drop for Objects {
    fn drop(&mut self) {
        unsafe { DevFreeObjects(self.0, self.1) }
    }
}
fn visit(ty: DEV_OBJECT_TYPE, keys: &[DEVPROPKEY], mut f: impl FnMut(Object<'_>)) -> Option<()> {
    let keys: Vec<_> = keys
        .iter()
        .map(|&key| DEVPROPCOMPKEY {
            Key: key,
            Store: DEVPROP_STORE_SYSTEM,
            LocaleName: null(),
        })
        .collect();
    let mut count = 0;
    let mut objs = null_mut();
    unsafe {
        if DevGetObjects(
            ty,
            0,
            keys.len() as _,
            keys.as_ptr(),
            0,
            null(),
            &mut count,
            &mut objs,
        ) < 0
        {
            return None;
        }
        if objs.is_null() {
            return Some(());
        }
        let owned = Objects(count, objs);
        for item in slice::from_raw_parts(owned.1, owned.0 as usize) {
            f(Object(item))
        }
    }
    Some(())
}
struct Object<'a>(&'a DEV_OBJECT);
impl Object<'_> {
    fn id(&self) -> String {
        unsafe {
            let ptr = self.0.pszObjectId;
            let mut n = 0;
            if ptr.is_null() {
                return String::new();
            }
            while *ptr.add(n) != 0 {
                n += 1
            }
            String::from_utf16_lossy(slice::from_raw_parts(ptr, n)).to_ascii_lowercase()
        }
    }
    fn prop(&self, key: DEVPROPKEY) -> Option<(u32, &[u8])> {
        unsafe {
            let p = DevFindProperty(
                &key,
                DEVPROP_STORE_SYSTEM,
                null(),
                self.0.cPropertyCount,
                self.0.pProperties,
            )
            .as_ref()?;
            if p.Buffer.is_null() || p.BufferSize == 0 {
                return None;
            }
            Some((
                p.Type,
                slice::from_raw_parts(p.Buffer.cast(), p.BufferSize as usize),
            ))
        }
    }
    fn text(&self, key: DEVPROPKEY) -> String {
        let Some((_, bytes)) = self.prop(key) else {
            return String::new();
        };
        let words: Vec<_> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        String::from_utf16_lossy(&words)
            .trim_end_matches('\0')
            .replace('\0', ", ")
    }
    fn level(&self) -> Option<u8> {
        [BAT, LIFE].into_iter().find_map(|k| {
            let (ty, b) = self.prop(k)?;
            match ty {
                DEVPROP_TYPE_BYTE | DEVPROP_TYPE_UINT32 | DEVPROP_TYPE_UINT16
                    if b[0] <= 100 && b[1..].iter().all(|v| *v == 0) =>
                {
                    Some(b[0])
                }
                _ => None,
            }
        })
    }
    fn connected(&self) -> Option<bool> {
        self.prop(DEVPKEY_DeviceContainer_IsConnected)
            .map(|(_, v)| v[0] != 0)
    }
    fn container(&self) -> Option<String> {
        let (_, raw) = self.prop(DEVPKEY_Device_ContainerId)?;
        if raw.len() != 16 {
            return None;
        }
        let g = unsafe { raw.as_ptr().cast::<GUID>().read_unaligned() };
        Some(format!(
            "{{{:08x}-{:04x}-{:04x}-{:04x}-{:012x}}}",
            g.data1,
            g.data2,
            g.data3,
            u16::from_be_bytes([g.data4[0], g.data4[1]]),
            u64::from_be_bytes(g.data4) & 0xffffffffffff
        ))
    }
}

use crate::battery::{Adapter, Charge, Kind, Level, Method, Peripheral, Reading, Source};
use std::collections::{BTreeMap, HashMap};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_Status, CM_Locate_DevNodeW, CR_SUCCESS,
};
#[derive(Default)]
struct Info {
    name: String,
    category: String,
    bt: bool,
    connected: Option<bool>,
    level: Option<u8>,
    usb_name: String,
    model: String,
    hid: Vec<String>,
    present: bool,
    standard: bool,
    controller: bool,
    ble: Option<u64>,
}
fn devices() -> Option<BTreeMap<String, Info>> {
    let mut devices = BTreeMap::new();
    visit(
        DevObjectTypeDeviceContainer,
        &[
            DEVPKEY_DeviceContainer_IsConnected,
            DEVPKEY_DeviceContainer_FriendlyName,
            DEVPKEY_DeviceContainer_DiscoveryMethod,
            DEVPKEY_DeviceContainer_Category,
            BAT,
            LIFE,
        ],
        |o| {
            devices.insert(
                o.id(),
                Info {
                    name: o.text(DEVPKEY_DeviceContainer_FriendlyName),
                    bt: o
                        .text(DEVPKEY_DeviceContainer_DiscoveryMethod)
                        .to_ascii_lowercase()
                        .contains("bluetooth"),
                    category: o.text(DEVPKEY_DeviceContainer_Category),
                    connected: o.connected(),
                    level: o.level(),
                    ..Info::default()
                },
            );
        },
    )?;
    visit(
        DevObjectTypeDevice,
        &[
            DEVPKEY_Device_ContainerId,
            DEVPKEY_Device_FriendlyName,
            DEVPKEY_Device_BusReportedDeviceDesc,
            DEVPKEY_Device_IsPresent,
            BAT,
            LIFE,
        ],
        |o| {
            let id = o.id();
            if !["usb\\", "hid\\", "bth", "swd\\mmdevapi"]
                .iter()
                .any(|prefix| id.starts_with(prefix))
            {
                return;
            }
            let Some(key) = o.container() else { return };
            let Some(info) = devices.get_mut(&key) else {
                return;
            };
            if info.category.starts_with("Computer.") {
                return;
            }
            let present = o
                .prop(DEVPKEY_Device_IsPresent)
                .is_some_and(|(_, v)| v[0] != 0);
            if present || info.connected == Some(false) {
                info.level = info.level.or_else(|| o.level())
            }
            if id.starts_with("bthenum\\dev_") || id.starts_with("bthle\\dev_") {
                info.bt = true;
                if info.name.is_empty() {
                    info.name = o.text(DEVPKEY_Device_FriendlyName)
                }
            }
            if !present {
                return;
            }
            if let Some(address) = crate::ble::address(&id) {
                info.ble = Some(address);
            }
            if physical_usb(&id) {
                // Some USB containers outlive the actual receiver in the property store.
                let (mut node, mut flags, mut problem) = (0, 0, 0);
                unsafe {
                    if CM_Locate_DevNodeW(&mut node, o.0.pszObjectId, 0) != CR_SUCCESS
                        || CM_Get_DevNode_Status(&mut flags, &mut problem, node, 0) != CR_SUCCESS
                        || flags & 8 == 0
                    {
                        return;
                    }
                }
                id.split('\\')
                    .nth(1)
                    .unwrap_or("")
                    .clone_into(&mut info.model);
                info.usb_name = o.text(DEVPKEY_Device_BusReportedDeviceDesc);
                info.present = true;
            } else if id.starts_with("hid\\") {
                info.hid.push(id);
            }
        },
    )?;
    Some(devices)
}
fn physical_usb(id: &str) -> bool {
    // Ignore HID sub-functions and virtual lighting endpoints, e.g. &LampArray.
    id.starts_with("usb\\vid_")
        && id
            .split('\\')
            .nth(1)
            .is_some_and(|v| v.len() == 17 && v.contains("&pid_"))
}
fn wireless(s: &str) -> bool {
    let lower = s.to_lowercase();
    [
        "wireless",
        "receiver",
        "dongle",
        "lightspeed",
        "2.4g",
        "2.4 g",
        "2.4ghz",
        "无线",
        "接收器",
    ]
    .iter()
    .any(|k| lower.contains(k))
}
fn identify(info: Info, key: String) -> Option<Peripheral> {
    let mut name = if info.name.is_empty() || info.name.starts_with('@') {
        info.usb_name.clone()
    } else {
        info.name
    };
    let mut kind = Kind::from_name(&format!("{} {}", info.category, name));
    let mut adapter = None;
    let source = if info.bt {
        Source::Bluetooth
    } else if info.present && info.connected != Some(false) {
        let available =
            info.standard || info.controller || wireless(&name) || wireless(&info.usb_name);
        if let Some(profile) = crate::database::DB.receiver(&info.model, &info.usb_name) {
            adapter = Some(Adapter::Receiver(profile));
            kind = profile.kind;
            name = profile.name.clone();
        } else if info.level.is_none() && (!available || info.category.starts_with("Network")) {
            return None;
        }
        if adapter.is_some() {
            Source::Radio
        } else {
            Source::Usb
        }
    } else {
        return None;
    };
    if info.controller && adapter.is_none() {
        kind = Kind::Gamepad;
        adapter = Some(Adapter::Controller);
    }
    if name.trim().is_empty() {
        if !info.standard && !info.controller && info.ble.is_none() && info.level.is_none() {
            return None;
        }
        name = if info.controller {
            "游戏手柄"
        } else if info.bt {
            "蓝牙外设"
        } else {
            "USB 外设"
        }
        .into();
    }
    let reading = match (info.connected, info.level) {
        (Some(false), _) => Reading::Offline,
        (Some(true), Some(n)) => Reading::Live(Level::Percent(n), Charge::Unknown, Method::Windows),
        (None, _) => Reading::Unknown,
        _ => Reading::Unsupported,
    };
    if !info.controller && matches!(reading, Reading::Live(..)) {
        adapter = None;
    }
    if info.standard && info.level.is_none() && adapter.is_none() {
        adapter = Some(Adapter::Standard);
    }
    let cached = if matches!(reading, Reading::Live(..)) {
        None
    } else {
        info.level
    };
    Some(Peripheral {
        key,
        name,
        kind,
        adapter,
        source,
        reading,
        cached,
        diagnostic: None,
    })
}
// A receiver and a controller are separate Windows containers. The adapter
// alone is never evidence that any controller is connected.
fn is_xbox_adapter(info: &Info) -> bool {
    info.present
        && info.connected == Some(true)
        && info.model.starts_with("vid_045e&pid_")
        && (crate::database::DB.xbox(&info.model)
            || info.name.to_lowercase().contains("xbox wireless adapter")
            || info.usb_name.eq_ignore_ascii_case("XBOX ACC"))
}

fn receiver_pad(info: &Info) -> Option<u16> {
    if info.bt
        || info.connected != Some(true)
        || info.present
        || !info.category.contains("Input.Gaming")
    {
        return None;
    }
    info.hid.iter().find_map(|id| {
        let model = id.strip_prefix("hid\\vid_045e&pid_")?;
        let (pid, suffix) = model.split_once('&')?;
        if pid.len() != 4 || !suffix.starts_with("ig_") {
            return None;
        }
        u16::from_str_radix(pid, 16).ok()
    })
}
fn receiver_controllers(inventory: &BTreeMap<String, Info>) -> Vec<Peripheral> {
    if !inventory.values().any(is_xbox_adapter) {
        return vec![];
    }
    let targets = inventory
        .iter()
        .filter_map(|(key, info)| receiver_pad(info).map(|pid| (key.clone(), pid)))
        .collect::<Vec<_>>();
    crate::gamepad::read(targets)
}

pub struct Snapshot {
    pub devices: Vec<Peripheral>,
    pub ports: Vec<crate::hid::Port>,
    pub ble: HashMap<String, u64>,
}
pub fn scan() -> Option<Snapshot> {
    let mut inventory = devices()?;
    let mut controllers = receiver_controllers(&inventory);
    let mut nodes = HashMap::new();
    let mut ble = HashMap::new();
    for (key, info) in &mut inventory {
        if info.bt && info.connected == Some(true) {
            if let Some(addr) = info.ble {
                ble.insert(key.clone(), addr);
            }
        }
        if info.present || (info.bt && info.connected == Some(true)) {
            for path in info.hid.drain(..) {
                nodes.insert(path, key.clone());
            }
        }
    }
    let ports = crate::hid::enumerate(&nodes)?;
    for p in &ports {
        if let Some(info) = inventory.get_mut(&p.container) {
            info.standard |= p.standard;
            info.controller |= p.gamepad
                && (p.profile.is_some()
                    || info.bt
                    || wireless(&info.name)
                    || wireless(&info.usb_name));
        }
    }
    let mut found: Vec<_> = inventory
        .into_iter()
        .filter_map(|(key, info)| identify(info, key))
        .collect();
    found.append(&mut controllers);
    found.sort_by_key(|d| (d.source, d.kind, d.name.to_lowercase()));
    Some(Snapshot {
        devices: found,
        ports,
        ble,
    })
}
pub fn changed(previous: &[Peripheral]) -> bool {
    let Some(Snapshot {
        devices: next,
        ports,
        ..
    }) = scan()
    else {
        return false;
    };
    if differs(previous, &next) {
        return true;
    }
    // A game or another app can start full reports without a PnP event.
    // Only recheck a controller that was sending basic Bluetooth input.
    previous.iter().filter(|p| waiting_for_battery(p)).any(|p| {
        next.iter()
            .any(|n| n.key == p.key && n.reading != Reading::Offline)
            && ports
                .iter()
                .filter(|h| h.gamepad && h.container == p.key)
                .any(|h| h.controller_reading(p.source, &mut None).is_some())
    })
}
fn waiting_for_battery(p: &Peripheral) -> bool {
    p.source == Source::Bluetooth
        && p.reading == Reading::Unsupported
        && p.diagnostic.as_ref().is_some_and(|d| d.basic_sony)
}
fn differs(previous: &[Peripheral], next: &[Peripheral]) -> bool {
    next.iter().any(|d| {
        previous.iter().find(|p| p.key == d.key).is_none_or(|p| {
            if p.name != d.name || p.adapter != d.adapter || p.source != d.source {
                return true;
            }
            if matches!(p.reading, Reading::Live(_, _, Method::Ble))
                && d.reading != Reading::Offline
                && d.reading != Reading::Unknown
            {
                return false;
            }
            if d.adapter.is_some() {
                (p.reading == Reading::Offline) != (d.reading == Reading::Offline)
            } else {
                d.reading != p.reading || d.cached != p.cached
            }
        })
    }) || previous
        .iter()
        .any(|p| p.reading != Reading::Offline && !next.iter().any(|d| d.key == p.key))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires a powered Xbox controller connected via the Xbox Wireless Adapter"]
    fn xbox_receiver_live() {
        let scan = scan().unwrap();
        assert!(
            scan.devices.iter().any(|d| d.kind == Kind::Gamepad
                && d.source.title() == "Xbox 无线接收器"
                && matches!(d.reading, Reading::Live(Level::Approx(0..=100), ..))),
            "no live Xbox Wireless Adapter battery"
        );
    }
    #[test]
    fn only_recheck_basic_bluetooth_controllers_without_a_reading() {
        let mut d = identify(
            Info {
                bt: true,
                connected: Some(true),
                controller: true,
                name: "Wireless Controller".into(),
                ..Info::default()
            },
            "pad".into(),
        )
        .unwrap();
        assert!(!waiting_for_battery(&d));
        d.diagnostic = Some(crate::controller::Diagnostic {
            basic_sony: true,
            note: "basic",
            detail: String::new(),
        });
        assert!(waiting_for_battery(&d));
        d.source = Source::Usb;
        assert!(!waiting_for_battery(&d));
        d.source = Source::Bluetooth;
        d.reading = Reading::Live(
            Level::Approx(55),
            crate::battery::Charge::Unknown,
            Method::Sony,
        );
        assert!(!waiting_for_battery(&d));
        d.reading = Reading::Offline;
        assert!(!waiting_for_battery(&d));
    }
    #[test]
    fn receiver_detection_needs_a_live_non_bluetooth_gamepad() {
        let adapter = Info {
            model: "vid_045e&pid_02fe".into(),
            category: "Network".into(),
            present: true,
            connected: Some(true),
            ..Info::default()
        };
        assert!(is_xbox_adapter(&adapter));
        let mut pad = Info {
            category: "Input.Gaming".into(),
            hid: vec![r"hid\vid_045e&pid_0b12&ig_00\instance".into()],
            connected: Some(true),
            ..Info::default()
        };
        assert_eq!(receiver_pad(&pad), Some(0x0b12));
        assert!(receiver_controllers(&BTreeMap::from([("usb".into(), adapter)])).is_empty());
        pad.bt = true;
        assert_eq!(receiver_pad(&pad), None);
        pad.bt = false;
        pad.present = true;
        assert_eq!(receiver_pad(&pad), None);
        pad.present = false;
        pad.connected = Some(false);
        assert_eq!(receiver_pad(&pad), None);
    }
    #[test]
    fn composite_children_are_not_receivers() {
        assert!(physical_usb(r"usb\vid_046d&pid_c547\instance"));
        assert!(!physical_usb(r"usb\vid_046d&pid_c547&lamparray\instance"));
        assert!(!physical_usb(r"usb\vid_1234&pid_0000&mi_01\instance"));
    }
    #[test]
    fn new_models_without_rules() {
        for n in 0..9 {
            let info = Info {
                name: format!("new {n}"),
                bt: true,
                connected: Some(true),
                level: Some(n),
                ..Info::default()
            };
            assert_eq!(
                identify(info, n.to_string()).unwrap().reading,
                Reading::Live(Level::Percent(n), Charge::Unknown, Method::Windows)
            );
        }
        let usb = Info {
            usb_name: "new 2.4G Receiver".into(),
            present: true,
            connected: Some(true),
            ..Info::default()
        };
        let p = identify(usb, "usb".into()).unwrap();
        assert_eq!(p.reading, Reading::Unsupported);
        assert!(p.adapter.is_none());
    }
    #[test]
    fn discover_without_known_name_or_vendor() {
        let info = Info {
            standard: true,
            present: true,
            connected: Some(true),
            ..Info::default()
        };
        let p = identify(info, "usb".into()).unwrap();
        assert_eq!(p.adapter, Some(Adapter::Standard));
        assert_eq!(p.name, "USB 外设");
        let info = Info {
            controller: true,
            present: true,
            connected: Some(true),
            ..Info::default()
        };
        let p = identify(info, "controller".into()).unwrap();
        assert_eq!(p.kind, Kind::Gamepad);
        assert_eq!(p.adapter, Some(Adapter::Controller));
        assert_eq!(p.reading, Reading::Unsupported);
        let info = Info {
            name: "BLE".into(),
            bt: true,
            connected: Some(true),
            ..Info::default()
        };
        let p = identify(info, "ble".into()).unwrap();
        let mut actual = p.clone();
        actual.reading = Reading::Live(Level::Percent(0), Charge::Unknown, Method::Ble);
        assert!(!differs(&[actual], &[p]));
    }
    #[test]
    fn offline_values_are_only_cached() {
        let info = Info {
            name: "gamepad".into(),
            bt: true,
            connected: Some(false),
            level: Some(15),
            ..Info::default()
        };
        let p = identify(info, "id".into()).unwrap();
        assert_eq!(p.reading, Reading::Offline);
        assert_eq!(p.cached, Some(15));
    }
}
