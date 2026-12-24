//! Gate 4+5 glue: discover Anomaly scripts through VFS after mods are mounted.

use xray_scripting::{ScriptHost, ScriptHostConfig};
use xray_vfs::VirtualFileSystem;

pub fn bootstrap_scripts(vfs: &VirtualFileSystem) -> ScriptHost {
    let mut host = ScriptHost::new(ScriptHostConfig {
        script_roots: vec![
            std::path::PathBuf::from("gamedata/scripts"),
            std::path::PathBuf::from("scripts"),
        ],
        enable_jit: true,
    });
    match host.bootstrap_anomaly(vfs) {
        Ok(n) => eprintln!("[scripts] preloaded {n} bootstrap script(s)"),
        Err(e) => eprintln!("[scripts] bootstrap: {e}"),
    }
    host
}
