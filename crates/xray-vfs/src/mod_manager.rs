//! Anomaly mod compatibility layer (Gate 5).
//!
//! Loads **original Anomaly mods** from a game install / MO2-style tree by
//! mounting each enabled mod's `gamedata` (or root) as a high-priority loose
//! VFS layer. Does not rewrite or redistribute mod assets.
//!
//! Typical layouts recognized:
//! - `<root>/mods/<ModName>/gamedata/...`
//! - `<root>/mods/<ModName>/...` (content treated as gamedata)
//! - `<root>/gamedata/...` base game (already mounted by `mount_game_root`)

use crate::VfsError;
use crate::vfs::VirtualFileSystem;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ModEntry {
    pub id: String,
    pub path: PathBuf,
    pub gamedata_root: PathBuf,
    pub enabled: bool,
    pub category: ModCategory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModCategory {
    Scripts,
    Configs,
    Textures,
    Sounds,
    Models,
    Mixed,
    Unknown,
}

impl ModCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scripts => "scripts",
            Self::Configs => "configs",
            Self::Textures => "textures",
            Self::Sounds => "sounds",
            Self::Models => "models",
            Self::Mixed => "mixed",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatStatus {
    Pass,
    Partial,
    Blocked,
    NotYetTested,
}

impl CompatStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Partial => "partial",
            Self::Blocked => "blocked",
            Self::NotYetTested => "not_yet_tested",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompatRow {
    pub name: String,
    pub status: CompatStatus,
    pub notes: String,
}

/// The initial 22-mod regression baseline from `docs/RUST_EDITION_MIGRATION.md`; not the full compatibility ceiling.
pub fn anomaly_default_mod_matrix() -> Vec<CompatRow> {
    const NAMES: &[&str] = &[
        "Anomaly Radio Revamp",
        "MCM_",
        "Boomsticks_and_Sharpsticks_",
        "Vagon HUD",
        "BHS_reworked_",
        "Animated_Campfire_Ignition",
        "FDDA",
        "Persistent_PDA_Radio_v",
        "JSRS_Port_",
        "Immersion Body Sounds",
        "Breath of the Zone - Ambience Control 4.0",
        "Enhanced_NPC_Death_Sounds",
        "stories_from_the_zone",
        "Outfit Animations",
        "T.H.A.P. Rework 2.3",
        "swm_visible_body",
        "KVMA HD MR2.2",
        "Spatial",
        "HD_Models_Icon_compatibility_DLTX",
        "Project INVERNO",
        "[ Relax'ing ] The Movement Sound [ RMS ]",
        "SNOW_GEAR",
    ];
    NAMES
        .iter()
        .map(|n| CompatRow {
            name: (*n).to_string(),
            status: CompatStatus::NotYetTested,
            notes: String::new(),
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct ModManager {
    pub mods: Vec<ModEntry>,
    pub matrix: Vec<CompatRow>,
}

impl ModManager {
    pub fn new() -> Self {
        Self {
            mods: Vec::new(),
            matrix: anomaly_default_mod_matrix(),
        }
    }

    pub fn scan_mods_dir(&mut self, game_root: impl AsRef<Path>) -> Result<usize, VfsError> {
        let mods_dir = game_root.as_ref().join("mods");
        if !mods_dir.is_dir() {
            self.mods.clear();
            return Ok(0);
        }

        // Build a fresh snapshot and publish it only after the directory scan
        // succeeds. Silently dropping individual read_dir errors can otherwise
        // produce an incomplete mod load order and hide filesystem failures.
        let enabled_by_path: std::collections::HashMap<PathBuf, bool> = self
            .mods
            .iter()
            .map(|entry| (entry.path.clone(), entry.enabled))
            .collect();
        let mut entries = Vec::new();
        for entry in fs::read_dir(&mods_dir).map_err(|e| VfsError::Io(e.to_string()))? {
            let entry = entry.map_err(|e| VfsError::Io(e.to_string()))?;
            if entry
                .file_type()
                .map_err(|e| VfsError::Io(e.to_string()))?
                .is_dir()
            {
                entries.push(entry.path());
            }
        }
        entries.sort();

        let discovered: Vec<ModEntry> = entries
            .into_iter()
            .map(|path| {
                let id = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "unknown".into());
                let gamedata_root = resolve_gamedata_root(&path);
                let category = classify_mod(&gamedata_root);
                let enabled = enabled_by_path.get(&path).copied().unwrap_or(true);
                ModEntry {
                    id,
                    path,
                    gamedata_root,
                    enabled,
                    category,
                }
            })
            .collect();

        self.mods = discovered;
        Ok(self.mods.len())
    }

    pub fn enable_matching(&mut self, needles: &[&str]) {
        // Ignore blank selectors: an empty string is contained in every mod ID
        // and would otherwise silently enable the entire installation.
        let needles: Vec<String> = needles
            .iter()
            .map(|needle| needle.trim().to_ascii_lowercase())
            .filter(|needle| !needle.is_empty())
            .collect();

        for m in &mut self.mods {
            let id_l = m.id.to_ascii_lowercase();
            m.enabled = needles
                .iter()
                .any(|needle| id_l.contains(needle.as_str()) || needle.contains(id_l.as_str()));
        }
    }

    pub fn enable_all(&mut self) {
        for m in &mut self.mods {
            m.enabled = true;
        }
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        let key = id.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        for m in &mut self.mods {
            if m.id.to_ascii_lowercase() == key {
                m.enabled = enabled;
                return;
            }
        }
    }

    /// Apply a launcher load-order profile: enabled mods are reordered to match
    /// `enabled_ids_in_order` (later entries override earlier ones when mounted),
    /// and any mod not listed is disabled.
    pub fn apply_enabled_order(&mut self, enabled_ids_in_order: &[String]) {
        let order: Vec<String> = enabled_ids_in_order
            .iter()
            .map(|id| id.trim().to_ascii_lowercase())
            .filter(|id| !id.is_empty())
            .collect();
        let mut by_id: std::collections::HashMap<String, ModEntry> = self
            .mods
            .drain(..)
            .map(|entry| (entry.id.to_ascii_lowercase(), entry))
            .collect();
        let mut ordered = Vec::with_capacity(by_id.len());
        for key in &order {
            if let Some(mut entry) = by_id.remove(key) {
                entry.enabled = true;
                ordered.push(entry);
            }
        }
        let mut disabled: Vec<ModEntry> = by_id
            .into_values()
            .map(|mut entry| {
                entry.enabled = false;
                entry
            })
            .collect();
        disabled.sort_by(|a, b| a.id.cmp(&b.id));
        ordered.append(&mut disabled);
        self.mods = ordered;
    }

    pub fn enabled(&self) -> impl Iterator<Item = &ModEntry> {
        self.mods.iter().filter(|m| m.enabled)
    }

    /// Mount enabled mods after base game so they override.
    pub fn mount_enabled(&self, vfs: &mut VirtualFileSystem) -> usize {
        let mut n = 0;
        for m in self.enabled() {
            if m.gamedata_root.is_dir() {
                vfs.mount_loose_dir(&m.gamedata_root);
                n += 1;
            }
        }
        n
    }

    pub fn set_status(
        &mut self,
        name_substr: &str,
        status: CompatStatus,
        notes: impl Into<String>,
    ) {
        let key = name_substr.trim().to_ascii_lowercase();
        if key.is_empty() {
            return;
        }
        let notes = notes.into();
        for row in &mut self.matrix {
            if row.name.to_ascii_lowercase().contains(&key) {
                row.status = status;
                row.notes = notes;
                return;
            }
        }
    }

    pub fn matrix_summary(&self) -> (usize, usize, usize, usize) {
        let mut pass = 0;
        let mut partial = 0;
        let mut blocked = 0;
        let mut untested = 0;
        for r in &self.matrix {
            match r.status {
                CompatStatus::Pass => pass += 1,
                CompatStatus::Partial => partial += 1,
                CompatStatus::Blocked => blocked += 1,
                CompatStatus::NotYetTested => untested += 1,
            }
        }
        (pass, partial, blocked, untested)
    }
}

fn resolve_gamedata_root(mod_path: &Path) -> PathBuf {
    let nested = mod_path.join("gamedata");
    if nested
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_dir())
    {
        nested
    } else {
        mod_path.to_path_buf()
    }
}

fn classify_mod(gamedata: &Path) -> ModCategory {
    let has = |name: &str| gamedata.join(name).is_dir();
    let scripts = has("scripts");
    let configs = has("configs");
    let textures = has("textures");
    let sounds = has("sounds");
    let models = has("meshes") || has("models");
    let flags = [scripts, configs, textures, sounds, models]
        .iter()
        .filter(|&&x| x)
        .count();
    if flags >= 2 {
        ModCategory::Mixed
    } else if scripts {
        ModCategory::Scripts
    } else if configs {
        ModCategory::Configs
    } else if textures {
        ModCategory::Textures
    } else if sounds {
        ModCategory::Sounds
    } else if models {
        ModCategory::Models
    } else {
        ModCategory::Unknown
    }
}

pub fn mount_game_with_mods(
    game_root: impl AsRef<Path>,
    enable_all_scanned: bool,
) -> Result<(VirtualFileSystem, ModManager), VfsError> {
    let root = game_root.as_ref();
    let mut vfs = VirtualFileSystem::mount_game_root(root)?;
    let mut mods = ModManager::new();
    mods.scan_mods_dir(root)?;
    if enable_all_scanned {
        mods.enable_all();
    }
    mods.mount_enabled(&mut vfs);
    Ok((vfs, mods))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_mod_tree() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("anomaly_mod_test_{}_{}", std::process::id(), nonce));
        let mod_a = root.join("mods").join("MCM_test");
        fs::create_dir_all(mod_a.join("gamedata").join("configs")).unwrap();
        let mut f =
            fs::File::create(mod_a.join("gamedata").join("configs").join("mcm.ltx")).unwrap();
        writeln!(f, "[mcm]").unwrap();
        root
    }

    #[test]
    fn matrix_has_22_entries() {
        assert_eq!(anomaly_default_mod_matrix().len(), 22);
    }

    #[cfg(unix)]
    #[test]
    fn scan_ignores_symlinked_mod_directories() {
        use std::os::unix::fs::symlink;

        let root = temp_mod_tree();
        let outside = root.with_extension("outside");
        let external_mod = outside.join("gamedata").join("scripts");
        fs::create_dir_all(&external_mod).unwrap();
        symlink(&outside, root.join("mods").join("external-link")).unwrap();

        let mut manager = ModManager::new();
        assert_eq!(manager.scan_mods_dir(&root).unwrap(), 1);
        assert!(manager.mods.iter().all(|entry| entry.id == "MCM_test"));

        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn set_status_ignores_blank_selector() {
        let mut manager = ModManager::new();
        manager.set_status("", CompatStatus::Pass, "must not match every row");
        assert!(
            manager
                .matrix
                .iter()
                .all(|row| row.status == CompatStatus::NotYetTested)
        );
    }

    #[test]
    fn enable_matching_ignores_blank_selectors() {
        let root = temp_mod_tree();
        let mut manager = ModManager::new();
        assert_eq!(manager.scan_mods_dir(&root).unwrap(), 1);

        manager.enable_matching(&["", "   "]);
        assert!(!manager.mods[0].enabled);

        manager.enable_matching(&[" MCM_ "]);
        assert!(manager.mods[0].enabled);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_and_mount_mod_overrides() {
        let root = temp_mod_tree();
        fs::create_dir_all(root.join("gamedata").join("configs")).unwrap();
        fs::write(
            root.join("gamedata").join("configs").join("system.ltx"),
            b"base",
        )
        .unwrap();

        let (vfs, mut mgr) = mount_game_with_mods(&root, true).unwrap();
        assert_eq!(mgr.mods.len(), 1);
        assert!(mgr.mods[0].enabled);
        // Re-scanning refreshes the snapshot without duplicating mods or
        // resetting an explicit enable/disable choice.
        mgr.mods[0].enabled = false;
        assert_eq!(mgr.scan_mods_dir(&root).unwrap(), 1);
        assert_eq!(mgr.mods.len(), 1);
        assert!(!mgr.mods[0].enabled);
        assert_eq!(mgr.mods[0].category, ModCategory::Configs);
        assert!(vfs.exists("configs\\mcm.ltx"));
        let _ = fs::remove_dir_all(&root);
    }
}
