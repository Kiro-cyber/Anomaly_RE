# Gate 1 — DX11 device / swapchain

## Done

- `Dx11Device::create()` → `D3D11CreateDevice` (hardware, then WARP fallback)
- Immediate context retained
- DXGI factory + swap chain:
  - preferred: `IDXGIFactory2::CreateSwapChainForHwnd` (flip discard)
  - fallback: classic `CreateSwapChain`
- RTV from backbuffer, `ClearRenderTargetView`, `Present`
- `ResizeBuffers` + RTV recreate
- Headless path for non-Windows / CI tests
- Implements `RendererBackend` from `xray-render-api`

## Windows usage

```rust
let mut r = Dx11Renderer::new()?;
r.attach_window(hwnd, width, height)?;
r.begin_frame()?;
r.submit(&FrameSubmit { clear_color: [0.1, 0.1, 0.15, 1.0], vsync: true, ..Default::default() })?;
r.present()?;
```

## Verify on Windows

```bat
cargo test -p xray-render-dx11
```

## Not in Gate 1

- Full scene/G-buffer (Gate 3)
- DX11 content parity with DX12 RenderBridge
