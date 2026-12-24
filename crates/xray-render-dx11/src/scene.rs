//! Gate 3 — scene submission on DX11.

use crate::device::Dx11Error;
use crate::mesh::UploadedMesh;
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
        let mut uploaded = 0u32;
        for packet in scene.static_meshes.iter().chain(scene.dynamic_meshes.iter()) {
            if UploadedMesh::upload(&self.device, packet).is_ok() {
                uploaded += 1;
            }
        }
        scene.last_mesh_count = mesh_count.max(uploaded);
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
