# Anomaly_RE — порт S.T.A.L.K.E.R. Anomaly на Rust

Чистый Rust-порт движка X-Ray / Anomaly (не обёртка над C++).

## Цель

- VFS + LTX + форматы X-Ray
- Рендер: **DX12-only** (DX11 не входит в целевую архитектуру)
- Скрипты: **LuaJIT 5.1**
- **Моды оригинальной Anomaly** (папка `mods/`, VFS overlay)

## Статус gates

| Gate | Содержание | Статус |
|------|------------|--------|
| 1 | DX12 device + swapchain + базовый draw | Реализация есть; аппаратная проверка зависит от Windows/DX12 |
| 2 | Renderer-neutral API + Dx12Backend | Контракты и адаптер есть; миграция UI producers и render bridge не завершена |
| 3 | DX12 scene pipeline | Основные mesh/texture/shader и scene passes реализованы; требуется runtime parity validation |
| 4 | LuaJIT 5.1 runtime | Встроенный runtime и частичный `xr_engine` API; полная Anomaly API/script parity не завершена |
| 5 | Моды Anomaly | VFS mod mounting реализован; DLTX/runtime hooks и совместимость модов требуют проверки |
| 6 | Упаковка | Инструменты упаковки есть; release validation продолжается |

## Ветка

```bash
git clone -b feature/port-parity https://github.com/Kiro-cyber/Anomaly_RE.git
```

## Моды

Кладите моды в `<установка Anomaly>/mods/<Имя>/` — движок монтирует их поверх `gamedata`.
Матрица из 22 модов — **целевой набор для проверки совместимости**, не отдельные порты.

```rust
use xray_vfs::mount_game_with_mods;
let (vfs, mods) = mount_game_with_mods(r"D:\\Games\\Anomaly", true)?;
```

См. `docs/GATE5_MODS.md`.

## Проверка на Windows

```bat
cargo test --manifest-path crates/Cargo.toml --workspace --all-targets
cargo clippy --manifest-path crates/Cargo.toml --workspace --all-targets
```
