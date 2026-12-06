//! JSON config files in the app-data directory (atomic writes).

use dbk2jp::MachineConfig;
use engrave_core::MarkSettings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub settings: MarkSettings,
}

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Store { dir }
    }

    pub fn machine_path(&self) -> PathBuf {
        self.dir.join("machine.json")
    }

    /// Missing or unreadable file gives `MachineConfig::default()`.
    pub fn machine(&self) -> MachineConfig {
        let Ok(s) = std::fs::read_to_string(self.machine_path()) else { return MachineConfig::default() };
        serde_json::from_str(&s)
            .or_else(|_| MachineConfig::from_prototype_json(&s))
            .unwrap_or_default()
    }

    pub fn save_machine(&self, c: &MachineConfig) -> Result<(), String> {
        write_json(&self.machine_path(), c)
    }

    pub fn presets(&self) -> Vec<Preset> {
        std::fs::read_to_string(self.dir.join("presets.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_presets(&self, p: &[Preset]) -> Result<(), String> {
        write_json(&self.dir.join("presets.json"), &p)
    }
}

/// Write to a temp file in the same directory, then rename over the target.
pub(crate) fn write_json<T: Serialize + ?Sized>(path: &Path, v: &T) -> Result<(), String> {
    let dir = path.parent().ok_or("bad path")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename to {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opengalvo-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn missing_files_give_defaults() {
        let s = Store::new(tmp("missing"));
        assert_eq!(s.machine(), MachineConfig::default());
        assert!(s.presets().is_empty());
    }

    #[test]
    fn machine_and_presets_round_trip_without_temp_leftovers() {
        let dir = tmp("rt");
        let s = Store::new(dir.clone());
        let mut c = MachineConfig::default();
        c.field_mm = 150.0;
        c.negate_x = true;
        s.save_machine(&c).unwrap();
        assert_eq!(s.machine(), c);
        let p = vec![Preset { name: "Wood".into(), settings: MarkSettings::default() }];
        s.save_presets(&p).unwrap();
        assert_eq!(s.presets(), p);
        assert!(!dir.join("machine.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_falls_back_to_default() {
        let dir = tmp("bad");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("machine.json"), "{nope").unwrap();
        std::fs::write(dir.join("presets.json"), "{nope").unwrap();
        let s = Store::new(dir.clone());
        assert_eq!(s.machine(), MachineConfig::default());
        assert!(s.presets().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
