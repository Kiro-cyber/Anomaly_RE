# Матрица требований порта Anomaly_RE

| Gate | Требование | Статус |
|---|---|---|
| 0 | Baseline | частично |
| 1 | DX11 device/swapchain | scaffold |
| 2 | Renderer-neutral API | **done** |
| 3 | Scene on DX11 | нет |
| 4 | LuaJIT | scaffold |
| 5 | 22 mods | нет |
| 6 | Packaging | нет |

Gate 2: `xray-render-api` + `Dx12Backend` (Deref to DX12) + engine `Option<Dx12Backend>`.
