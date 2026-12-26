//! Launcher configuration persistence (`anomaly_re_launcher.cfg`).

use std::fs;
use std::path::{Path, PathBuf};

use super::{BuildProfile, LauncherError, ModToggle};

#[derive(Debug, Clone)]
pub struct LauncherConfig {
    pub game_root: PathBuf,
    pub log_dir: PathBuf,
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    pub active_build: String,
    pub builds: Vec<BuildProfile>,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            game_root: PathBuf::new(),
            log_dir: PathBuf::from("logs"),
            width: 1280,
            height: 720,
            vsync: true,
            active_build: "Default".into(),
            builds: vec![BuildProfile::default_named("Default")],
        }
    }
}

impl LauncherConfig {
    pub fn config_path() -> PathBuf {
        PathBuf::from("anomaly_re_launcher.cfg")
    }

    pub fn load() -> Option<Self> {
        let text = fs::read_to_string(Self::config_path()).ok()?;
        Some(Self::parse(&text)?)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut cfg = Self::default();
        let mut game_root: Option<PathBuf> = None;
        let mut current_build: Option<String> = None;
        let mut builds: Vec<BuildProfile> = Vec::new();

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(section) = line.strip_prefix('[')
                && let Some(section) = section.strip_suffix(']')
            {
                if let Some(name) = section.strip_prefix("build:") {
                    let name = name.trim();
                    if !name.is_empty() {
                        current_build = Some(name.to_string());
                        if !builds.iter().any(|b| b.name.eq_ignore_ascii_case(name)) {
                            builds.push(BuildProfile::default_named(name));
                        }
                    }
                } else {
                    current_build = None;
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim().trim_matches('"');
            if let Some(build_name) = current_build.as_deref() {
                if k == "mod" {
                    if let Some(toggle) = parse_mod_toggle(v) {
                        if let Some(build) = builds
                            .iter_mut()
                            .find(|b| b.name.eq_ignore_ascii_case(build_name))
                        {
                            build
                                .mods
                                .retain(|m| !m.id.eq_ignore_ascii_case(&toggle.id));
                            build.mods.push(toggle);
                        }
                    }
                }
                continue;
            }
            match k {
                "game_root" => game_root = Some(PathBuf::from(v)),
                "log_dir" => cfg.log_dir = PathBuf::from(v),
                "width" => {
                    if let Ok(w) = v.parse::<u32>() {
                        cfg.width = w.clamp(64, 16_384);
                    }
                }
                "height" => {
                    if let Ok(h) = v.parse::<u32>() {
                        cfg.height = h.clamp(64, 16_384);
                    }
                }
                "vsync" => cfg.vsync = parse_bool(v, true),
                "active_build" => {
                    if !v.trim().is_empty() {
                        cfg.active_build = v.trim().to_string();
                    }
                }
                _ => {}
            }
        }

        cfg.game_root = game_root?;
        if builds.is_empty() {
            builds.push(BuildProfile::default_named("Default"));
        }
        if !builds
            .iter()
            .any(|b| b.name.eq_ignore_ascii_case(&cfg.active_build))
        {
            cfg.active_build = builds[0].name.clone();
        }
        cfg.builds = builds;
        Some(cfg)
    }

    pub fn save(&self) -> Result<(), LauncherError> {
        fs::write(Self::config_path(), self.serialize())
            .map_err(|e| LauncherError::Io(e.to_string()))
    }

    pub fn serialize(&self) -> String {
        let mut body = String::from("# Anomaly_RE launcher config (non-destructive)\n");
        body.push_str(&format!("game_root={}\n", self.game_root.display()));
        body.push_str(&format!("log_dir={}\n", self.log_dir.display()));
        body.push_str(&format!("width={}\n", self.width));
        body.push_str(&format!("height={}\n", self.height));
        body.push_str(&format!("vsync={}\n", if self.vsync { "1" } else { "0" }));
        body.push_str(&format!("active_build={}\n", self.active_build));
        for build in &self.builds {
            body.push_str(&format!("\n[build:{}]\n", build.name));
            for entry in &build.mods {
                body.push_str(&format!(
                    "mod={},enabled={}\n",
                    entry.id,
                    if entry.enabled { "1" } else { "0" }
                ));
            }
        }
        body
    }

    pub fn active_profile(&self) -> &BuildProfile {
        self.builds
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case(&self.active_build))
            .unwrap_or(&self.builds[0])
    }

    pub fn active_profile_mut(&mut self) -> &mut BuildProfile {
        let idx = self
            .builds
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(&self.active_build))
            .unwrap_or(0);
        &mut self.builds[idx]
    }

    pub fn set_active_build(&mut self, name: &str) -> bool {
        if self
            .builds
            .iter()
            .any(|b| b.name.eq_ignore_ascii_case(name))
        {
            self.active_build = self
                .builds
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(name))
                .map(|b| b.name.clone())
                .unwrap_or_else(|| name.to_string());
            true
        } else {
            false
        }
    }

    pub fn ensure_default_build_from_scan(&mut self, mods: &[(String, bool)]) {
        if self.builds.is_empty() {
            self.builds.push(BuildProfile::default_named("Default"));
            self.active_build = "Default".into();
        }
        let profile = self.active_profile_mut();
        if profile.mods.is_empty() {
            profile.mods = mods
                .iter()
                .map(|(id, enabled)| ModToggle {
                    id: id.clone(),
                    enabled: *enabled,
                })
                .collect();
        } else {
            // Merge newly discovered mods without dropping existing toggles.
            for (id, enabled) in mods {
                if !profile.mods.iter().any(|m| m.id.eq_ignore_ascii_case(id)) {
                    profile.mods.push(ModToggle {
                        id: id.clone(),
                        enabled: *enabled,
                    });
                }
            }
        }
    }
}

fn parse_bool(value: &str, default: bool) -> bool {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

fn parse_mod_toggle(value: &str) -> Option<ModToggle> {
    let mut id = None;
    let mut enabled = true;
    // Formats: "ModName,enabled=1" or legacy "ModName"
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.is_empty() {
        return None;
    }
    if !parts[0].contains('=') {
        id = Some(parts[0].to_string());
        for part in &parts[1..] {
            if let Some((k, v)) = part.split_once('=')
                && k.trim().eq_ignore_ascii_case("enabled")
            {
                enabled = parse_bool(v, true);
            }
        }
    } else {
        for part in parts {
            if let Some((k, v)) = part.split_once('=') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "id" | "mod" => id = Some(v.trim().to_string()),
                    "enabled" => enabled = parse_bool(v, true),
                    _ => {}
                }
            }
        }
    }
    let id = id.filter(|s| !s.is_empty())?;
    Some(ModToggle { id, enabled })
}

pub fn validate_game_root(root: &Path) -> Result<(), LauncherError> {
    if !root.is_dir() {
        return Err(LauncherError::InvalidRoot(format!(
            "not a directory: {}",
            root.display()
        )));
    }
    let gamedata = root.join("gamedata");
    let has_db = root
        .read_dir()
        .map_err(|e| LauncherError::Io(e.to_string()))?
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                return false;
            }
            let extension = entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            ["db", "xdb"].iter().any(|prefix| {
                extension.strip_prefix(prefix).is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit())
                })
            })
        });
    if !gamedata.is_dir() && !has_db {
        return Err(LauncherError::InvalidRoot(
            "expected gamedata/ or .db/.xdb archives".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_config_with_builds() {
        let cfg = LauncherConfig {
            game_root: PathBuf::from(r"D:\Games\Anomaly"),
            log_dir: PathBuf::from("logs"),
            width: 1920,
            height: 1080,
            vsync: false,
            active_build: "Immersion".into(),
            builds: vec![
                BuildProfile {
                    name: "Default".into(),
                    mods: vec![ModToggle {
                        id: "MCM_".into(),
                        enabled: true,
                    }],
                },
                BuildProfile {
                    name: "Immersion".into(),
                    mods: vec![
                        ModToggle {
                            id: "JSRS_Port_".into(),
                            enabled: true,
                        },
                        ModToggle {
                            id: "MCM_".into(),
                            enabled: false,
                        },
                    ],
                },
            ],
        };
        let text = cfg.serialize();
        let parsed = LauncherConfig::parse(&text).expect("parse");
        assert_eq!(parsed.game_root, cfg.game_root);
        assert_eq!(parsed.width, 1920);
        assert!(!parsed.vsync);
        assert_eq!(parsed.active_build, "Immersion");
        assert_eq!(parsed.builds.len(), 2);
        let immersion = parsed
            .builds
            .iter()
            .find(|b| b.name == "Immersion")
            .unwrap();
        assert_eq!(immersion.mods.len(), 2);
        assert!(immersion.mods[0].enabled);
        assert!(!immersion.mods[1].enabled);
    }

    #[test]
    fn legacy_two_key_config_still_loads() {
        let text = "game_root=C:/Anomaly\nlog_dir=logs\n";
        let cfg = LauncherConfig::parse(text).unwrap();
        assert_eq!(cfg.game_root, PathBuf::from("C:/Anomaly"));
        assert_eq!(cfg.active_build, "Default");
        assert_eq!(cfg.builds.len(), 1);
    }
}
