//! Gate 3 — minimal scene submission on DX11.
//! Clears the backbuffer and records a scene frame descriptor.
//! Geometry/meshes land in later Gate 3 milestones.

use crate::device::Dx11Error;
use crate::Dx11Renderer;
use xray_render_api::{CameraFrame, FrameLight, FrameSubmit, MeshPacket};

#[derive(Clone, Debug, Default)]
pub struct SceneFrame {
    pub camera: CameraFrame,
    pub lights: Vec<FrameLight>,
    pub static_meshes: Vec<MeshPacket>,
    pub dynamic_meshes: Vec<MeshPacket>,
    pub clear_color: [f32; 4],
    pub vsync: bool,
    /// Filled by draw_scene for diagnostics (meshes not GPU-uploaded yet).
    pub last_mesh_count: u32,
}

impl SceneFrame {
    pub fn sky_clear(camera: CameraFrame) -> Self {
        Self {
            camera,
            lights: Vec::new(),
            static_meshes: Vec::new(),
            dynamic_meshes: Vec::new(),
            clear_color: [0.05, 0.08, 0.12, 1.0],
            vsync: true,
            last_mesh_count: 0,
        }
    }
}

impl Dx11Renderer {
    pub fn draw_scene(&mut self, scene: &mut SceneFrame) -> Result<(), Dx11Error> {
        let mesh_count = (scene.static_meshes.len() + scene.dynamic_meshes.len()) as u32;
        let frame = FrameSubmit {
            camera: scene.camera,
            lights: scene.lights.clone(),
            static_meshes: scene.static_meshes.clone(),
            dynamic_meshes: scene.dynamic_meshes.clone(),
            clear_color: scene.clear_color,
            vsync: scene.vsync,
            ..Default::default()
        };
        self.begin_frame()?;
        self.submit(&frame)?;
        scene.last_mesh_count = mesh_count;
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
        let mut scene = SceneFrame::sky_clear(CameraFrame::default());
        r.draw_scene(&mut scene).unwrap();
    }
}
