//! LuaJIT 5.1 scripting host (Gate 4).

#![forbid(unsafe_op_in_unsafe_fn)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use xray_vfs::VirtualFileSystem;

#[derive(Clone, Debug, Default)]
pub struct ScriptHostConfig {
    pub script_roots: Vec<PathBuf>,
    pub enable_jit: bool,
}

#[derive(Debug, Clone)]
pub enum ScriptError {
    NotImplemented(&'static str),
    Io(String),
    Runtime(String),
    Missing(String),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotImplemented(s) => write!(f, "scripting not implemented: {s}"),
            Self::Io(s) => write!(f, "script io: {s}"),
            Self::Runtime(s) => write!(f, "script runtime: {s}"),
            Self::Missing(s) => write!(f, "script missing: {s}"),
        }
    }
}

impl std::error::Error for ScriptError {}

/// Decode script text without corrupting legacy Cyrillic Anomaly installations.
/// UTF-8 (optionally with BOM) is preferred; invalid UTF-8 falls back to Windows-1251.
fn decode_script_source(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }

    const CP1251_80_BF: [char; 64] = [
        'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ',
        'ђ', '‘', '’', '“', '”', '•', '–', '—', '\u{FFFD}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ',
        '\u{00A0}', 'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{00AD}', '®', 'Ї',
        '°', '±', 'І', 'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
    ];

    bytes.iter().map(|&byte| match byte {
        0x00..=0x7F => char::from(byte),
        0x80..=0xBF => CP1251_80_BF[(byte - 0x80) as usize],
        0xC0..=0xFF => char::from_u32(0x0410 + u32::from(byte - 0xC0)).unwrap_or('\u{FFFD}'),
    }).collect()
}

/// Canonical Anomaly script load order (subset used at boot).
pub fn anomaly_bootstrap_order() -> &'static [&'static str] {
    &[
        "_g.script",
        "xr_effects.script",
        "xr_conditions.script",
        "xr_logic.script",
        "bind_stalker.script",
        "bind_actor.script",
        "bind_monster.script",
        "bind_weapon.script",
    ]
}

#[derive(Debug, Default)]
pub struct BindingRegistry {
    pub names: Vec<String>,
}

impl BindingRegistry {
    pub fn with_anomaly_defaults() -> Self {
        let names = [
            "level", "game", "device", "db", "xr_effects", "xr_conditions", "xr_logic",
            "bind_stalker", "bind_actor", "bind_monster", "bind_weapon", "alife",
            "relation_registry", "news_manager",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        Self { names }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredScript {
    pub vfs_path: String,
    pub bytes: usize,
}

#[derive(Debug)]
pub struct ScriptHost {
    pub config: ScriptHostConfig,
    pub bindings: BindingRegistry,
    loaded: HashMap<String, String>,
    pub log: Vec<String>,
}

impl ScriptHost {
    pub fn new(config: ScriptHostConfig) -> Self {
        Self {
            config,
            bindings: BindingRegistry::with_anomaly_defaults(),
            loaded: HashMap::new(),
            log: Vec::new(),
        }
    }

    pub fn discover_vfs(&self, vfs: &VirtualFileSystem) -> Result<Vec<DiscoveredScript>, ScriptError> {
        let mut out = Vec::new();
        let roots = if self.config.script_roots.is_empty() {
            vec![PathBuf::from("gamedata/scripts"), PathBuf::from("scripts")]
        } else {
            self.config.script_roots.clone()
        };
        for root in roots {
            let root_s = root.to_string_lossy().replace('\\', "/");
            for name in anomaly_bootstrap_order() {
                let path = format!("{root_s}/{name}");
                if let Ok(data) = vfs.read(&path) {
                    out.push(DiscoveredScript {
                        vfs_path: path,
                        bytes: data.len(),
                    });
                }
            }
        }
        Ok(out)
    }

    pub fn load_vfs(&mut self, vfs: &VirtualFileSystem, path: &str) -> Result<(), ScriptError> {
        let data = vfs
            .read(path)
            .map_err(|e| ScriptError::Io(format!("{path}: {e}")))?;
        let text = decode_script_source(&data);
        self.log.push(format!("load {path} ({} bytes)", text.len()));
        self.loaded.insert(path.to_string(), text);
        Ok(())
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), ScriptError> {
        let data = std::fs::read(path).map_err(|e| ScriptError::Io(e.to_string()))?;
        let text = decode_script_source(&data);
        let key = path.to_string_lossy().into_owned();
        self.log.push(format!("load_file {key} ({} bytes)", text.len()));
        self.loaded.insert(key, text);
        Ok(())
    }

    pub fn loaded_count(&self) -> usize {
        self.loaded.len()
    }

    pub fn has_source(&self, path: &str) -> bool {
        self.loaded.contains_key(path)
    }

    pub fn do_file(&mut self, path: &str) -> Result<(), ScriptError> {
        if !self.loaded.contains_key(path) {
            return Err(ScriptError::Missing(path.to_string()));
        }
        #[cfg(feature = "lua")]
        {
            return self.do_file_lua(path);
        }
        #[cfg(not(feature = "lua"))]
        {
            Err(ScriptError::NotImplemented(
                "Lua execution requires the LuaJIT runtime feature",
            ))
        }
    }

    #[cfg(feature = "lua")]
    fn do_file_lua(&mut self, path: &str) -> Result<(), ScriptError> {
        let _ = path;
        Err(ScriptError::NotImplemented(
            "mlua/LuaJIT link enabled but runtime wiring pending",
        ))
    }

    pub fn bootstrap_anomaly(&mut self, vfs: &VirtualFileSystem) -> Result<usize, ScriptError> {
        let found = self.discover_vfs(vfs)?;
        let mut n = 0;
        for s in found {
            if self.load_vfs(vfs, &s.vfs_path).is_ok() {
                n += 1;
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_source_decoder_preserves_utf8_and_bom() {
        assert_eq!(decode_script_source("Привет".as_bytes()), "Привет");
        assert_eq!(decode_script_source(b"\xEF\xBB\xBFreturn true"), "return true");
    }

    #[test]
    fn script_source_decoder_supports_windows_1251() {
        assert_eq!(
            decode_script_source(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]),
            "Привет"
        );
    }

    #[test]
    fn do_file_never_reports_success_without_a_lua_runtime() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded.insert("scripts/test.script".into(), "return true".into());
        let result = host.do_file("scripts/test.script");
        #[cfg(not(feature = "lua"))]
        assert!(matches!(result, Err(ScriptError::NotImplemented(_))));
        #[cfg(feature = "lua")]
        assert!(matches!(result, Err(ScriptError::NotImplemented(_))));
    }

    #[test]
    fn default_bindings_include_xr_effects() {
        let b = BindingRegistry::with_anomaly_defaults();
        assert!(b.contains("xr_effects"));
        assert!(b.contains("level"));
    }

    #[test]
    fn bootstrap_order_nonempty() {
        assert!(!anomaly_bootstrap_order().is_empty());
    }

    #[test]
    fn load_and_dofile_reports_missing_runtime() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded
            .insert("test.script".into(), "function update() end".into());
        assert!(matches!(
            host.do_file("test.script"),
            Err(ScriptError::NotImplemented(_))
        ));
    }
}
