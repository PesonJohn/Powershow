//! Model profiles are separate from executable readers. Local aliases can only
//! select passive controller parsers, never vendor requests or feature reads.
use crate::{battery::Kind, controller::Controller};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Id(pub u16, pub u16);
fn hex(s: &str) -> Option<u16> {
    if s.len() != 4 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u16::from_str_radix(s, 16).ok()
}
impl Id {
    pub fn parse(s: &str) -> Option<Self> {
        let (v, p) = s.split_once(':')?;
        Some(Self(hex(v)?, hex(p)?))
    }
    // HID paths can include the Bluetooth vendor source (0001/0002).
    pub fn from_node(s: &str) -> Option<Self> {
        let model = s
            .split('\\')
            .find(|part| part.contains("vid_") || part.contains("vid&"))?;
        let (v, p) = if let Some((_, s)) = model.split_once("vid_") {
            s.split_once("&pid_")?
        } else {
            let (v, p) = model.split_once("vid&")?.1.split_once("_pid&")?;
            let v = if v.len() == 8 && (v.starts_with("0001") || v.starts_with("0002")) {
                v.get(4..)?
            } else {
                v
            };
            (v, p)
        };
        Some(Self(hex(v)?, hex(p.split('&').next()?)?))
    }
}
impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(d)?)
            .ok_or_else(|| serde::de::Error::custom("expected VVVV:PPPP"))
    }
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Evidence {
    Verified,
    Pending,
    Timeout,
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Receiver {
    id: Id,
    pub name: String,
    pub kind: Kind,
    requires_name: Option<String>,
    pub protocol: String,
    interface: (String, String, usize, usize),
    verification: Evidence,
}
impl Receiver {
    pub fn description(&self) -> String {
        let Id(vid, pid) = self.id;
        format!("{vid:04X}:{pid:04X} · {}", self.protocol)
    }
    pub fn matches(&self, page: u16, usage: u16, input: usize, output: usize) -> bool {
        let (p, u, i, o) = &self.interface;
        hex(p) == Some(page) && hex(u) == Some(usage) && (*i, *o) == (input, output)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    id: Id,
    name: String,
    protocol: Controller,
    verification: Evidence,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u8,
    receivers: Vec<Receiver>,
    controllers: Vec<Model>,
    xbox_receivers: Vec<Id>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Aliases {
    version: u8,
    controllers: Vec<Model>,
}
#[derive(Clone, Copy, Debug)]
pub struct PadProfile {
    pub protocol: Controller,
    pub builtin: bool,
}
pub struct Database {
    receivers: HashMap<Id, Receiver>,
    pads: HashMap<Id, PadProfile>,
    xbox: HashSet<Id>,
    pub local: Result<usize, ()>,
}
impl Database {
    fn add(&mut self, models: Vec<Model>, builtin: bool) -> Result<(), ()> {
        let mut entries = HashMap::new();
        for model in models {
            if model.name.trim().is_empty()
                || model.verification == Evidence::Timeout
                || self.pads.contains_key(&model.id)
                || self.receivers.contains_key(&model.id)
                || self.xbox.contains(&model.id)
                || entries
                    .insert(
                        model.id,
                        PadProfile {
                            protocol: model.protocol,
                            builtin,
                        },
                    )
                    .is_some()
            {
                return Err(());
            }
        }
        self.pads.extend(entries);
        Ok(())
    }
    fn parse(data: &str) -> Result<Self, ()> {
        let file: File = serde_json::from_str(data).map_err(|_| ())?;
        if file.version != 1 {
            return Err(());
        }
        let mut db = Self {
            receivers: HashMap::new(),
            pads: HashMap::new(),
            xbox: HashSet::new(),
            local: Ok(0),
        };
        for id in file.xbox_receivers {
            if !db.xbox.insert(id) {
                return Err(());
            }
        }
        for p in file.receivers {
            if p.name.trim().is_empty()
                || p.requires_name
                    .as_ref()
                    .is_some_and(|s| s.trim().is_empty())
                || hex(&p.interface.0).is_none()
                || hex(&p.interface.1).is_none()
                || p.interface.2 == 0
                || p.interface.3 == 0
                || crate::protocols::receiver(&p.protocol).is_none()
                || db.xbox.contains(&p.id)
                || db.receivers.insert(p.id, p).is_some()
            {
                return Err(());
            }
        }
        db.add(file.controllers, true)?;
        Ok(db)
    }
    fn extend(&mut self, data: &str) -> Result<usize, ()> {
        let aliases: Aliases = serde_json::from_str(data).map_err(|_| ())?;
        if aliases.version != 1 {
            return Err(());
        }
        let n = aliases.controllers.len();
        self.add(aliases.controllers, false)?;
        Ok(n)
    }
    pub fn receiver(&self, model: &str, name: &str) -> Option<&Receiver> {
        let p = self.receivers.get(&Id::from_node(model)?)?;
        if let Some(part) = &p.requires_name {
            if !name.to_lowercase().contains(&part.to_lowercase()) {
                return None;
            }
        }
        Some(p)
    }
    pub fn pad(&self, id: Id) -> Option<PadProfile> {
        self.pads.get(&id).copied()
    }
    pub fn xbox(&self, model: &str) -> bool {
        Id::from_node(model).is_some_and(|id| self.xbox.contains(&id))
    }
}
const BUILTIN: &str = include_str!("../database/devices.json");
pub static DB: LazyLock<Database> = LazyLock::new(|| {
    let mut db = Database::parse(BUILTIN).expect("invalid built-in PowerShow database");
    if let Some(path) = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .map(|p| p.join("PowerShow/controllers-v1.json"))
    {
        use std::io::Read;
        db.local = match std::fs::File::open(path) {
            Ok(file) => {
                let mut s = String::new();
                match file.take(65537).read_to_string(&mut s) {
                    Ok(0..=65536) => db.extend(&s),
                    _ => Err(()),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
            _ => Err(()),
        };
    }
    db
});
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profiles_require_hardware_and_interface() {
        let db = Database::parse(BUILTIN).unwrap();
        let m = db.receiver("vid_046d&pid_c547", "").unwrap();
        assert!(m.matches(0xff00, 2, 20, 20));
        assert!(!m.matches(0xff00, 1, 20, 20));
        assert!(db.receiver("vid_36b0&pid_3002", "other").is_none());
        assert!(db.receiver("vid_36b0&pid_3002", "EVO80").is_some());
        assert!(Database::parse(&BUILTIN.replace("logitech_hidpp", "missing")).is_err());
        assert_eq!(
            Id::from_node(r"hid\{abc}_vid&0002054c_pid&09cc&col01\abc"),
            Some(Id(0x054c, 0x09cc))
        );
        assert_eq!(
            Id::from_node(r"hid\vid_054c&pid_0ce6&mi_01\abc"),
            Some(Id(0x054c, 0x0ce6))
        );
    }
    #[test]
    fn aliases_are_passive_atomic_and_cannot_override() {
        let mut db = Database::parse(BUILTIN).unwrap();
        let entry =
            r#"{"id":"abcd:1234","name":"Pad","protocol":"dualsense","verification":"pending"}"#;
        let one = format!(r#"{{"version":1,"controllers":[{entry}]}}"#);
        assert!(db
            .extend(&one.replace("dualsense", "logitech_hidpp"))
            .is_err());
        assert!(db.extend(&one.replace("abcd:1234", "054c:0ce6")).is_err());
        assert!(db
            .extend(&one.replace(entry, &format!("{entry},{entry}")))
            .is_err());
        assert_eq!(db.extend(&one), Ok(1));
        assert!(!db.pad(Id(0xabcd, 0x1234)).unwrap().builtin);
    }
}
