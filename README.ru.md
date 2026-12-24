# Anomaly_RE — порт S.T.A.L.K.E.R. Anomaly на Rust

Чистый Rust-порт движка X-Ray / Anomaly (не обёртка над C++).

## Цель

Повторить single-player пайплайн Anomaly на Rust:

- VFS + LTX + форматы X-Ray  
- Рендер: **целевой DX11**, сейчас также DX12 (переходный)  
- Скрипты: **LuaJIT 5.1** (Gate 4 в работе)  
- 22 мода Anomaly (Gate 5)  

План: [`docs/RUST_EDITION_MIGRATION.md`](docs/RUST_EDITION_MIGRATION.md)  
Матрица: [`docs/REQUIREMENTS_MATRIX.md`](docs/REQUIREMENTS_MATRIX.md)

## Статус gates

| Gate | Содержание | Статус |
|------|------------|--------|
| 0 | Baseline / сборка | частично |
| 1 | DX11 device + swapchain | **готово** |
| 2 | Нейтральный API рендера + DX12 backend | **готово** |
| 3 | Сцена на DX11 | минимальный clear/scene |
| 4 | LuaJIT host | discovery + registry |
| 5 | 22 мода | нет |
| 6 | Упаковка | нет |

## Ветка для проверки

```text
feature/port-parity
```

```bash
git clone -b feature/port-parity https://github.com/Kiro-cyber/Anomaly_RE.git
cd Anomaly_RE
```

### Windows (реальный DX11)

```bat
cargo test -p xray-render-dx11
cargo test -p xray-render-api
cargo test -p xray-scripting
```

### DX12 (текущий игровой путь engine)

```bat
cargo build -p xray-engine --release
```

## Структура крейтов

- `xray-vfs` — архивы / FS  
- `xray-formats` — OGF/OMF/DDS/…  
- `xray-render-api` — `RendererBackend`, `FrameSubmit`  
- `xray-render-dx11` — Gate 1–3  
- `xray-render-dx12` — текущий полный рендер + `Dx12Backend`  
- `xray-scripting` — Gate 4 host  
- `xray-engine` — runtime, HUD, ALife, UI  
- `xray-net` / `xray-audio` — сеть и звук  

## Важно

Полный порт Anomaly — большой объём работы. Сейчас готовы **Gate 1–2**, каркас **Gate 3–4**, игровой путь идёт через DX12 с нейтральным API. Проверяйте на Windows с GPU.
