use crate::hid::Device;
use std::sync::atomic::{AtomicU8, Ordering};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Charge {
    Unknown,
    Charging,
    Discharging,
    Full,
}
impl Charge {
    pub fn title(self) -> &'static str {
        match self {
            Self::Charging => "充电中",
            Self::Discharging => "使用电池",
            Self::Full => "已充满",
            Self::Unknown => "充电状态未知",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Percent(u8),
    Approx(u8),
    Steps(u8, u8),
}
impl Level {
    pub fn percent(self) -> Option<u8> {
        match self {
            Self::Percent(n) | Self::Approx(n) => Some(n),
            Self::Steps(..) => None,
        }
    }
    pub fn precision(self) -> &'static str {
        match self {
            Self::Percent(_) => "百分比",
            Self::Approx(_) => "估算值",
            Self::Steps(..) => "电量档位",
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Percent(n) => format!("{n}%"),
            Self::Approx(n) => format!("约 {n}%"),
            Self::Steps(n, 4) if n <= 4 => ["极低", "低", "中等", "高", "满电"][n as usize].into(),
            Self::Steps(n, max) => format!("{}/{} 档", u16::from(n) + 1, u16::from(max) + 1),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Windows,
    Hid,
    Ble,
    Receiver,
    Xbox,
    Sony,
    Nintendo,
}
impl Method {
    pub fn title(self) -> &'static str {
        match self {
            Self::Windows => "Windows 上报",
            Self::Hid => "标准 HID",
            Self::Ble => "蓝牙电池服务",
            Self::Receiver => "接收器直读",
            Self::Xbox => "手柄电池报告",
            Self::Sony => "PlayStation HID",
            Self::Nintendo => "Nintendo HID",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    Connected,
    Live(Level, Charge, Method),
    Unknown,
    Offline,
    Unsupported,
    Timeout,
}
use Reading::*;

fn logi_matches(reply: &[u8], request: &[u8; 20]) -> bool {
    reply.len() == 20 && reply[..4] == request[..4]
}

fn logi(d: &Device) -> Option<Reading> {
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
fn razer(d: &Device) -> Option<Reading> {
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

fn evo(d: &Device) -> Option<Reading> {
    let cmd = [0, 8, 0, 7];
    let v = d.query(&cmd, |r| r.len() >= 5 && r[..4] == cmd)?[4];
    (1..=100)
        .contains(&v)
        .then_some(Live(Level::Percent(v), Charge::Unknown, Method::Receiver))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Radio,
    Xbox,
    Usb,
    Bluetooth,
}
impl Source {
    pub fn title(self) -> &'static str {
        match self {
            Self::Radio => "2.4 GHz",
            Self::Xbox => "Xbox 无线接收器",
            Self::Usb => "USB",
            Self::Bluetooth => "蓝牙",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Mouse,
    Headset,
    Keyboard,
    Gamepad,
    Other,
}
impl Kind {
    pub fn from_name(s: &str) -> Self {
        let t = s.to_lowercase();
        if t.contains("gamepad")
            || t.contains("controller")
            || t.contains("dualsense")
            || t.contains("dualshock")
            || t.contains("joy-con")
            || t.contains("手柄")
        {
            Self::Gamepad
        } else if t.contains("audio") || t.contains("head") || t.contains("耳机") {
            Self::Headset
        } else if t.contains("keyboard") || t.contains("键盘") {
            Self::Keyboard
        } else if t.contains("mouse") || t.contains("鼠标") {
            Self::Mouse
        } else {
            Self::Other
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Mouse => "鼠标",
            Self::Headset => "耳机",
            Self::Keyboard => "键盘",
            Self::Gamepad => "手柄",
            Self::Other => "外设",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adapter {
    Logi,
    Razer,
    Evo,
    Standard,
    Controller,
}
#[derive(Debug, Clone)]
pub struct Peripheral {
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub adapter: Option<Adapter>,
    pub source: Source,
    pub reading: Reading,
    pub cached: Option<u8>,
}
impl Peripheral {
    pub fn value(&self) -> String {
        match self.reading {
            Connected => "已连接".into(),
            Live(level, ..) => level.label(),
            Unknown => "状态未知".into(),
            Offline => "未连接".into(),
            Unsupported => "无电量数据".into(),
            Timeout => "查询超时".into(),
        }
    }
    pub fn explain(&self) -> &'static str {
        match self.reading {
            Connected => "手柄已通过 Xbox 无线接收器连接，Windows 还未提供有效的电池报告。",
            Live(_, _, method) => match method {
                Method::Windows => "Windows 提供最近一次上报的电量。检查时设备可能还没有上报新值。",
                Method::Hid => {
                    "读取标准 HID 电量字段。小范围数值保留档位，其他非百分比范围按比例换算。"
                }
                Method::Ble => "通过蓝牙标准电池服务直接读取。本次查询要求设备返回新值。",
                Method::Receiver => "通过匹配的无线接收器查询。电量由外设上报。",
                Method::Xbox => "根据 Windows 报告的剩余容量与满充容量换算。手柄可能只按档位更新。",
                Method::Sony => "根据手柄报告的电量区间估算，约每 10% 更新一次。",
                Method::Nintendo => "手柄只提供五档电量，从极低到满电。各档不对应精确百分比。",
            },
            Timeout => "键盘接收器可见，但电量查询超时。按键输入与电量查询使用不同的通道。",
            Offline => "设备当前未连接。历史电量仅供参考，不会触发提醒。",
            Unknown => "暂时无法确认设备的实时状态。请检查连接或唤醒设备后重试。",
            Unsupported if self.kind == Kind::Gamepad => {
                "未读到有效电池报告。部分手柄的基础蓝牙模式不包含电量，程序不会切换手柄模式。"
            }
            Unsupported => "Windows 未提供电量，当前也没有匹配的专用读取协议。",
        }
    }
}
pub fn poll(debug: bool, retry: bool, previous: &[Peripheral]) -> Option<Vec<Peripheral>> {
    let crate::discover::Snapshot {
        devices: mut found,
        ports,
        ble,
    } = crate::discover::scan()?;
    for dev in &mut found {
        if matches!(dev.reading, Offline) {
            continue;
        }
        if let Some(address) = ble.get(&dev.key) {
            if let Some(level) = crate::ble::read(*address) {
                dev.reading = Live(level, Charge::Unknown, Method::Ble);
                continue;
            }
        }
        let Some(adapter) = dev.adapter else { continue };
        if adapter == Adapter::Controller {
            if let Some(reading) = ports
                .iter()
                .filter(|p| p.container == dev.key)
                .find_map(|p| p.controller_reading(dev.source))
            {
                dev.reading = reading;
                continue;
            }
        }
        if matches!(dev.reading, Live(..)) {
            continue;
        }
        if let Some(reading) = ports
            .iter()
            .filter(|p| p.container == dev.key)
            .find_map(|p| p.level())
        {
            dev.reading = reading;
            continue;
        }
        if matches!(adapter, Adapter::Controller | Adapter::Standard) {
            continue;
        }
        if adapter == Adapter::Evo
            && !retry
            && previous
                .iter()
                .any(|d| d.key == dev.key && d.reading == Timeout)
        {
            dev.reading = Timeout;
            continue;
        }
        dev.reading = Unknown;

        for p in ports.iter().filter(|p| p.container == dev.key) {
            let read: fn(&Device) -> Option<Reading> =
                match (adapter, p.page, p.usage, p.input, p.output) {
                    (Adapter::Logi, 0xff00, 2, 20, 20) => logi,
                    (Adapter::Razer, 0xff14, 1, 64, 64) => razer,
                    (Adapter::Evo, 0xff60, 0x61, 33, 33) => evo,
                    _ => continue,
                };
            if debug {
                println!("{} {:04X}:{:04X}", dev.name, p.page, p.usage);
            }
            if let Some(handle) = p.connect(debug) {
                if let Some(value) = read(&handle) {
                    dev.reading = value;
                    break;
                }
                if handle.timed_out() {
                    dev.reading = if adapter == Adapter::Evo {
                        Timeout
                    } else {
                        Unknown
                    }
                }
            }
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires EVO80 2.4G hardware"]
    fn evo80_live() {
        let items = poll(true, true, &[]).unwrap();
        assert!(items.iter().any(|d| d.adapter == Some(Adapter::Evo)
            && matches!(d.reading, Live(Level::Percent(1..=100), ..))));
    }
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
