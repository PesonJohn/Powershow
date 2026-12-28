use crate::{
    battery::{Charge, Level, Method, Reading, Source},
    controller::{self, Diagnostic},
    database::{Id, PadProfile, DB},
};
use std::{
    mem::zeroed,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::{
        DeviceAndDriverInstallation::*,
        HumanInterfaceDevice::*,
        Properties::{DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING},
    },
    Foundation::*,
    Storage::FileSystem::*,
    System::{Threading::*, IO::*},
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub struct Port {
    path: Vec<u16>,
    pub container: String,
    pub page: u16,
    pub usage: u16,
    pub input: usize,
    pub output: usize,
    pub standard: bool,
    pub gamepad: bool,
    pub id: Option<Id>,
    pub profile: Option<PadProfile>,
}
fn charge(flags: &[u16]) -> Charge {
    match (
        flags.contains(&0x44),
        flags.contains(&0x45),
        flags.contains(&0x46),
    ) {
        (true, false, false) => Charge::Charging,
        (false, true, false) => Charge::Discharging,
        (false, false, true) => Charge::Full,
        _ => Charge::Unknown,
    }
}
fn standard_level(page: u16, raw: u32, min: i32, max: i32) -> Option<Level> {
    if page == 0x85 {
        // Relative State of Charge already uses percent, even in an 8-bit field.
        return (raw <= 100 && (min..=max).contains(&(raw as i32)))
            .then_some(Level::Percent(raw as u8));
    }
    percent(raw, min, max)
}
fn percent(value: u32, min: i32, max: i32) -> Option<Level> {
    let raw = i64::from(value);
    let lo = i64::from(min);
    let hi = i64::from(max);
    if min < 0 || lo >= hi || raw < lo || raw > hi {
        return None;
    }
    if (min, max) == (0, 100) {
        return Some(Level::Percent(value as u8));
    }
    if hi - lo <= 10 {
        return Some(Level::Steps((raw - lo) as u8, (hi - lo) as u8));
    }
    Some(Level::Approx(
        (((raw - lo) * 100 + (hi - lo) / 2) / (hi - lo)) as u8,
    ))
}

// USB HID Generic Device Controls / Battery Strength. Only read a report
// explicitly declared by the descriptor. Never send a vendor command here.
unsafe fn strength(
    data: PHIDP_PREPARSED_DATA,
    ty: HIDP_REPORT_TYPE,
) -> Option<(u16, u16, HIDP_VALUE_CAPS)> {
    // Generic Device / Battery Strength, Battery System / Relative State of Charge.
    for (page, usage) in [(6, 0x20), (0x85, 0x64), (0x0d, 0x3b)] {
        let mut n = 1;
        let mut cap: HIDP_VALUE_CAPS = zeroed();
        if HidP_GetSpecificValueCaps(ty, page, 0, usage, &mut cap, &mut n, data)
            == HIDP_STATUS_SUCCESS
            && n == 1
            && cap.IsAbsolute != 0
            && cap.LogicalMin >= 0
            && cap.LogicalMax > cap.LogicalMin
        {
            return Some((page, usage, cap));
        }
    }
    None
}
fn open(path: &[u16], access: u32) -> Option<Handle> {
    unsafe {
        let h = CreateFileW(
            path.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            0,
        );
        (h != INVALID_HANDLE_VALUE).then(|| Handle(h))
    }
}
fn instance(path: &[u16]) -> Option<String> {
    let mut words = [0u16; 512];
    let mut len = std::mem::size_of_val(&words) as u32;
    let mut typ = 0;
    if unsafe {
        CM_Get_Device_Interface_PropertyW(
            path.as_ptr(),
            &DEVPKEY_Device_InstanceId,
            &mut typ,
            words.as_mut_ptr().cast(),
            &mut len,
            0,
        )
    } != CR_SUCCESS
        || typ != DEVPROP_TYPE_STRING
    {
        return None;
    }
    let n = words.iter().position(|&v| v == 0)?;
    Some(String::from_utf16_lossy(&words[..n]).to_ascii_lowercase())
}
pub fn enumerate(nodes: &std::collections::HashMap<String, String>) -> Option<Vec<Port>> {
    unsafe {
        let mut guid = zeroed();
        HidD_GetHidGuid(&mut guid);
        let mut n = 0;
        if CM_Get_Device_Interface_List_SizeW(&mut n, &guid, null(), 0) != CR_SUCCESS {
            return None;
        }
        let mut list = vec![0; n as usize];
        if CM_Get_Device_Interface_ListW(&guid, null(), list.as_mut_ptr(), n, 0) != CR_SUCCESS {
            return None;
        }
        let mut all = Vec::new();
        for s in list.split(|v| *v == 0).filter(|s| !s.is_empty()) {
            let name = String::from_utf16_lossy(s).to_ascii_lowercase();
            let Some((id, _)) = name.trim_start_matches(r"\\?\").rsplit_once("#{") else {
                continue;
            };
            let mut path = s.to_vec();
            path.push(0);
            let fallback = id.replace('#', "\\");
            let key = instance(&path)
                .filter(|k| nodes.contains_key(k))
                .unwrap_or(fallback);
            let Some(container) = nodes.get(&key) else {
                continue;
            };
            let Some(h) = open(&path, 0) else { continue };
            let mut data = 0;
            if HidD_GetPreparsedData(h.0, &mut data) == 0 {
                continue;
            }
            let mut caps: HIDP_CAPS = zeroed();
            let status = HidP_GetCaps(data, &mut caps);
            let standard = [HidP_Feature, HidP_Input]
                .iter()
                .any(|&ty| strength(data, ty).is_some());
            HidD_FreePreparsedData(data);
            if status != HIDP_STATUS_SUCCESS {
                continue;
            }
            let mut attr: HIDD_ATTRIBUTES = zeroed();
            attr.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
            let gamepad = caps.UsagePage == 1 && matches!(caps.Usage, 4 | 5);
            let id = if HidD_GetAttributes(h.0, &mut attr) != 0
                && attr.VendorID != 0
                && attr.ProductID != 0
            {
                Some(Id(attr.VendorID, attr.ProductID))
            } else {
                Id::from_node(&key)
            };
            let profile = id.filter(|_| gamepad).and_then(|id| DB.pad(id));
            all.push(Port {
                gamepad,
                id,
                profile,
                standard,
                path,
                container: container.clone(),
                page: caps.UsagePage,
                usage: caps.Usage,
                input: caps.InputReportByteLength.into(),
                output: caps.OutputReportByteLength.into(),
            });
        }
        Some(all)
    }
}
pub struct Device<'a> {
    handle: Handle,
    port: &'a Port,
    debug: bool,
    timeout: std::cell::Cell<bool>,
}
impl Port {
    // Open a shared, read-only handle. Accept the reports already being
    // transmitted without triggering a different mode on the controller.
    pub fn controller_reading(
        &self,
        source: Source,
        diag: &mut Option<Diagnostic>,
    ) -> Option<Reading> {
        if !self.gamepad {
            return None;
        }
        let protocol = self.profile.map(|p| p.protocol);
        let model = self
            .id
            .map(|Id(v, p)| format!("{v:04X}:{p:04X}"))
            .unwrap_or_else(|| "ID 未知".into());
        let mut info = Diagnostic {
            detail: format!(
                "{} · {} · HID {} B",
                model,
                self.profile
                    .map(|p| if p.builtin {
                        p.protocol.title().to_owned()
                    } else {
                        format!("{}（本地规则）", p.protocol.title())
                    })
                    .unwrap_or_else(|| "通用手柄".into()),
                self.input
            ),
            note: "未能打开手柄接口。可能被其他程序独占，或设备已断开。",
            basic_sony: false,
        };
        let read = || -> Option<Device<'_>> {
            Some(Device {
                handle: open(&self.path, GENERIC_READ)?,
                port: self,
                debug: false,
                timeout: std::cell::Cell::new(false),
            })
        };
        if !(1..=4096).contains(&self.input) {
            info.note = "手柄未声明可用的输入报告。";
            *diag = Some(info);
            return None;
        }
        let Some(d) = read() else {
            *diag = Some(info);
            return None;
        };
        let mut buf = vec![0; self.input];
        let mut basic = false;
        let mut invalid = false;
        let mut last = None;
        // Limit total time even if the controller interleaves different reports.
        let end = Instant::now() + Duration::from_millis(220);
        for _ in 0..24 {
            let ms = end
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(120) as u32;
            if ms == 0 {
                break;
            }
            let Some(n) = d.transfer(&mut buf, Transfer::Input, ms) else {
                break;
            };
            if n == 0 || n > buf.len() {
                break;
            }
            last = Some((buf[0], n));
            if let Some(value) = controller::decode(protocol, source, &buf[..n]) {
                info.detail.push_str(&format!(" · 0x{:02X}", buf[0]));
                info.note = "已收到有效手柄电池报告。";
                *diag = Some(info);
                return Some(value);
            }
            if source == Source::Bluetooth && buf[0] == 1 {
                basic = true
            } else if matches!(buf[0], 0x11..=0x19 | 0x31) {
                invalid = true
            }
        }
        if let Some((id, n)) = last {
            info.detail.push_str(&format!(" · 0x{id:02X} / {n} B"))
        }
        info.basic_sony = basic
            && !invalid
            && matches!(
                protocol,
                Some(controller::Controller::DualSense | controller::Controller::DualShock4)
            );
        info.note = if invalid {
            "手柄发来的电量数据未通过校验，已忽略。请稍后刷新。"
        } else if info.basic_sony {
            "当前蓝牙模式只提供按键和摇杆信息。PowerShow 会自动检查电量，也可以用 USB 数据线连接后查看。"
        } else if last.is_none() {
            "手柄接口已打开，但未收到输入报告。请唤醒手柄并刷新。"
        } else {
            "已收到手柄数据，暂时没有匹配的电量格式。"
        };
        if diag.as_ref().is_none_or(|prev| !prev.basic_sony) {
            *diag = Some(info)
        }
        None
    }
    pub fn level(&self) -> Option<Reading> {
        if !self.standard {
            return None;
        }
        let h = open(&self.path, 0)?;
        unsafe {
            let mut data = 0;
            if HidD_GetPreparsedData(h.0, &mut data) == 0 {
                return None;
            }
            let mut caps = zeroed();
            let status = HidP_GetCaps(data, &mut caps);
            let value = [HidP_Feature, HidP_Input].into_iter().find_map(|ty| {
                if status != HIDP_STATUS_SUCCESS {
                    return None;
                }
                let (page, usage, cap) = strength(data, ty)?;
                let len = if ty == HidP_Input {
                    caps.InputReportByteLength
                } else {
                    caps.FeatureReportByteLength
                };
                if len == 0 {
                    return None;
                }
                let mut buf = vec![0u8; len as usize];
                buf[0] = cap.ReportID;
                let ok = if ty == HidP_Input {
                    HidD_GetInputReport(h.0, buf.as_mut_ptr().cast(), len.into())
                } else {
                    HidD_GetFeature(h.0, buf.as_mut_ptr().cast(), len.into())
                };
                let mut raw = 0;
                if ok == 0
                    || buf[0] != cap.ReportID
                    || HidP_GetUsageValue(
                        ty,
                        page,
                        cap.LinkCollection,
                        usage,
                        &mut raw,
                        data,
                        buf.as_ptr(),
                        len.into(),
                    ) != HIDP_STATUS_SUCCESS
                {
                    return None;
                }
                let level = standard_level(page, raw, cap.LogicalMin, cap.LogicalMax)?;
                let mut flags = [0u16; 32];
                let mut count = flags.len() as u32;
                let state = if HidP_GetUsages(
                    ty,
                    0x85,
                    cap.LinkCollection,
                    flags.as_mut_ptr(),
                    &mut count,
                    data,
                    buf.as_mut_ptr(),
                    len.into(),
                ) == HIDP_STATUS_SUCCESS
                    && (count as usize) <= flags.len()
                {
                    charge(&flags[..count as usize])
                } else {
                    Charge::Unknown
                };
                Some(Reading::Live(level, state, Method::Hid))
            });
            HidD_FreePreparsedData(data);
            value
        }
    }
    pub fn connect(&self, debug: bool) -> Option<Device<'_>> {
        Some(Device {
            handle: open(&self.path, GENERIC_READ | GENERIC_WRITE)?,
            port: self,
            debug,
            timeout: std::cell::Cell::new(false),
        })
    }
}

#[test]
fn hid_strength_respects_logical_range() {
    assert_eq!(standard_level(0x85, 80, 0, 255), Some(Level::Percent(80)));
    assert_eq!(standard_level(0x85, 255, 0, 255), None);
    assert_eq!(charge(&[0x44, 0x45]), Charge::Unknown);
    assert_eq!(charge(&[0x44]), Charge::Charging);
    assert_eq!(charge(&[0x45]), Charge::Discharging);
    assert_eq!(charge(&[]), Charge::Unknown);
    assert_eq!(percent(128, 0, 255), Some(Level::Approx(50)));
    assert_eq!(percent(3, 1, 5), Some(Level::Steps(2, 4)));
    assert_eq!(percent(255, 0, 100), None);
    assert_eq!(percent(0, 0, 0), None);
}

#[derive(Clone, Copy)]
enum Transfer {
    Input,
    Output,
}
impl Device<'_> {
    pub fn timed_out(&self) -> bool {
        self.timeout.get()
    }
    // Each request has its own event. Never let the OS retain a pointer to a dropped buffer.
    fn transfer(&self, buf: &mut [u8], op: Transfer, ms: u32) -> Option<usize> {
        unsafe {
            let raw = CreateEventW(null(), 1, 0, null());
            if raw == 0 {
                return None;
            }
            let event = Handle(raw);
            let mut ov: OVERLAPPED = zeroed();
            ov.hEvent = event.0;
            let h = self.handle.0;
            let ok = match op {
                Transfer::Output => WriteFile(h, buf.as_ptr(), buf.len() as _, null_mut(), &mut ov),
                Transfer::Input => {
                    ReadFile(h, buf.as_mut_ptr(), buf.len() as _, null_mut(), &mut ov)
                }
            };
            if ok == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    if self.debug {
                        println!("io {}", GetLastError())
                    }
                    return None;
                }
                if WaitForSingleObject(event.0, ms) != WAIT_OBJECT_0 {
                    self.timeout.set(true);
                    if self.debug {
                        println!("timeout write={}", matches!(op, Transfer::Output))
                    }
                    CancelIoEx(h, &ov);
                    let mut done = 0;
                    GetOverlappedResult(h, &ov, &mut done, 1);
                    return None;
                }
            }
            let mut done = 0;
            (GetOverlappedResult(h, &ov, &mut done, 1) != 0).then_some(done as usize)
        }
    }
    pub fn query(&self, cmd: &[u8], matches: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        if cmd.len() > self.port.output || self.port.input == 0 {
            return None;
        }
        if self.debug {
            println!("request {:02X?}", &cmd[..cmd.len().min(14)]);
        }
        let mut out = vec![0; self.port.output];
        out[..cmd.len()].copy_from_slice(cmd);
        if self.transfer(&mut out, Transfer::Output, 1200)? != out.len() {
            return None;
        }
        let until = Instant::now() + Duration::from_millis(1100);
        let mut buf = vec![0; self.port.input];
        while Instant::now() < until {
            let n = self.transfer(
                &mut buf,
                Transfer::Input,
                until.saturating_duration_since(Instant::now()).as_millis() as u32,
            )?;
            if self.debug {
                println!("  response {:02X?}", &buf[..n.min(16)])
            }
            if matches(&buf[..n]) {
                buf.truncate(n);
                return Some(buf);
            }
        }
        None
    }
}
