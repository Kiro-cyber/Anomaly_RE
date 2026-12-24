# Anomaly_RE — порт S.T.A.L.K.E.R. Anomaly на Rust

Чистый Rust-порт движка X-Ray / Anomaly (не обёртка над C++).

## Цель

- VFS + LTX + форматы X-Ray
- Рендер: целевой **DX11**, переходный DX12
- Скрипты: **LuaJIT 5.1**
- **Моды оригинальной Anomaly** (папка `mods/`, VFS overlay)

## Статус gates

| Gate | Содержание | Статус |
|------|------------|--------|
| 1 | DX11 device + swapchain | **готово** |
| 2 | Neutralльный API + Dx12Backend | **готово** |
| 3 | Сцена DX11 | минимальный |
| 4 | LuaJIT | host (без embed) |
| 5 | Моды Anomaly | **loader** + mount |
| 6 | Упаковка | helpers (cfg/log/validate) |

## Ветка

```bash
git clone -b feature/port-parity https://github.com/Kiro-cyber/Anomaly_RE.git
```

## Моды

Кладите моды в `<установка Anomaly>/mods/<Имя>/` — движок монтирует их поверх `gamedata`.
Матрица из 22 модов — **целевой набор для проверки совместимости**, не отдельные порты.

```rust
use xray_vfs::mount_game_with_mods;
let (vfs, mods) = mount_game_with_mods(r"D:\Games\Anomaly", true)?;
```

См. `docs/GATE5_MODS.md`.

## Проверка на Windows

```bat
cargo test -p xray-vfs
cargo test -p xray-render-dx11
cargo test -p xray-scripting
cargo build -p xray-engine --release
```

После клона:
```bat
python scripts\apply_gate2_engine.py
python scripts\apply_mods_mount_main.py
```
