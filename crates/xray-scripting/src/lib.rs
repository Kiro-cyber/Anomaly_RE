//! LuaJIT 5.1 scripting host for Anomaly_RE (Gate 4) — scaffold only.

#![forbid(unsafe_op_in_unsafe_fn)]

use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct ScriptHostConfig {
    pub script_roots: Vec<PathBuf>,
    pub enable_jit: bool,
}

#[derive(Debug, Default)]
pub struct ScriptHost {
    pub config: ScriptHostConfig,
}

#[derive(Debug, Clone)]
pub enum ScriptError {
    NotImplemented(&'static str),
    Io(String),
    Runtime(String),
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotImplemented(s) => write!(f, "scripting not implemented: {s}"),
            Self::Io(s) => write!(f, "script io: {s}"),
            Self::Runtime(s) => write!(f, "script runtime: {s}"),
        }
    }
}

impl std::error::Error for ScriptError {}

impl ScriptHost {
    pub fn new(config: ScriptHostConfig) -> Self {
        Self { config }
    }

    pub fn do_file(&mut self, path: &str) -> Result<(), ScriptError> {
        let _ = path;
        Err(ScriptError::NotImplemented(
            "LuaJIT embed pending Gate 4 (docs/RUST_EDITION_MIGRATION.md)",
        ))
    }

    pub fn do_string(&mut self, source: &str) -> Result<(), ScriptError> {
        let _ = source;
        Err(ScriptError::NotImplemented("LuaJIT embed pending Gate 4"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_reports_not_implemented() {
        let mut host = ScriptHost::new(ScriptHostConfig::default());
        assert!(matches!(host.do_file("bind_stalker.script"), Err(ScriptError::NotImplemented(_))));
    }
}
