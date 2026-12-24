# Gate 3 — scene path on DX11 (minimal)

- `SceneFrame` + `Dx11Renderer::draw_scene`
- Clears backbuffer with sky color, submits lights via `FrameSubmit`
- No mesh pipeline yet (next milestone: upload simple triangle / level statics)

```rust
let mut r = Dx11Renderer::headless(1280, 720);
r.draw_scene(&SceneFrame::sky_clear(CameraFrame::default()))?;
```
