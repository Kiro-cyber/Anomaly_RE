use super::device::{Dx11Device, Dx11Error};
use xray_render_api::ColorRgba;

pub struct Dx11Swapchain {
    width: u32,
    height: u32,
    pub last_clear: ColorRgba,
}

impl Dx11Swapchain {
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            last_clear: [0.0; 4],
        }
    }

    pub fn resize(&mut self, _device: &Dx11Device, width: u32, height: u32) -> Result<(), Dx11Error> {
        self.width = width.max(1);
        self.height = height.max(1);
        Ok(())
    }

    pub fn clear(&mut self, _device: &Dx11Device, color: ColorRgba) -> Result<(), Dx11Error> {
        self.last_clear = color;
        Ok(())
    }

    pub fn present(&mut self) -> Result<(), Dx11Error> {
        Ok(())
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
