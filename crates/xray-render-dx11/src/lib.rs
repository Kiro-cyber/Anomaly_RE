//! DirectX 11 backend for Anomaly_RE (Gate 1–3).
//!
//! ## Windows
//! Real `D3D11CreateDevice` + DXGI swap chain (`CreateSwapChainForHwnd` / classic).
//!
//! ## Non-Windows / CI
//! Headless stubs keep the `RendererBackend` lifecycle testable without a GPU.

#![forbid(unsafe_op_in_unsafe_fn)]

use xray_render_api::{FrameSubmit, RendererBackend};

mod device;
mod scene;
mod swapchain;

pub use device::{Dx11Device, Dx11Error};
pub use scene::SceneFrame;
pub use swapchain::Dx11Swapchain;

pub struct Dx11Renderer {
    pub device: Dx11Device,
    pub swapchain: Option<Dx11Swapchain>,
    width: u32,
    height: u32,
    vsync: bool,
}

impl Dx11Renderer {
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            device: Dx11Device::headless(),
            swapchain: Some(Dx11Swapchain::headless(width, height)),
            width: width.max(1),
            height: height.max(1),
            vsync: true,
        }
    }

    pub fn new() -> Result<Self, Dx11Error> {
        let device = Dx11Device::create()?;
        Ok(Self {
            device,
            swapchain: None,
            width: 1,
            height: 1,
            vsync: true,
        })
    }

    #[cfg(windows)]
    pub fn attach_window(
        &mut self,
        hwnd: windows::Win32::Foundation::HWND,
        width: u32,
        height: u32,
    ) -> Result<(), Dx11Error> {
        let width = width.max(1);
        let height = height.max(1);
        let mut sc = Dx11Swapchain::create_for_hwnd(&self.device, hwnd, width, height)?;
        sc.set_vsync(self.vsync);
        self.swapchain = Some(sc);
        self.width = width;
        self.height = height;
        Ok(())
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
        if let Some(sc) = self.swapchain.as_mut() {
            sc.set_vsync(vsync);
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn is_headless(&self) -> bool {
        self.device.is_headless()
    }

    pub fn feature_level(&self) -> Option<&'static str> {
        self.device.feature_level()
    }
}

impl RendererBackend for Dx11Renderer {
    type Error = Dx11Error;

    fn resize(&mut self, width: u32, height: u32) -> Result<(), Self::Error> {
        self.width = width.max(1);
        self.height = height.max(1);
        if let Some(sc) = self.swapchain.as_mut() {
            sc.resize(&self.device, self.width, self.height)?;
        }
        Ok(())
    }

    fn begin_frame(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Self::Error> {
        if let Some(sc) = self.swapchain.as_mut() {
            sc.set_vsync(frame.vsync);
            sc.clear(&self.device, frame.clear_color)?;
        }
        Ok(())
    }

    fn present(&mut self) -> Result<(), Self::Error> {
        if let Some(sc) = self.swapchain.as_mut() {
            sc.present()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xray_render_api::FrameSubmit;

    #[test]
    fn headless_frame_lifecycle() {
        let mut r = Dx11Renderer::headless(1280, 720);
        assert!(r.is_headless());
        r.begin_frame().unwrap();
        r.submit(&FrameSubmit {
            clear_color: [0.02, 0.02, 0.03, 1.0],
            vsync: true,
            ..Default::default()
        })
        .unwrap();
        r.present().unwrap();
        r.resize(1920, 1080).unwrap();
        assert_eq!(r.dimensions(), (1920, 1080));
    }

    #[test]
    fn headless_clear_records_color() {
        let mut r = Dx11Renderer::headless(640, 480);
        let color = [0.1, 0.2, 0.3, 1.0];
        r.submit(&FrameSubmit {
            clear_color: color,
            ..Default::default()
        })
        .unwrap();
        let sc = r.swapchain.as_ref().unwrap();
        assert_eq!(sc.last_clear, color);
    }
}
