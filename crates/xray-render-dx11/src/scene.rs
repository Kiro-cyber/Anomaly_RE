//! Gate 3 — scene submission on DX11.

use crate::device::Dx11Error;
use crate::Dx11Renderer;
use xray_render_api::{CameraFrame, FrameLight, FrameSubmit, MeshPacket, ParticlePacket, SkinnedMeshPacket};

#[derive(Clone, Debug, Default)]
pub struct SceneFrame {
    pub camera: CameraFrame,
    pub lights: Vec<FrameLight>,
    pub static_meshes: Vec<MeshPacket>,
    pub dynamic_meshes: Vec<MeshPacket>,
    pub skinned_meshes: Vec<SkinnedMeshPacket>,
    pub particles: Vec<ParticlePacket>,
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
        // The current DX11 backend can clear and present, and mesh buffers can be
        // uploaded independently, but it does not yet bind shaders/input layouts or
        // issue Draw/DrawIndexed. Fail explicitly instead of presenting a blank frame
        // while reporting that scene meshes were rendered.
        if !scene.static_meshes.is_empty()
            || !scene.dynamic_meshes.is_empty()
            || !scene.skinned_meshes.is_empty()
            || !scene.particles.is_empty()
        {
            return Err(Dx11Error::NotAvailable(
                "DX11 scene mesh, skinning, and particle draw pipelines are not implemented",
            ));
        }

        let frame = FrameSubmit {
            camera: scene.camera,
            lights: scene.lights.clone(),
            clear_color: scene.clear_color,
            vsync: scene.vsync,
            ..Default::default()
        };
        self.begin_frame()?;
        self.submit(&frame)?;
        scene.last_mesh_count = 0;
        self.present()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dx11Renderer;

    #[test]
    fn scene_mesh_submission_fails_until_draw_pipeline_exists() {
        let mut renderer = Dx11Renderer::headless(800, 600);
        let mut scene = SceneFrame::sky_clear(CameraFrame::default());
        scene.static_meshes.push(MeshPacket {
            name: "triangle".into(),
            vertices_xyz: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2],
            ..Default::default()
        });

        let error = renderer.draw_scene(&mut scene).unwrap_err();
        assert!(error.to_string().contains("draw pipelines are not implemented"));
        assert_eq!(scene.last_mesh_count, 0);
    }

    #[test]
    fn scene_frame_exposes_and_rejects_skinning_and_particle_packets() {
        let mut renderer = Dx11Renderer::headless(800, 600);
        let mut scene = SceneFrame::sky_clear(CameraFrame::default());
        scene.skinned_meshes.push(SkinnedMeshPacket::default());
        assert!(renderer.draw_scene(&mut scene).unwrap_err().to_string().contains("draw pipelines"));

        let mut scene = SceneFrame::sky_clear(CameraFrame::default());
        scene.particles.push(ParticlePacket::default());
        assert!(renderer.draw_scene(&mut scene).unwrap_err().to_string().contains("draw pipelines"));
    }

    #[test]
    fn headless_scene_draw() {
        let mut r = Dx11Renderer::headless(800, 600);
        let mut scene = SceneFrame::sky_clear(CameraFrame::default());
        r.draw_scene(&mut scene).unwrap();
    }
}
