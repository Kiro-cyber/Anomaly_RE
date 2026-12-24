#!/usr/bin/env python3
"""Apply mod mount + script bootstrap to xray-engine main.rs."""
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
main = ROOT / "crates/xray-engine/src/main.rs"
t = main.read_text(encoding="utf-8")

if "ModManager" not in t:
    t = t.replace(
        "use xray_vfs::VirtualFileSystem;",
        "use xray_vfs::{ModManager, VirtualFileSystem};",
    )

if "bootstrap_scripts" not in t:
    t = t.replace(
        "use xray_engine::{\n    EngineConfig, EngineRuntime, NetworkSession, WindowConfig,\n};",
        "use xray_engine::{\n    bootstrap_scripts, EngineConfig, EngineRuntime, NetworkSession, WindowConfig,\n};",
    )

MOD = """
    // Gate 5: original Anomaly mods from <root>/mods/
    let mut mod_mgr = ModManager::new();
    match mod_mgr.scan_mods_dir(&layout.root_dir) {
        Ok(n) if n > 0 => {
            mod_mgr.enable_all();
            let mounted = mod_mgr.mount_enabled(&mut vfs);
            eprintln!("[mods] scanned {n}, mounted {mounted} overlay(s)");
        }
        Ok(_) => {}
        Err(e) => eprintln!("[mods] scan failed: {e}"),
    }
"""

if "mod_mgr.scan_mods_dir" not in t:
    needle = "vfs.mount_loose_dir(custom_gd);\n    }\n    if let Some(app_data)"
    if needle not in t:
        raise SystemExit("mount site not found")
    t = t.replace(
        needle,
        "vfs.mount_loose_dir(custom_gd);\n    }" + MOD + "    if let Some(app_data)",
    )

old = "let vfs = Arc::new(mount_vfs_from_args(&args)?);"
new = "let vfs = Arc::new(mount_vfs_from_args(&args)?);\n    let _scripts = bootstrap_scripts(&vfs);"
if "let _scripts = bootstrap_scripts" not in t:
    t = t.replace(old, new)

main.write_text(t, encoding="utf-8")
print("engine startup patches applied")
