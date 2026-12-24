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


#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn bootstrap_reads_scripts_from_mounted_gamedata() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after UNIX epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("xray_script_bootstrap_{nonce}"));
        let scripts = root.join("gamedata").join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("_g.script"), b"function game_start() end").unwrap();
        std::fs::write(scripts.join("xr_logic.script"), b"function logic_update() end").unwrap();
        std::fs::write(scripts.join("custom.script"), b"function custom_update() end").unwrap();

        let vfs = VirtualFileSystem::mount_game_root(&root).expect("mount temporary game root");
        let host = bootstrap_scripts(&vfs);

        assert_eq!(host.loaded_count(), 3);
        assert!(host.has_source("gamedata/scripts/_g.script"));
        assert!(host.has_source("gamedata/scripts/xr_logic.script"));
        assert!(host.has_source("gamedata/scripts/custom.script"));

        let _ = std::fs::remove_dir_all(&root);
    }
}
