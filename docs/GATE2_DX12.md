# Gate 2 — neutral API + direct DX12

## Done

- `xray-render-api`: `FrameSubmit`, `FrameLight`, `RendererBackend`
- `xray-render-dx12::Dx12Backend`: implements trait on `Dx12Renderer`
- `gpu_light_from_frame` / `frame_light_from_gpu`
- HUD lights use `FrameLight`; `render_bridge` converts at DX12 boundary

## Still DX12-specific

- Full scene `RenderBridge` still takes `&mut Dx12Renderer`
- DescriptorIndex / push constants stay in bridge until further extraction

## Usage

```rust
use xray_render_api::{FrameSubmit, RendererBackend};
use xray_render_dx12::Dx12Backend;

let mut backend = Dx12Backend::new(1)?;
backend.begin_frame()?;
backend.submit(&FrameSubmit { vsync: true, ..Default::default() })?;
backend.present()?;
let r = backend.inner_mut(); // for RenderBridge
```
