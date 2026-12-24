# Матрица требований порта Anomaly_RE

| Gate | Требование | Статус |
|---|---|---|
| 0 | Baseline | частично |
| 1 | DX11 device/swapchain | **done** |
| 2 | Renderer-neutral API | **done** |
| 3 | Scene on DX11 | **minimal** (`SceneFrame::draw_scene`) |
| 4 | LuaJIT | **host** (discovery + bindings; no JIT embed yet) |
| 5 | 22 mods | нет |
| 6 | Packaging | нет |

Документы: `GATE1_DX11.md`, `GATE2_DX12.md`, `GATE3_DX11_SCENE.md`, `GATE4_LUAJIT.md`, `README.ru.md`.
