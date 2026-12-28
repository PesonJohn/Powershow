//! Only the child process initializes Tauri and WebView2. Its two inherited
//! pipes carry snapshots in one direction and a fixed set of actions in the other.
use crate::{
    battery::{Charge, Level, Reading},
    state::Model,
};
use serde_json::json;
use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
};
use tauri::{Emitter, Manager};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const ACTION: u32 = WM_APP + 10;
pub const CLOSED: u32 = WM_APP + 11;
#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(usize)]
pub enum Action {
    Ready,
    Refresh,
    ToggleStartup,
    ToggleAlerts,
}

pub struct Window {
    pub pid: u32,
    input: Sender<String>,
}

impl Window {
    pub fn start(hwnd: HWND) -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--gui")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (input, rx) = mpsc::channel::<String>();
        thread::spawn(move || {
            for msg in rx {
                if writeln!(stdin, "{msg}").is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(action) = serde_json::from_str::<Action>(&line) {
                    unsafe {
                        PostMessageW(hwnd, ACTION, action as usize, pid as isize);
                    }
                }
            }
        });
        thread::spawn(move || {
            let failed = child.wait().map_or(true, |s| !s.success());
            unsafe {
                PostMessageW(hwnd, CLOSED, pid as usize, failed as isize);
            }
        });
        Ok(Self { pid, input })
    }
    pub fn focus(&self) {
        let _ = self.input.send("focus".into());
    }
    pub fn publish(&self, m: &Model) {
        let _ = self.input.send(snapshot(m).to_string());
    }
}

fn snapshot(m: &Model) -> serde_json::Value {
    let devices: Vec<_> = m
        .current
        .iter()
        .map(|d| {
            let (status, level, charge) = match d.reading {
                Reading::Live(n, c, _) => ("live", Some(n), Some(c)),
                Reading::Connected => ("connected", None, None),
                Reading::Offline => ("offline", None, None),
                Reading::Timeout => ("timeout", None, None),
                Reading::Unsupported => ("unsupported", None, None),
                Reading::Unknown => ("unknown", None, None),
            };
            json!({"id":format!("{:016x}",crate::state::history_key(&d.key)),"name":d.name,
            "kind":d.kind.title(),"source":d.source.title(),"status":status,"level":level.and_then(Level::percent),
            "precision":level.map(Level::precision),"estimated":matches!(level,Some(Level::Approx(_))),
            "report":{
                "history":if level.is_none() {
                    m.last_reading(d).map(|(n,at)|json!({"value":n.label(),"at":at}))
                } else {None},
                "system":if level.is_none() {d.cached} else {None},
                "detail":d.diagnostic.as_ref().map(|x|x.detail.clone()).or_else(||match d.adapter {
                    Some(crate::battery::Adapter::Receiver(p))=>Some(p.description()),
                    _=>None,
                })
            },
            "charge":charge.map(Charge::title),"charging":charge==Some(Charge::Charging),
            "low":charge==Some(Charge::Discharging) && level.and_then(Level::percent).is_some_and(|n|n<=20),"value":d.value(),"caption":m.caption(d),"explain":d.explain()})
        })
        .collect();
    json!({"devices":devices,"updated":m.updated,"busy":m.busy,"failed":m.failed,
        "localProfiles":crate::database::DB.local.ok(),"startup":m.startup,"alerts":!m.muted,"version":env!("CARGO_PKG_VERSION")})
}

#[tauri::command]
fn dispatch(action: Action) -> Result<(), String> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", json!(action))
        .and_then(|_| out.flush())
        .map_err(|e| e.to_string())
}

pub fn run() {
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![dispatch])
        .setup(|app| {
            let handle = app.handle().clone();
            let window = app.get_webview_window("main").unwrap();
            thread::spawn(move || {
                for line in io::stdin().lock().lines().map_while(Result::ok) {
                    if line == "focus" {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    } else if let Ok(state) = serde_json::from_str::<serde_json::Value>(&line) {
                        let _ = window.emit("snapshot", state);
                    }
                }
                // The tray has exited or the parent pipe was lost.
                handle.exit(0);
            });
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_has_no_fabricated_devices() {
        let s = snapshot(&Model::default());
        assert!(s["devices"].as_array().unwrap().is_empty());
        assert!(serde_json::from_str::<Action>("\"run\"").is_err());
    }
    #[test]
    fn basic_reports_are_informational_only() {
        use crate::battery::{Kind, Peripheral, Source};
        let mut m = Model::default();
        m.current.push(Peripheral {
            key: "not-a-public-id".into(),
            name: "Wireless Controller".into(),
            kind: Kind::Gamepad,
            adapter: None,
            source: Source::Bluetooth,
            reading: Reading::Unsupported,
            cached: None,
            diagnostic: Some(crate::controller::Diagnostic {
                detail: "054C:09CC · HID 547 B".into(),
                note: "basic",
                basic_sony: true,
            }),
        });
        let d = &snapshot(&m)["devices"][0];
        assert_eq!(d["report"]["detail"], "054C:09CC · HID 547 B");
        assert_eq!(d["explain"], "basic");
        assert!(d["level"].is_null());
        assert!(!d.to_string().contains("not-a-public-id"));
        assert!(serde_json::from_value::<Action>(json!({"sony":d["id"]})).is_err());
        assert!(matches!(
            serde_json::from_value::<Action>(json!("refresh")),
            Ok(Action::Refresh)
        ));
    }
    #[test]
    fn live_ordinal_and_estimated_are_distinct() {
        use crate::battery::{Kind, Method, Peripheral, Source};
        let mut m = Model::default();
        m.current.push(Peripheral {
            key: "pad".into(),
            name: "Pad".into(),
            kind: Kind::Gamepad,
            adapter: None,
            diagnostic: None,
            source: Source::Bluetooth,
            cached: None,
            reading: Reading::Live(Level::Steps(3, 4), Charge::Discharging, Method::Nintendo),
        });
        let d = &snapshot(&m)["devices"][0];
        assert!(d["level"].is_null());
        assert_eq!(d["value"], "高");
        assert_eq!(d["status"], "live");
        assert_eq!(d["precision"], "电量档位");
        m.current[0].reading = Reading::Live(Level::Approx(15), Charge::Unknown, Method::Sony);
        let d = &snapshot(&m)["devices"][0];
        assert_eq!(d["value"], "约 15%");
        assert_eq!(d["estimated"], true);
        assert_eq!(d["low"], false);
        assert_eq!(d["charge"], "充电状态未知");
    }
    #[test]
    fn stale_battery_is_a_caption_and_never_a_live_percentage() {
        use crate::battery::{Kind, Peripheral, Source};
        let mut m = Model::default();
        m.current.push(Peripheral {
            key: "raw-container-id".into(),
            name: "Headset".into(),
            kind: Kind::Headset,
            adapter: None,
            diagnostic: None,
            source: Source::Bluetooth,
            reading: Reading::Offline,
            cached: Some(12),
        });
        let payload = snapshot(&m);
        let device = &payload["devices"][0];
        assert!(device["level"].is_null());
        assert_eq!(device["status"], "offline");
        assert_eq!(device["caption"], "系统记录 12%");
        assert_eq!(device["report"]["system"], 12);
        assert!(device["report"]["history"].is_null());
        let mut live = m.current[0].clone();
        live.reading = Reading::Live(
            Level::Approx(45),
            Charge::Discharging,
            crate::battery::Method::GameController,
        );
        let offline = m.current[0].clone();
        m.update(Some(vec![live]));
        let fresh = snapshot(&m);
        assert!(fresh["devices"][0]["report"]["system"].is_null());
        let at = m.updated;
        m.update(Some(vec![offline]));
        let stale = snapshot(&m);
        let device = &stale["devices"][0];
        assert_eq!(
            device["report"]["history"],
            json!({"value":"约 45%","at":at})
        );
        assert_eq!(device["report"]["system"], 12);
        assert!(device["level"].is_null());
        assert!(!payload.to_string().contains("raw-container-id"));
    }
}
