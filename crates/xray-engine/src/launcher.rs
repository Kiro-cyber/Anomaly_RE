//! Gate 6 — standalone launcher helpers (non-destructive game install binding).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LauncherConfig {
    pub game_root: PathBuf,
    pub log_dir: PathBuf,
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

impl LauncherConfig {
    pub fn config_path() -> PathBuf {
        PathBuf::from("anomaly_re_launcher.cfg")
    }

    pub fn load() -> Option<Self> {
        let text = fs::read_to_string(Self::config_path()).ok()?;
        let mut game_root = None;
        let mut log_dir = PathBuf::from("logs");
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim().trim_matches('"');
                match k {
                    "game_root" => game_root = Some(PathBuf::from(v)),
                    "log_dir" => log_dir = PathBuf::from(v),
                    _ => {}
                }
            }
        }
        Some(Self {
            game_root: game_root?,
            log_dir,
        })
    }

    pub fn save(&self) -> Result<(), LauncherError> {
        let body = format!(
            "# Anomaly_RE launcher config (non-destructive)\ngame_root={}\nlog_dir={}\n",
            self.game_root.display(),
            self.log_dir.display()
        );
        fs::write(Self::config_path(), body).map_err(|e| LauncherError::Io(e.to_string()))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_empty_dir() {
        let dir = std::env::temp_dir().join(format!("are_empty_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        assert!(validate_game_root(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reject_archive_name_with_unrelated_extension() {
        let dir = std::env::temp_dir().join(format!("are_fake_archive_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("backup.dbg"), b"not an X-Ray archive").unwrap();
        fs::create_dir_all(dir.join("fake.db0")).unwrap();
        assert!(validate_game_root(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reject_archive_names_without_numeric_suffix() {
        let dir = std::env::temp_dir().join(format!("are_unnumbered_archive_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("anomaly.db"), b"not a numbered X-Ray archive").unwrap();
        fs::write(dir.join("anomaly.xdb"), b"not a numbered X-Ray archive").unwrap();
        assert!(validate_game_root(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_numbered_xray_archive() {
        let dir = std::env::temp_dir().join(format!("are_archive_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("anomaly-1.5.3.db0"), b"archive placeholder").unwrap();
        assert!(validate_game_root(&dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accept_gamedata_dir() {
        let dir = std::env::temp_dir().join(format!("are_gd_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("gamedata")).unwrap();
        assert!(validate_game_root(&dir).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
