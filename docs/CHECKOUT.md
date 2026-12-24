# Как скачать и собрать (Windows)

```bat
git clone -b feature/port-parity https://github.com/Kiro-cyber/Anomaly_RE.git
cd Anomaly_RE

python scripts\apply_gate2_engine.py
python scripts\apply_mods_mount_main.py
python scripts\apply_engine_startup.py

cargo test -p xray-vfs
cargo test -p xray-render-dx11
cargo test -p xray-scripting
cargo build -p xray-engine --release
```

Установка Anomaly — `anomaly_re_launcher.cfg`:

```
game_root=D:\Games\Anomaly
log_dir=logs
```

Моды: `<game_root>\mods\<ИмяМода>\`
