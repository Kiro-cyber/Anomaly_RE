# Матрица требований порта Anomaly_RE

Источник истины по **завершению** порта: [`RUST_EDITION_MIGRATION.md`](RUST_EDITION_MIGRATION.md).  
Ранний план LTX: [`plans/phase1_migration_plan.md`](plans/phase1_migration_plan.md).

> Исправление DX12-кода повышает стабильность текущей реализации, но **не** заменяет Gate 1–6.

## Действующая цель

| Решение | Значение |
|---|---|
| Игра | Anomaly **1.5.3** + 22 целевых мода |
| Графика | **Только DX11** (DX12 не остаётся выбираемым backend) |
| Скрипты | **LuaJIT 5.1** + API X-Ray/Anomaly |
| Ассеты | Уже установленная игра, без переупаковки оригиналов |

## Gates

| Gate | Требование | Реализация | Доказательство | Статус |
|---|---|---|---|---|
| 0 | Baseline build/test | workspace crates | CI / локальный `cargo test` | частично |
| 1 | DX11 device/swapchain | `xray-render-dx11` | headless lifecycle tests; HW на Windows+`d3d11` | **scaffold** |
| 2 | Renderer-neutral API | `xray-render-api` | engine зависит от trait, не от Dx12* | **scaffold** |
| 3 | Scene rendering на DX11 | dx11 + bridge | кадр уровня Anomaly | нет |
| 4 | LuaJIT + API | `xray-scripting` | `do_file` реальных `.script` | scaffold only |
| 5 | 22 мода | — | чеклист модов в RUST_EDITION_MIGRATION | нет |
| 6 | Упаковка standalone | — | installer / zip runtime | нет |

## Текущий код vs цель

| Факт в репозитории | Целевое требование |
|---|---|
| `xray-render-dx12` + зависимость engine → dx12 | `xray-render-dx11` единственный backend |
| `RenderBridge` знает `Dx12Renderer` | `RendererBackend` + нейтральные пакеты |
| нет LuaJIT / mlua | `xray-scripting` с VM |
| C++ в `src/` | только reference, не runtime |

## Не смешивать

- Аудит/фикс LZO, HUD, сети на DX12 runtime = подготовка и parity-исследования.
- Завершение порта = Gate 1→6 по RUST_EDITION_MIGRATION.md.
