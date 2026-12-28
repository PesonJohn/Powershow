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
    GameController,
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
            Self::GameController => "Windows 游戏控制器",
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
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
    Receiver(&'static crate::database::Receiver),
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
    pub diagnostic: Option<crate::controller::Diagnostic>,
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
                Method::Xbox | Method::GameController => {
                    "根据 Windows 报告的剩余容量与满充容量换算。手柄可能只按档位更新。"
                }
                Method::Sony => "手柄按约 10% 一档上报电量。显示值取区间中点，充满时显示 100%。",
                Method::Nintendo => "手柄只提供五档电量，从极低到满电。各档不对应精确百分比。",
            },
            Timeout => "已找到接收器，但电量查询超时。请唤醒设备后刷新。",
            Offline => "设备当前未连接。历史电量仅供参考，不会触发提醒。",
            Unknown if matches!(self.adapter, Some(Adapter::Receiver(_))) => {
                "已找到接收器，但没有收到有效电量。请唤醒设备后刷新。"
            }
            Unknown => "暂时无法确认设备的实时状态。请检查连接或唤醒设备后重试。",
            Unsupported if self.kind == Kind::Gamepad => self.diagnostic.as_ref().map_or(
                "没有找到可读取的手柄 HID 接口。请检查是否有程序隐藏了实体手柄，或重新连接后刷新。",
                |d| d.note,
            ),
            Unsupported => {
                "本次没有读到电量。部分无线接收器只传输操作数据，电脑无法获取外设的电量。"
            }
        }
    }
}
pub fn poll(debug: bool, retry: bool, previous: &[Peripheral]) -> Option<Vec<Peripheral>> {
    let crate::discover::Snapshot {
        devices: mut found,
        ports,
        ble,
    } = crate::discover::scan()?;
    let scan = crate::protocols::Scan::new(&ports, &ble, previous, debug, retry);
    for dev in &mut found {
        scan.read(dev)
    }
    Some(found)
}
#[test]
#[ignore = "Requires EVO80 2.4G hardware"]
fn evo80_live() {
    let items = poll(true, true, &[]).unwrap();
    assert!(items.iter().any(
        |d| matches!(d.adapter,Some(Adapter::Receiver(p)) if p.protocol=="evo_via")
            && matches!(d.reading, Live(Level::Percent(1..=100), ..))
    ));
}
