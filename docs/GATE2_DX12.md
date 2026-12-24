# Gate 2 — neutral API + direct DX12

## Done

- `xray-render-api`: `FrameSubmit`, `FrameLight`, `RendererBackend`
- `Dx12Backend`: wraps `Dx12Renderer`, `Deref`/`DerefMut`, implements `RendererBackend`
- `EngineRuntime.renderer: Option<Dx12Backend>`
- Engine UI/bridge/loading/level_transition take `&mut Dx12Backend`
- HUD lights: `FrameLight`; bridge uses `gpu_light_from_frame`

## Apply engine type migration

```bash
python scripts/apply_gate2_engine.py
```

## Usage

```rust
let mut backend = Dx12Backend::new(1)?;
backend.attach_window_with_frame_latency(hwnd, w, h, true)?;
backend.begin_frame()?;
RenderBridge::new(&mut backend, Default::default())?;
backend.end_frame(true)?;
```
