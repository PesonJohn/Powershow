use crate::battery::Reading::{self, *};
use crate::battery::{Adapter, Charge, Level, Peripheral};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn age(at: u64) -> String {
    let min = now().saturating_sub(at) / 60;
    match min {
        0 => "刚刚".into(),
        1..=59 => format!("{min} 分钟前"),
        60..=1439 => format!("{} 小时前", min / 60),
        _ => format!("{} 天前", min / 1440),
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct History {
    last: Option<(Level, u64)>,
    warned: bool,
}
impl History {
    fn apply(&mut self, r: Reading, ts: u64) -> bool {
        if let Live(level, charge, _) = r {
            self.last = Some((level, ts));
            if level.percent().is_some_and(|n| n >= 25)
                || matches!(level,Level::Steps(n,max) if n==max)
            {
                self.warned = false;
            }
            // Never infer discharge from a missing charge flag. Ordinal scales
            // do not establish the user's percentage threshold.
            if level.percent().is_some_and(|n| n <= 20)
                && charge == Charge::Discharging
                && !self.warned
            {
                self.warned = true;
                return true;
            }
        }
        false
    }
    fn encode(self) -> String {
        let Some((level, t)) = self.last else {
            return String::new();
        };
        let n = match level {
            Level::Percent(n) => n.to_string(),
            Level::Approx(n) => format!("~{n}"),
            Level::Steps(n, max) => format!("{n}/{max}"),
        };
        format!("{n} {t} {}\n", u8::from(self.warned))
    }
    fn parse(line: &str) -> Option<Self> {
        let mut it = line.split_whitespace();
        let raw = it.next()?;
        let level = if let Some((n, max)) = raw.split_once('/') {
            let (n, max) = (n.parse::<u8>().ok()?, max.parse::<u8>().ok()?);
            if n > max || max == 0 || max > 10 {
                return None;
            }
            Level::Steps(n, max)
        } else {
            let n = raw.strip_prefix('~').unwrap_or(raw).parse::<u8>().ok()?;
            if n > 100 {
                return None;
            }
            if raw.starts_with('~') {
                Level::Approx(n)
            } else {
                Level::Percent(n)
            }
        };
        let t: u64 = it.next()?.parse().ok()?;
        if t == 0 {
            return None;
        }
        Some(Self {
            last: Some((level, t)),
            warned: it.next()? == "1",
        })
    }
}

fn state_path(file: &str) -> Option<PathBuf> {
    // Keep simulated readings and preferences out of the user's profile.
    if cfg!(test) {
        return None;
    }
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("PowerShow")
            .join(file),
    )
}
pub fn history_key(key: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    hash.finish()
}
#[derive(Default)]
pub struct Model {
    pub current: Vec<Peripheral>,
    history: BTreeMap<u64, History>,
    pub busy: bool,
    pub updated: u64,
    pub failed: bool,
    pub pending: bool,
    pub startup: bool,
    pub muted: bool,
}
impl Model {
    pub fn load() -> Self {
        let mut model = Self::default();
        if let Some(s) = state_path("battery-v2.txt").and_then(|p| fs::read_to_string(p).ok()) {
            for line in s.lines() {
                if let Some((key, val)) = line.split_once(' ') {
                    if let (Ok(k), Some(h)) = (key.parse(), History::parse(val)) {
                        model.history.insert(k, h);
                    }
                }
            }
        }
        model.muted = state_path("notifications-off").is_some_and(|p| p.exists());
        model
    }
    pub fn toggle_alerts(&mut self) {
        if let Some(path) = state_path("notifications-off") {
            let _ = fs::create_dir_all(path.parent().unwrap());
            if self.muted {
                let _ = fs::remove_file(&path);
            } else {
                let _ = fs::write(&path, []);
            }
            self.muted = path.exists();
        }
    }
    fn merge(&mut self, mut found: Vec<Peripheral>, now: u64) -> String {
        let mut alerts = Vec::new();
        for dev in &found {
            let h = self.history.entry(history_key(&dev.key)).or_default();
            if h.apply(dev.reading, now) && !self.muted {
                alerts.push(format!("{} 剩余 {}", dev.name, dev.value()));
            }
            if self.muted {
                h.warned = false;
            }
        }
        for mut old in self.current.drain(..) {
            // PnP can arrive before Windows.Gaming.Input resolves the controller.
            if old.key.starts_with("xbox-pending:") {
                continue;
            }
            if !found.iter().any(|d| d.key == old.key) {
                old.reading = Offline;
                old.diagnostic = None;
                found.push(old)
            }
        }
        self.current = found;
        self.updated = now;
        alerts.join("\n")
    }
    pub fn update(&mut self, scan: Option<Vec<Peripheral>>) -> String {
        self.busy = false;
        self.failed = scan.is_none();
        let Some(found) = scan else {
            for d in &mut self.current {
                d.reading = Unknown;
                d.diagnostic = None;
            }
            return String::new();
        };
        if self.updated == 0 && self.history.is_empty() {
            if let Some(s) = state_path("battery-v1.txt").and_then(|p| fs::read_to_string(p).ok()) {
                for d in &found {
                    let Some(Adapter::Receiver(profile)) = d.adapter else {
                        continue;
                    };
                    let Some(index) =
                        crate::protocols::receiver(&profile.protocol).and_then(|p| p.legacy)
                    else {
                        continue;
                    };
                    if let Some(h) = s.lines().nth(index).and_then(History::parse) {
                        self.history.insert(history_key(&d.key), h);
                    }
                }
            }
        }
        let alerts = self.merge(found, now());
        if let Some(path) = state_path("battery-v2.txt") {
            use std::fmt::Write;
            let mut content = String::new();
            for (key, h) in &self.history {
                if h.last.is_some() {
                    let _ = write!(content, "{} {}", key, h.encode());
                }
            }
            let _ = fs::create_dir_all(path.parent().unwrap());
            let _ = fs::write(path, content);
        }
        alerts
    }
    pub fn last_reading(&self, d: &Peripheral) -> Option<(Level, u64)> {
        self.history.get(&history_key(&d.key)).and_then(|h| h.last)
    }
    pub fn caption(&self, d: &Peripheral) -> String {
        if let Live(_, _, method) = d.reading {
            return method.title().into();
        }
        if let Some((n, t)) = self.last_reading(d) {
            return format!("上次 {} · {}", n.label(), age(t));
        }
        if let Some(n) = d.cached {
            return format!("系统记录 {n}%");
        }
        match d.reading {
            Connected => "暂无电量数据",
            Timeout => "接收器已识别",
            Offline => "暂无电量记录",
            Unsupported => "未提供电量",
            _ => "等待读取",
        }
        .into()
    }
    pub fn tip(&self) -> String {
        if self.current.is_empty() {
            return "PowerShow · 暂无设备".into();
        }
        self.current
            .iter()
            .map(|d| format!("{}  {}", d.name, d.value()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_history_follows_key_not_position() {
        let make = |key: &str, r| Peripheral {
            key: key.into(),
            name: "同名设备".into(),
            source: crate::battery::Source::Bluetooth,
            kind: crate::battery::Kind::Other,
            adapter: None,
            diagnostic: None,
            reading: r,
            cached: None,
        };
        let mut m = Model::default();
        assert!(!m
            .merge(
                vec![
                    make(
                        "a",
                        Live(
                            Level::Percent(15),
                            Charge::Discharging,
                            crate::battery::Method::Receiver
                        )
                    ),
                    make(
                        "b",
                        Live(
                            Level::Percent(87),
                            Charge::Discharging,
                            crate::battery::Method::Receiver
                        )
                    )
                ],
                1
            )
            .is_empty());
        assert!(m
            .merge(
                vec![
                    make("b", Unknown),
                    make(
                        "a",
                        Live(
                            Level::Percent(15),
                            Charge::Discharging,
                            crate::battery::Method::Receiver
                        )
                    ),
                    make("c", Offline)
                ],
                2
            )
            .is_empty());
        assert!(m.caption(&m.current[0]).contains("87%"));
        m.merge(vec![], 3);
        assert!(m.current.iter().all(|d| d.reading == Offline));
    }
    #[test]
    fn threshold_and_restart() {
        let mut h = History::default();
        assert!(h.apply(
            Live(
                Level::Percent(18),
                Charge::Discharging,
                crate::battery::Method::Receiver
            ),
            1
        ));
        let mut h = History::parse(&h.encode()).unwrap();
        for n in [19, 21, 20, 24, 18] {
            assert!(!h.apply(
                Live(
                    Level::Percent(n),
                    Charge::Discharging,
                    crate::battery::Method::Receiver
                ),
                2
            ))
        }
        assert!(!h.apply(
            Live(
                Level::Percent(25),
                Charge::Charging,
                crate::battery::Method::Receiver
            ),
            3
        ));
        assert!(!h.apply(
            Live(
                Level::Percent(20),
                Charge::Charging,
                crate::battery::Method::Receiver
            ),
            4
        ));
        assert!(h.apply(
            Live(
                Level::Percent(20),
                Charge::Discharging,
                crate::battery::Method::Receiver
            ),
            5
        ));
    }
    #[test]
    fn stale_never_alerts() {
        let mut h = History::default();
        h.apply(
            Live(
                Level::Percent(15),
                Charge::Charging,
                crate::battery::Method::Receiver,
            ),
            55,
        );
        for r in [Offline, Unsupported, Unknown] {
            assert!(!h.apply(r, 80));
            assert_eq!(h.last, Some((Level::Percent(15), 55)));
        }
    }
    #[test]
    fn ordinal_and_approx_history_and_unknown_charging() {
        use crate::battery::Method;
        for level in [Level::Approx(15), Level::Steps(1, 4), Level::Percent(10)] {
            let mut h = History::default();
            assert!(!h.apply(Live(level, Charge::Unknown, Method::Hid), 55));
            assert_eq!(History::parse(&h.encode()), Some(h));
        }
        let mut h = History::default();
        assert!(!h.apply(
            Live(Level::Steps(0, 4), Charge::Discharging, Method::Nintendo),
            55
        ));
        assert!(h.apply(
            Live(Level::Percent(0), Charge::Discharging, Method::Receiver),
            56
        ));
        assert_eq!(
            History::parse("81 99 0").unwrap().last,
            Some((Level::Percent(81), 99))
        );
    }
    #[test]
    fn corrupt_cache() {
        for s in ["", "-1 10 1", "200 52 0", "17 0 0", "5/4 99 0", "~101 99 0"] {
            assert_eq!(History::parse(s), None)
        }
    }
}
