//! Gate 6 — standalone launcher helpers (non-destructive game install binding).
//!
//! The launcher module is split into [`builds`] (named mod-load-order profiles)
//! and [`config`] (persistence of `anomaly_re_launcher.cfg`).

pub mod builds;
pub mod config;

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub use builds::{BuildProfile, unique_build_name};
pub use config::{LauncherConfig, validate_game_root};

/// A single mod entry in a launcher build profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModToggle {
    pub id: String,
    pub enabled: bool,
}

#[derive(Debug)]
pub enum LauncherError {
    InvalidRoot(String),
    Io(String),
}

impl std::fmt::Display for LauncherError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRoot(s) => write!(f, "invalid game root: {s}"),
            Self::Io(s) => write!(f, "launcher io: {s}"),
        }
    }
}

impl std::error::Error for LauncherError {}

pub fn open_session_log(log_dir: &Path) -> Result<File, LauncherError> {
    fs::create_dir_all(log_dir).map_err(|e| LauncherError::Io(e.to_string()))?;
    let path = log_dir.join("anomaly_re.log");
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| LauncherError::Io(e.to_string()))?;
    let _ = writeln!(
        f,
        "--- session {} ---",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    );
    Ok(f)
}

pub fn resolve_game_root(cli: Option<PathBuf>) -> Result<PathBuf, LauncherError> {
    if let Some(p) = cli {
        validate_game_root(&p)?;
        return Ok(p);
    }
    if let Ok(env) = std::env::var("ANOMALY_RE_GAME_ROOT") {
        let p = PathBuf::from(env);
        validate_game_root(&p)?;
        return Ok(p);
    }
    if let Some(cfg) = LauncherConfig::load() {
        validate_game_root(&cfg.game_root)?;
        return Ok(cfg.game_root);
    }
    let cwd = std::env::current_dir().map_err(|e| LauncherError::Io(e.to_string()))?;
    validate_game_root(&cwd)?;
    Ok(cwd)
}
