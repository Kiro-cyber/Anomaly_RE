//! DirectX 11 backend for Anomaly_RE (Gate 1 scaffold).

#![forbid(unsafe_op_in_unsafe_fn)]

use xray_render_api::{FrameSubmit, RendererBackend};

mod device;
mod swapchain;

pub use device::{Dx11Device, Dx11Error};
pub use swapchain::Dx11Swapchain;

pub struct Dx11Renderer {
    pub device: Dx11Device,
    pub swapchain: Option<Dx11Swapchain>,
    width: u32,
    height: u32,
}

impl Dx11Renderer {
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            device: Dx11Device::headless(),
            swapchain: None,
            width: width.max(1),
            height: height.max(1),
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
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
            sc.clear(&self.device, frame.clear_color)?;
        }
        let _ = frame;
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
        r.begin_frame().unwrap();
        r.submit(&FrameSubmit {
            clear_color: [0.02, 0.02, 0.03, 1.0],
            ..Default::default()
        })
        .unwrap();
        r.present().unwrap();
    }
}
