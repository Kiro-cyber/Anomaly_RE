//! LuaJIT 5.1 scripting host (Gate 4).

#![forbid(unsafe_op_in_unsafe_fn)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use xray_vfs::VirtualFileSystem;

/// Lua value conversion types used by engine subsystems when registering native globals.
#[cfg(feature = "lua")]
pub use mlua;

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
    InvalidName(String),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotImplemented(s) => write!(f, "scripting not implemented: {s}"),
            Self::Io(s) => write!(f, "script io: {s}"),
            Self::Runtime(s) => write!(f, "script runtime: {s}"),
            Self::Missing(s) => write!(f, "script missing: {s}"),
            Self::InvalidName(s) => write!(f, "invalid Lua global name: {s}"),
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
        'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘',
        '’', '“', '”', '•', '–', '—', '\u{FFFD}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{00A0}',
        'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{00AD}', '®', 'Ї', '°', '±',
        'І', 'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
    ];

    bytes
        .iter()
        .map(|&byte| match byte {
            0x00..=0x7F => char::from(byte),
            0x80..=0xBF => CP1251_80_BF[(byte - 0x80) as usize],
            0xC0..=0xFF => char::from_u32(0x0410 + u32::from(byte - 0xC0)).unwrap_or('\u{FFFD}'),
        })
        .collect()
}

/// Script source extensions accepted by the Anomaly VFS loader.
///
/// `.scriptx` is used by a small number of shipped/mod-provided script assets and
/// must be staged alongside ordinary `.script` chunks.
fn is_script_source(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".script") || path.ends_with(".scriptx")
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
    /// Names that have actually been installed in the Lua global environment.
    pub names: Vec<String>,
    /// Legacy Anomaly globals expected by scripts but not necessarily implemented yet.
    pub expected_names: Vec<String>,
}

impl BindingRegistry {
    pub fn with_anomaly_defaults() -> Self {
        let expected_names = [
            "level",
            "game",
            "device",
            "db",
            "xr_effects",
            "xr_conditions",
            "xr_logic",
            "bind_stalker",
            "bind_actor",
            "bind_monster",
            "bind_weapon",
            "alife",
            "relation_registry",
            "news_manager",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        Self {
            names: Vec::new(),
            expected_names,
        }
    }

    /// True only when the corresponding Lua global has actually been registered.
    pub fn contains(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// True when the name belongs to the legacy Anomaly scripting surface.
    pub fn expects(&self, name: &str) -> bool {
        self.expected_names.iter().any(|n| n == name)
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredScript {
    pub vfs_path: String,
    pub bytes: usize,
}

/// Safe, deferred commands Lua scripts can request from the owning EngineRuntime.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeCommand {
    ToggleInventory,
    TogglePda,
    CloseInventory,
    ClosePda,
    SelectPdaTab(String),
}

/// Snapshot of engine-owned state exposed to Lua as the namespaced `xr_engine` API.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeSnapshot {
    pub level_name: Option<String>,
    pub world_loaded: bool,
    pub alife_entity_count: usize,
    pub online_entity_count: usize,
    pub actor_position: [f32; 3],
    pub actor_health: f32,
    pub actor_stamina: f32,
    pub actor_radiation: f32,
    pub actor_bleeding: f32,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub active_weapon: String,
    pub ammo_in_clip: u32,
    pub reserve_ammo: u32,
    pub inventory_item_count: usize,
    pub inventory_weight_kg: f32,
    pub selected_inventory_uid: Option<u64>,
    pub inventory_open: bool,
    pub pda_open: bool,
    pub pda_active_tab: String,
    pub pda_quest_count: usize,
    pub pda_blip_count: usize,
    pub elapsed_seconds: f32,
}

pub struct ScriptHost {
    pub config: ScriptHostConfig,
    pub bindings: BindingRegistry,
    loaded: HashMap<String, String>,
    pub log: Vec<String>,
    #[cfg(feature = "lua")]
    runtime: Option<mlua::Lua>,
    runtime_commands: Arc<Mutex<Vec<RuntimeCommand>>>,
}

impl std::fmt::Debug for ScriptHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptHost")
            .field("config", &self.config)
            .field("bindings", &self.bindings)
            .field("loaded_count", &self.loaded.len())
            .field("log", &self.log)
            .finish()
    }
}
#[cfg(feature = "lua")]
fn lua_snapshot_error(error: mlua::Error) -> ScriptError {
    ScriptError::Runtime(format!("build xr_engine snapshot: {error}"))
}

impl ScriptHost {
    #[cfg(feature = "lua")]
    fn ensure_runtime(&mut self) -> Result<(), ScriptError> {
        if self.runtime.is_none() {
            let lua = mlua::Lua::new();
            if !self.config.enable_jit {
                lua.load("jit.off()")
                    .exec()
                    .map_err(|error| ScriptError::Runtime(format!("disable LuaJIT: {error}")))?;
            }
            self.runtime = Some(lua);
        }
        Ok(())
    }

    pub fn new(config: ScriptHostConfig) -> Self {
        Self {
            config,
            bindings: BindingRegistry::with_anomaly_defaults(),
            loaded: HashMap::new(),
            log: Vec::new(),
            #[cfg(feature = "lua")]
            runtime: None,
            runtime_commands: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn discover_vfs(
        &self,
        vfs: &VirtualFileSystem,
    ) -> Result<Vec<DiscoveredScript>, ScriptError> {
        let roots = if self.config.script_roots.is_empty() {
            vec![PathBuf::from("gamedata/scripts"), PathBuf::from("scripts")]
        } else {
            self.config.script_roots.clone()
        };
        let mut discovered = std::collections::BTreeMap::<String, usize>::new();
        for root in roots {
            let prefix = root.to_string_lossy().replace('\\', "/");
            let files = vfs.list_files(&prefix).map_err(|error| {
                ScriptError::Io(format!("list scripts under {prefix}: {error}"))
            })?;
            for path in files {
                if !is_script_source(&path) {
                    continue;
                }
                let bytes = vfs
                    .file_size(&path)
                    .map_err(|error| ScriptError::Io(format!("{path}: {error}")))?;
                let bytes = usize::try_from(bytes).map_err(|_| {
                    ScriptError::Io(format!("{path}: script size exceeds address space"))
                })?;
                // Keep the historical public script key shape while VFS stores paths
                // relative to gamedata (and therefore lists "scripts/..." here).
                let normalized_path = path.replace('\\', "/");
                let canonical_path = if normalized_path.starts_with("scripts/") {
                    format!("gamedata/{normalized_path}")
                } else {
                    normalized_path
                };
                discovered.insert(canonical_path, bytes);
            }
        }

        let mut out: Vec<_> = discovered
            .into_iter()
            .map(|(vfs_path, bytes)| DiscoveredScript { vfs_path, bytes })
            .collect();
        out.sort_by(|left, right| {
            let priority = |path: &str| {
                let name = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                anomaly_bootstrap_order()
                    .iter()
                    .position(|candidate| *candidate == name)
                    .unwrap_or(usize::MAX)
            };
            priority(&left.vfs_path)
                .cmp(&priority(&right.vfs_path))
                .then_with(|| left.vfs_path.cmp(&right.vfs_path))
        });
        Ok(out)
    }

    pub fn load_vfs(&mut self, vfs: &VirtualFileSystem, path: &str) -> Result<(), ScriptError> {
        // Discovery may return paths relative to the mounted gamedata root ("scripts/..."),
        // while callers use the canonical game path ("gamedata/scripts/..."). Resolve both
        // spellings so archive and loose-directory mounts share one stable script key.
        let data = match vfs.read_bytes(path) {
            Ok(data) => data,
            Err(primary) => {
                let relative = path.strip_prefix("gamedata/").unwrap_or(path);
                if relative == path {
                    return Err(ScriptError::Io(format!("{path}: {primary}")));
                }
                vfs.read_bytes(relative).map_err(|fallback| {
                    ScriptError::Io(format!(
                        "{path}: {primary}; fallback {relative}: {fallback}"
                    ))
                })?
            }
        };
        let text = decode_script_source(&data);
        self.log.push(format!("load {path} ({} bytes)", text.len()));
        self.loaded.insert(path.to_string(), text);
        Ok(())
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), ScriptError> {
        let data = std::fs::read(path).map_err(|e| ScriptError::Io(e.to_string()))?;
        let text = decode_script_source(&data);
        let key = path.to_string_lossy().into_owned();
        self.log
            .push(format!("load_file {key} ({} bytes)", text.len()));
        self.loaded.insert(key, text);
        Ok(())
    }

    pub fn loaded_count(&self) -> usize {
        self.loaded.len()
    }

    pub fn has_source(&self, path: &str) -> bool {
        self.loaded.contains_key(path)
    }

    /// Publish a fresh, read-only snapshot of live engine state under `xr_engine`.
    ///
    /// This deliberately uses a namespaced extension instead of pretending that the
    /// full legacy X-Ray `level`/`alife` object APIs are implemented already.
    #[cfg(feature = "lua")]
    pub fn register_runtime_snapshot(
        &mut self,
        snapshot: RuntimeSnapshot,
    ) -> Result<(), ScriptError> {
        self.ensure_runtime()?;
        let lua = self.runtime.as_ref().expect("Lua runtime initialized");
        let table = lua
            .create_table()
            .map_err(|error| ScriptError::Runtime(format!("create xr_engine table: {error}")))?;
        table
            .set("api_version", 1_u32)
            .map_err(|error| ScriptError::Runtime(format!("set xr_engine.api_version: {error}")))?;
        table
            .set("world_loaded", snapshot.world_loaded)
            .map_err(|error| {
                ScriptError::Runtime(format!("set xr_engine.world_loaded: {error}"))
            })?;
        table
            .set("level_name", snapshot.level_name)
            .map_err(|error| ScriptError::Runtime(format!("set xr_engine.level_name: {error}")))?;
        table
            .set("alife_entity_count", snapshot.alife_entity_count)
            .map_err(|error| {
                ScriptError::Runtime(format!("set xr_engine.alife_entity_count: {error}"))
            })?;
        table
            .set("online_entity_count", snapshot.online_entity_count)
            .map_err(|error| {
                ScriptError::Runtime(format!("set xr_engine.online_entity_count: {error}"))
            })?;

        let actor = lua
            .create_table()
            .map_err(|error| ScriptError::Runtime(format!("create xr_engine.actor: {error}")))?;
        actor
            .set("x", snapshot.actor_position[0])
            .map_err(lua_snapshot_error)?;
        actor
            .set("y", snapshot.actor_position[1])
            .map_err(lua_snapshot_error)?;
        actor
            .set("z", snapshot.actor_position[2])
            .map_err(lua_snapshot_error)?;
        actor
            .set("health", snapshot.actor_health)
            .map_err(lua_snapshot_error)?;
        actor
            .set("stamina", snapshot.actor_stamina)
            .map_err(lua_snapshot_error)?;
        actor
            .set("radiation", snapshot.actor_radiation)
            .map_err(lua_snapshot_error)?;
        actor
            .set("bleeding", snapshot.actor_bleeding)
            .map_err(lua_snapshot_error)?;
        table.set("actor", actor).map_err(lua_snapshot_error)?;

        let camera = lua.create_table().map_err(lua_snapshot_error)?;
        camera
            .set("yaw", snapshot.camera_yaw)
            .map_err(lua_snapshot_error)?;
        camera
            .set("pitch", snapshot.camera_pitch)
            .map_err(lua_snapshot_error)?;
        table.set("camera", camera).map_err(lua_snapshot_error)?;

        let weapon = lua.create_table().map_err(lua_snapshot_error)?;
        weapon
            .set("section", snapshot.active_weapon)
            .map_err(lua_snapshot_error)?;
        weapon
            .set("ammo_in_clip", snapshot.ammo_in_clip)
            .map_err(lua_snapshot_error)?;
        weapon
            .set("reserve_ammo", snapshot.reserve_ammo)
            .map_err(lua_snapshot_error)?;
        table.set("weapon", weapon).map_err(lua_snapshot_error)?;

        let ui = lua.create_table().map_err(lua_snapshot_error)?;
        ui.set("inventory_open", snapshot.inventory_open)
            .map_err(lua_snapshot_error)?;
        ui.set("pda_open", snapshot.pda_open)
            .map_err(lua_snapshot_error)?;
        ui.set("inventory_item_count", snapshot.inventory_item_count)
            .map_err(lua_snapshot_error)?;
        ui.set("inventory_weight_kg", snapshot.inventory_weight_kg)
            .map_err(lua_snapshot_error)?;
        ui.set("selected_inventory_uid", snapshot.selected_inventory_uid)
            .map_err(lua_snapshot_error)?;
        ui.set("pda_active_tab", snapshot.pda_active_tab)
            .map_err(lua_snapshot_error)?;
        ui.set("pda_quest_count", snapshot.pda_quest_count)
            .map_err(lua_snapshot_error)?;
        ui.set("pda_blip_count", snapshot.pda_blip_count)
            .map_err(lua_snapshot_error)?;
        table.set("ui", ui).map_err(lua_snapshot_error)?;
        table
            .set("elapsed_seconds", snapshot.elapsed_seconds)
            .map_err(lua_snapshot_error)?;

        let commands = lua.create_table().map_err(lua_snapshot_error)?;
        for (name, command) in [
            ("toggle_inventory", RuntimeCommand::ToggleInventory),
            ("toggle_pda", RuntimeCommand::TogglePda),
            ("close_inventory", RuntimeCommand::CloseInventory),
            ("close_pda", RuntimeCommand::ClosePda),
        ] {
            let queue = Arc::clone(&self.runtime_commands);
            let callback = lua
                .create_function(move |_, ()| {
                    let mut pending = queue.lock().map_err(|_| {
                        mlua::Error::RuntimeError("engine command queue is poisoned".to_string())
                    })?;
                    pending.push(command.clone());
                    Ok(())
                })
                .map_err(lua_snapshot_error)?;
            commands.set(name, callback).map_err(lua_snapshot_error)?;
        }
        let queue = Arc::clone(&self.runtime_commands);
        let select_pda_tab = lua
            .create_function(move |_, tab: String| {
                let tab = tab.to_ascii_lowercase();
                if !matches!(tab.as_str(), "map" | "quests" | "contacts") {
                    return Err(mlua::Error::RuntimeError(format!("unknown PDA tab: {tab}")));
                }
                let mut pending = queue.lock().map_err(|_| {
                    mlua::Error::RuntimeError("engine command queue is poisoned".to_string())
                })?;
                pending.push(RuntimeCommand::SelectPdaTab(tab));
                Ok(())
            })
            .map_err(lua_snapshot_error)?;
        commands
            .set("select_pda_tab", select_pda_tab)
            .map_err(lua_snapshot_error)?;
        table
            .set("commands", commands)
            .map_err(lua_snapshot_error)?;

        lua.globals()
            .set("xr_engine", table)
            .map_err(|error| ScriptError::Runtime(format!("register xr_engine: {error}")))?;
        if !self.bindings.contains("xr_engine") {
            self.bindings.names.push("xr_engine".to_string());
        }
        Ok(())
    }

    /// Drain deferred engine commands requested by Lua callbacks.
    pub fn drain_runtime_commands(&mut self) -> Result<Vec<RuntimeCommand>, ScriptError> {
        let mut pending = self
            .runtime_commands
            .lock()
            .map_err(|_| ScriptError::Runtime("engine command queue is poisoned".to_string()))?;
        Ok(std::mem::take(&mut *pending))
    }

    /// Register an engine-owned value in the persistent Lua global environment.
    ///
    /// This is the narrow integration point used by engine subsystems to expose X-Ray
    /// services without leaking Lua handles into renderer or simulation contracts.
    #[cfg(feature = "lua")]
    pub fn register_global<T>(&mut self, name: &str, value: T) -> Result<(), ScriptError>
    where
        T: mlua::IntoLua,
    {
        if name.trim().is_empty() {
            return Err(ScriptError::InvalidName("name must not be empty".into()));
        }
        self.ensure_runtime()?;
        let lua = self.runtime.as_ref().expect("Lua runtime initialized");
        lua.globals()
            .set(name, value)
            .map_err(|error| ScriptError::Runtime(format!("register global '{name}': {error}")))?;
        if !self.bindings.contains(name) {
            self.bindings.names.push(name.to_string());
        }
        Ok(())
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
        let source = self
            .loaded
            .get(path)
            .cloned()
            .ok_or_else(|| ScriptError::Missing(path.to_string()))?;
        self.ensure_runtime()?;
        let lua = self.runtime.as_ref().expect("Lua runtime initialized");
        lua.load(source.as_str())
            .set_name(path)
            .exec()
            .map_err(|error| ScriptError::Runtime(format!("{path}: {error}")))
    }

    /// Execute available core Anomaly bootstrap chunks in canonical dependency order.
    /// Call only after the engine has registered the globals those chunks require.
    pub fn execute_bootstrap(&mut self) -> Result<usize, ScriptError> {
        // HashMap iteration is intentionally unordered. Keep the canonical bootstrap
        // dependency order, then use a stable path order for duplicate script basenames
        // (for example, mod-provided copies mounted under distinct virtual roots).
        let mut paths = Vec::new();
        for name in anomaly_bootstrap_order() {
            let mut matching: Vec<String> = self
                .loaded
                .keys()
                .filter(|path| {
                    Path::new(path.as_str())
                        .file_name()
                        .and_then(|part| part.to_str())
                        == Some(*name)
                })
                .cloned()
                .collect();
            matching.sort();
            paths.extend(matching);
        }
        let mut executed = 0;
        for path in paths {
            self.do_file(&path)?;
            executed += 1;
        }
        Ok(executed)
    }

    pub fn bootstrap_anomaly(&mut self, vfs: &VirtualFileSystem) -> Result<usize, ScriptError> {
        let found = self.discover_vfs(vfs)?;
        let mut n = 0;
        for script in found {
            self.load_vfs(vfs, &script.vfs_path)?;
            n += 1;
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
        assert_eq!(
            decode_script_source(b"\xEF\xBB\xBFreturn true"),
            "return true"
        );
    }

    #[test]
    fn script_source_decoder_supports_windows_1251() {
        assert_eq!(
            decode_script_source(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]),
            "Привет"
        );
    }

    #[cfg(not(feature = "lua"))]
    #[test]
    fn do_file_reports_missing_runtime_when_feature_is_disabled() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded
            .insert("scripts/test.script".into(), "return true".into());
        assert!(matches!(
            host.do_file("scripts/test.script"),
            Err(ScriptError::NotImplemented(_))
        ));
    }

    #[cfg(feature = "lua")]
    #[test]
    fn jit_configuration_is_applied_when_runtime_is_created() {
        let mut disabled = ScriptHost::new(ScriptHostConfig::default());
        disabled.ensure_runtime().unwrap();
        let status: bool = disabled
            .runtime
            .as_ref()
            .unwrap()
            .load("local enabled = jit.status(); return enabled")
            .eval()
            .unwrap();
        assert!(!status);

        let mut enabled = ScriptHost::new(ScriptHostConfig {
            enable_jit: true,
            ..Default::default()
        });
        enabled.ensure_runtime().unwrap();
        let status: bool = enabled
            .runtime
            .as_ref()
            .unwrap()
            .load("local enabled = jit.status(); return enabled")
            .eval()
            .unwrap();
        assert!(status);
    }

    #[cfg(feature = "lua")]
    #[test]
    fn do_file_executes_loaded_scripts_in_a_persistent_luajit_state() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded
            .insert("scripts/first.script".into(), "counter = 40".into());
        host.loaded.insert(
            "scripts/second.script".into(),
            "counter = counter + 2".into(),
        );
        host.do_file("scripts/first.script").unwrap();
        host.do_file("scripts/second.script").unwrap();
        let value: i64 = host
            .runtime
            .as_ref()
            .unwrap()
            .globals()
            .get("counter")
            .unwrap();
        assert_eq!(value, 42);
    }

    #[cfg(feature = "lua")]
    #[test]
    fn bootstrap_scripts_execute_in_declared_dependency_order() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded.insert(
            "gamedata/scripts/xr_logic.script".into(),
            "boot_order = boot_order .. 'L'".into(),
        );
        host.loaded.insert(
            "gamedata/scripts/_g.script".into(),
            "boot_order = 'G'".into(),
        );
        host.loaded.insert(
            "gamedata/scripts/custom.script".into(),
            "boot_order = boot_order .. 'X'".into(),
        );
        host.register_global("boot_order", String::new()).unwrap();

        assert_eq!(host.execute_bootstrap().unwrap(), 2);
        let result: String = host
            .runtime
            .as_ref()
            .unwrap()
            .globals()
            .get("boot_order")
            .unwrap();
        assert_eq!(result, "GL");
    }

    #[cfg(feature = "lua")]
    #[test]
    fn duplicate_bootstrap_basenames_execute_in_stable_path_order() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded.insert(
            "mods/z/scripts/_g.script".into(),
            "boot_order = boot_order .. 'B'".into(),
        );
        host.loaded
            .insert("mods/a/scripts/_g.script".into(), "boot_order = 'A'".into());
        host.loaded.insert(
            "gamedata/scripts/xr_logic.script".into(),
            "boot_order = boot_order .. 'L'".into(),
        );
        host.register_global("boot_order", String::new()).unwrap();

        assert_eq!(host.execute_bootstrap().unwrap(), 3);
        let result: String = host
            .runtime
            .as_ref()
            .unwrap()
            .globals()
            .get("boot_order")
            .unwrap();
        assert_eq!(result, "ABL");
    }

    #[cfg(feature = "lua")]
    #[test]
    fn engine_globals_registered_before_execution_are_visible_to_scripts() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.register_global("xr_test_value", 42_i64).unwrap();
        host.loaded.insert(
            "scripts/uses_engine_api.script".into(),
            "result = xr_test_value + 1".into(),
        );
        host.do_file("scripts/uses_engine_api.script").unwrap();
        let result: i64 = host
            .runtime
            .as_ref()
            .unwrap()
            .globals()
            .get("result")
            .unwrap();
        assert_eq!(result, 43);
        assert!(host.bindings.contains("xr_test_value"));
    }

    #[cfg(feature = "lua")]
    #[test]
    fn runtime_snapshot_exposes_live_engine_state_without_faking_legacy_objects() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.register_runtime_snapshot(RuntimeSnapshot {
            level_name: Some("l01_escape".into()),
            world_loaded: true,
            alife_entity_count: 128,
            online_entity_count: 24,
            actor_position: [1.0, 2.0, 3.0],
            actor_health: 0.75,
            actor_stamina: 0.5,
            actor_radiation: 0.1,
            actor_bleeding: 0.0,
            camera_yaw: 1.25,
            camera_pitch: -0.2,
            active_weapon: "wpn_ak74".into(),
            ammo_in_clip: 17,
            reserve_ammo: 90,
            inventory_item_count: 12,
            inventory_weight_kg: 34.5,
            selected_inventory_uid: Some(7),
            inventory_open: false,
            pda_open: true,
            pda_active_tab: "quests".into(),
            pda_quest_count: 3,
            pda_blip_count: 9,
            elapsed_seconds: 42.0,
        })
        .unwrap();
        host.loaded.insert(
            "scripts/runtime_probe.script".into(),
            "snapshot = { xr_engine.api_version, xr_engine.world_loaded, xr_engine.level_name, xr_engine.alife_entity_count, xr_engine.online_entity_count, level == nil, alife == nil, xr_engine.actor.x, xr_engine.actor.health, xr_engine.camera.yaw, xr_engine.weapon.section, xr_engine.weapon.ammo_in_clip, xr_engine.ui.pda_open, xr_engine.ui.inventory_weight_kg, xr_engine.ui.selected_inventory_uid, xr_engine.ui.pda_active_tab, xr_engine.ui.pda_quest_count, xr_engine.ui.pda_blip_count, xr_engine.elapsed_seconds }".into(),
        );
        host.do_file("scripts/runtime_probe.script").unwrap();
        let lua = host.runtime.as_ref().unwrap();
        let snapshot: mlua::Table = lua.globals().get("snapshot").unwrap();
        assert_eq!(snapshot.get::<u32>(1).unwrap(), 1);
        assert!(snapshot.get::<bool>(2).unwrap());
        assert_eq!(snapshot.get::<String>(3).unwrap(), "l01_escape");
        assert_eq!(snapshot.get::<usize>(4).unwrap(), 128);
        assert_eq!(snapshot.get::<usize>(5).unwrap(), 24);
        assert!(snapshot.get::<bool>(6).unwrap());
        assert!(snapshot.get::<bool>(7).unwrap());
        assert_eq!(snapshot.get::<f32>(8).unwrap(), 1.0);
        assert_eq!(snapshot.get::<f32>(9).unwrap(), 0.75);
        assert_eq!(snapshot.get::<f32>(10).unwrap(), 1.25);
        assert_eq!(snapshot.get::<String>(11).unwrap(), "wpn_ak74");
        assert_eq!(snapshot.get::<u32>(12).unwrap(), 17);
        assert!(snapshot.get::<bool>(13).unwrap());
        assert_eq!(snapshot.get::<f32>(14).unwrap(), 34.5);
        assert_eq!(snapshot.get::<u64>(15).unwrap(), 7);
        assert_eq!(snapshot.get::<String>(16).unwrap(), "quests");
        assert_eq!(snapshot.get::<usize>(17).unwrap(), 3);
        assert_eq!(snapshot.get::<usize>(18).unwrap(), 9);
        assert_eq!(snapshot.get::<f32>(19).unwrap(), 42.0);
        assert!(host.bindings.contains("xr_engine"));
    }

    #[cfg(feature = "lua")]
    #[test]
    fn lua_runtime_commands_are_queued_and_drained_in_order() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.register_runtime_snapshot(RuntimeSnapshot {
            level_name: None,
            world_loaded: false,
            alife_entity_count: 0,
            online_entity_count: 0,
            actor_position: [0.0; 3],
            actor_health: 1.0,
            actor_stamina: 1.0,
            actor_radiation: 0.0,
            actor_bleeding: 0.0,
            camera_yaw: 0.0,
            camera_pitch: 0.0,
            active_weapon: String::new(),
            ammo_in_clip: 0,
            reserve_ammo: 0,
            inventory_item_count: 0,
            inventory_weight_kg: 0.0,
            selected_inventory_uid: None,
            inventory_open: false,
            pda_open: false,
            pda_active_tab: "map".into(),
            pda_quest_count: 0,
            pda_blip_count: 0,
            elapsed_seconds: 0.0,
        })
        .unwrap();
        host.loaded.insert(
            "scripts/commands.script".into(),
            "xr_engine.commands.toggle_inventory(); xr_engine.commands.close_pda(); xr_engine.commands.toggle_pda(); xr_engine.commands.select_pda_tab('QUESTS')".into(),
        );
        host.do_file("scripts/commands.script").unwrap();
        assert_eq!(
            host.drain_runtime_commands().unwrap(),
            vec![
                RuntimeCommand::ToggleInventory,
                RuntimeCommand::ClosePda,
                RuntimeCommand::TogglePda,
                RuntimeCommand::SelectPdaTab("quests".into()),
            ]
        );
        assert!(host.drain_runtime_commands().unwrap().is_empty());
    }

    #[cfg(feature = "lua")]
    #[test]
    fn registering_empty_global_name_is_rejected() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        assert!(matches!(
            host.register_global("  ", 1_i64),
            Err(ScriptError::InvalidName(_))
        ));
    }

    #[cfg(feature = "lua")]
    #[test]
    fn do_file_reports_lua_runtime_errors_with_the_script_path() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded
            .insert("scripts/broken.script".into(), "error('broken')".into());
        let error = host.do_file("scripts/broken.script").unwrap_err();
        assert!(
            matches!(error, ScriptError::Runtime(message) if message.contains("scripts/broken.script"))
        );
    }

    #[test]
    fn legacy_binding_expectations_are_not_reported_as_registered_globals() {
        let b = BindingRegistry::with_anomaly_defaults();
        assert!(b.expects("xr_effects"));
        assert!(b.expects("level"));
        assert!(!b.contains("xr_effects"));
        assert!(!b.contains("level"));
        assert!(b.names.is_empty());
    }

    #[test]
    fn discover_vfs_includes_scriptx_and_ignores_non_script_files() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("xray_script_discovery_{nonce}"));
        let scripts = root.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("bind_stalker.script"), b"function bind() end").unwrap();
        std::fs::write(scripts.join("custom.scriptx"), b"function custom() end").unwrap();
        std::fs::write(scripts.join("notes.txt"), b"not a script").unwrap();

        let mut vfs = VirtualFileSystem::new();
        vfs.mount_loose_dir(&root);
        let host = ScriptHost::new(ScriptHostConfig::default());
        let discovered = host.discover_vfs(&vfs).unwrap();
        let paths: Vec<_> = discovered
            .iter()
            .map(|script| script.vfs_path.as_str())
            .collect();

        assert!(paths.contains(&"gamedata/scripts/bind_stalker.script"));
        assert!(paths.contains(&"gamedata/scripts/custom.scriptx"));
        assert!(!paths.iter().any(|path| path.ends_with("notes.txt")));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn script_source_filter_accepts_script_and_scriptx_case_insensitively() {
        for path in [
            "scripts/bind_stalker.script",
            "scripts/custom.scriptx",
            "SCRIPTS/PLUGIN.SCRIPTX",
        ] {
            assert!(is_script_source(path), "{path} should be discovered");
        }
        for path in [
            "scripts/readme.txt",
            "scripts/shader.script.bak",
            "scripts/plugin.scriptx.tmp",
        ] {
            assert!(!is_script_source(path), "{path} must not be discovered");
        }
    }

    #[test]
    fn bootstrap_order_nonempty() {
        assert!(!anomaly_bootstrap_order().is_empty());
    }

    #[cfg(feature = "lua")]
    #[test]
    fn load_and_dofile_keeps_script_globals_between_files() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        host.loaded.insert(
            "first.script".into(),
            "function update() return 7 end".into(),
        );
        host.loaded
            .insert("second.script".into(), "result = update()".into());
        host.do_file("first.script").unwrap();
        host.do_file("second.script").unwrap();
        let result: i64 = host
            .runtime
            .as_ref()
            .unwrap()
            .globals()
            .get("result")
            .unwrap();
        assert_eq!(result, 7);
    }
}
