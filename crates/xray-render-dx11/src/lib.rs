//! DirectX 11 backend for Anomaly_RE (Gate 1–3).

#![forbid(unsafe_op_in_unsafe_fn)]

use xray_render_api::{FrameSubmit, RendererBackend};

mod cbuffer;
mod depth;
mod device;
mod mesh;
mod pipeline;
mod scene;
mod swapchain;

pub use cbuffer::FrameConstantBuffer;
pub use depth::{DepthDesc, DepthTarget};
pub use device::{Dx11Device, Dx11Error};
pub use mesh::UploadedMesh;
pub use pipeline::{FrameConstants, PipelineDesc, PrimitiveTopology, VERTEX_STRIDE};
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
        let width = width.max(1);
        let height = height.max(1);
        if let Some(sc) = self.swapchain.as_mut() {
            sc.resize(&self.device, width, height)?;
        }
        // Keep the renderer's reported size in sync with the committed swap-chain size.
        self.width = width;
        self.height = height;
        Ok(())
    }

    fn begin_frame(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Self::Error> {
        frame.validate().map_err(|error| Dx11Error::Other(error.to_string()))?;
        if !frame.clear_color.iter().all(|value| value.is_finite()) {
            return Err(Dx11Error::Other("clear color contains non-finite values".into()));
        }
        if frame.texture_uploads.iter().any(|texture| texture.validate().is_err()) {
            return Err(Dx11Error::NotAvailable("DX11 received an invalid texture upload payload"));
        }
        if !frame.static_meshes.is_empty()
            || !frame.dynamic_meshes.is_empty()
            || !frame.skinned_meshes.is_empty()
            || !frame.particles.is_empty()
            || !frame.texture_uploads.is_empty()
            || !frame.ui.is_empty()
            || !frame.ui_text.is_empty()
            || !frame.lights.is_empty()
        {
            return Err(Dx11Error::NotAvailable(
                "DX11 frame submission currently supports clear/present only; static/dynamic/skinned mesh, particle, texture upload, UI, text, and light pipelines are pending",
            ));
        }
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
    fn rejects_non_finite_clear_color() {
        let mut renderer = Dx11Renderer::headless(800, 600);
        renderer.begin_frame().unwrap();
        let frame = FrameSubmit {
            clear_color: [0.0, f32::INFINITY, 0.0, 1.0],
            ..Default::default()
        };
        assert!(renderer.submit(&frame).unwrap_err().to_string().contains("clear color"));
    }

    #[test]
    fn rejects_invalid_packet_numbers_before_feature_dispatch() {
        let mut renderer = Dx11Renderer::headless(320, 240);
        let frame = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket { w: f32::NAN, ..Default::default() }],
            ..Default::default()
        };
        assert!(renderer.submit(&frame).unwrap_err().to_string().contains("UI rectangle"));
    }

    #[test]
    fn frame_submission_rejects_unimplemented_scene_features() {
        let mut renderer = Dx11Renderer::headless(640, 480);
        let frame = FrameSubmit {
            skinned_meshes: vec![xray_render_api::SkinnedMeshPacket::default()],
            lights: vec![xray_render_api::FrameLight::default()],
            ..Default::default()
        };
        let error = renderer.submit(&frame).unwrap_err();
        assert!(error.to_string().contains("skinned mesh"));
    }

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
}
