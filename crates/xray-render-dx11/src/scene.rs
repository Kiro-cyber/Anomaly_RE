//! Gate 3 — minimal scene submission on DX11.
//! Clears the backbuffer and records a scene frame descriptor.
//! Geometry/meshes land in later Gate 3 milestones.

use crate::device::Dx11Error;
use crate::Dx11Renderer;
use xray_render_api::{CameraFrame, FrameLight, FrameSubmit};

#[derive(Clone, Debug, Default)]
pub struct SceneFrame {
    pub camera: CameraFrame,
    pub lights: Vec<FrameLight>,
    pub clear_color: [f32; 4],
    pub vsync: bool,
}

impl SceneFrame {
    pub fn sky_clear(camera: CameraFrame) -> Self {
        Self {
            camera,
            lights: Vec::new(),
            clear_color: [0.05, 0.08, 0.12, 1.0],
            vsync: true,
        }
    }
}

impl Dx11Renderer {
    /// Gate 3 entry: submit a scene frame (clear + light list via RendererBackend).
    pub fn draw_scene(&mut self, scene: &SceneFrame) -> Result<(), Dx11Error> {
        let frame = FrameSubmit {
            camera: scene.camera,
            lights: scene.lights.clone(),
            clear_color: scene.clear_color,
            vsync: scene.vsync,
            ..Default::default()
        };
        self.begin_frame()?;
        self.submit(&frame)?;
        self.present()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dx11Renderer;

    #[test]
    fn headless_scene_draw() {
        let mut r = Dx11Renderer::headless(800, 600);
        let scene = SceneFrame::sky_clear(CameraFrame::default());
        r.draw_scene(&scene).unwrap();
    }
}
