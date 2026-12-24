//! Gate 2: RendererBackend on top of Dx12Renderer (direct DX12 path).

use crate::lighting::GpuLight;
use crate::renderer::Dx12Renderer;
use xray_render_api::{FrameLight, FrameSubmit, RendererBackend};

#[derive(Debug, Clone)]
pub struct Dx12BackendError(pub String);

impl std::fmt::Display for Dx12BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "dx12 backend: {}", self.0)
    }
}

impl std::error::Error for Dx12BackendError {}

impl From<windows::core::Error> for Dx12BackendError {
    fn from(value: windows::core::Error) -> Self {
        Self(value.to_string())
    }
}

pub fn gpu_light_from_frame(light: &FrameLight) -> GpuLight {
    GpuLight {
        position: light.position,
        range: light.range,
        color: light.color,
        direction: light.direction,
        light_type: light.light_type,
        spot_params: light.spot_params,
        attenuation: light.attenuation,
    }
}

pub fn camera_constants_from_frame(
    camera: &xray_render_api::CameraFrame,
) -> crate::geometry_abi::CameraConstants {
    crate::geometry_abi::CameraConstants {
        view: camera.view,
        proj: camera.projection,
        view_proj: camera.view_projection,
        cam_pos: [
            camera.position[0],
            camera.position[1],
            camera.position[2],
            1.0,
        ],
        padding: [0.0; 12],
    }
}

pub fn frame_light_from_gpu(light: &GpuLight) -> FrameLight {
    FrameLight {
        position: light.position,
        range: light.range,
        color: light.color,
        direction: light.direction,
        light_type: light.light_type,
        spot_params: light.spot_params,
        attenuation: light.attenuation,
    }
}

pub struct Dx12Backend {
    pub renderer: Dx12Renderer,
    last_vsync: bool,
}

impl Dx12Backend {
    pub fn new(worker_count: usize) -> Result<Self, Dx12BackendError> {
        Ok(Self {
            renderer: Dx12Renderer::new(worker_count)?,
            last_vsync: true,
        })
    }

    pub fn from_renderer(renderer: Dx12Renderer) -> Self {
        Self {
            renderer,
            last_vsync: true,
        }
    }

    pub fn inner(&self) -> &Dx12Renderer {
        &self.renderer
    }

    pub fn inner_mut(&mut self) -> &mut Dx12Renderer {
        &mut self.renderer
    }

    pub fn into_inner(self) -> Dx12Renderer {
        self.renderer
    }
}

fn validate_frame(frame: &FrameSubmit) -> Result<(), Dx12BackendError> {
    for texture in &frame.texture_uploads {
        texture.validate().map_err(|error| {
            Dx12BackendError(format!("invalid texture upload '{}': {error}", texture.name))
        })?;
    }
    if !camera_constants_from_frame(&frame.camera).is_finite() {
        return Err(Dx12BackendError(
            "DX12 RendererBackend camera contains non-finite values".into(),
        ));
    }
    if !frame.static_meshes.is_empty()
        || !frame.dynamic_meshes.is_empty()
        || !frame.skinned_meshes.is_empty()
        || !frame.particles.is_empty()
    {
        return Err(Dx12BackendError(
            "DX12 RendererBackend does not yet submit static/dynamic/skinned meshes or particles".into(),
        ));
    }
    if !frame.ui.is_empty() || !frame.ui_text.is_empty() || !frame.texture_uploads.is_empty() {
        return Err(Dx12BackendError(
            "DX12 RendererBackend does not yet submit texture uploads, UI packets, or UI text".into(),
        ));
    }
    Ok(())
}

impl RendererBackend for Dx12Backend {
    type Error = Dx12BackendError;

    fn resize(&mut self, width: u32, height: u32) -> Result<(), Self::Error> {
        self.renderer.resize(width, height)?;
        Ok(())
    }

    fn begin_frame(&mut self) -> Result<(), Self::Error> {
        let _cmd = self.renderer.begin_frame()?;
        Ok(())
    }

    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Self::Error> {
        validate_frame(frame)?;
        self.last_vsync = frame.vsync;
        self.renderer.update_camera(&camera_constants_from_frame(&frame.camera))?;
        self.renderer.clear_backbuffer(frame.clear_color);
        if !frame.lights.is_empty() {
            let gpu: Vec<GpuLight> = frame.lights.iter().map(gpu_light_from_frame).collect();
            self.renderer.update_lights(&gpu)?;
        }
        let _ = &frame.camera;
        Ok(())
    }

    fn present(&mut self) -> Result<(), Self::Error> {
        self.renderer.end_frame(self.last_vsync)?;
        Ok(())
    }
}

impl std::ops::Deref for Dx12Backend {
    type Target = Dx12Renderer;
    fn deref(&self) -> &Self::Target {
        &self.renderer
    }
}

impl std::ops::DerefMut for Dx12Backend {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.renderer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_frame_is_mapped_to_gpu_constants() {
        let camera = xray_render_api::CameraFrame {
            view: [[1.0; 4]; 4],
            projection: [[2.0; 4]; 4],
            view_projection: [[3.0; 4]; 4],
            position: [4.0, 5.0, 6.0],
            ..Default::default()
        };
        let constants = camera_constants_from_frame(&camera);
        assert_eq!(constants.view, camera.view);
        assert_eq!(constants.proj, camera.projection);
        assert_eq!(constants.view_proj, camera.view_projection);
        assert_eq!(constants.cam_pos, [4.0, 5.0, 6.0, 1.0]);
        assert!(constants.is_finite());
    }

    #[test]
    fn rejects_non_finite_camera_values() {
        let frame = FrameSubmit {
            camera: xray_render_api::CameraFrame {
                position: [f32::NAN, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        };
        let error = validate_frame(&frame).unwrap_err();
        assert!(error.to_string().contains("camera"));
    }

    #[test]
    fn rejects_scene_meshes_instead_of_silently_dropping_them() {
        let frame = FrameSubmit {
            static_meshes: vec![xray_render_api::MeshPacket::default()],
            ..Default::default()
        };
        let error = validate_frame(&frame).unwrap_err();
        assert!(error.to_string().contains("meshes"));
    }

    #[test]
    fn rejects_ui_packets_instead_of_silently_dropping_them() {
        let frame = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket::default()],
            ..Default::default()
        };
        let error = validate_frame(&frame).unwrap_err();
        assert!(error.to_string().contains("UI packets"));
    }

    #[test]
    fn rejects_skinned_meshes_and_particles_until_gpu_submission_is_wired() {
        let skinned = FrameSubmit {
            skinned_meshes: vec![xray_render_api::SkinnedMeshPacket::default()],
            ..Default::default()
        };
        assert!(validate_frame(&skinned).unwrap_err().to_string().contains("skinned"));
        let particles = FrameSubmit {
            particles: vec![xray_render_api::ParticlePacket::default()],
            ..Default::default()
        };
        assert!(validate_frame(&particles).unwrap_err().to_string().contains("particles"));
    }

    #[test]
    fn rejects_texture_uploads_and_text_ui_until_backend_support_exists() {
        let texture = FrameSubmit {
            texture_uploads: vec![xray_render_api::TextureUpload {
                width: 1, height: 1, pixels: vec![0; 4], ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_frame(&texture).unwrap_err().to_string().contains("texture uploads"));
        let text = FrameSubmit {
            ui_text: vec![xray_render_api::UiTextPacket { text: "test".into(), ..Default::default() }],
            ..Default::default()
        };
        assert!(validate_frame(&text).unwrap_err().to_string().contains("UI text"));
    }

    #[test]
    fn accepts_clear_and_light_only_frames() {
        let frame = FrameSubmit {
            lights: vec![FrameLight::default()],
            ..Default::default()
        };
        assert!(validate_frame(&frame).is_ok());
    }

    #[test]
    fn light_roundtrip_preserves_fields() {
        let f = FrameLight::point([1.0, 2.0, 3.0], 7.5, [1.0, 0.7, 0.3, 2.0]);
        let g = gpu_light_from_frame(&f);
        let back = frame_light_from_gpu(&g);
        assert_eq!(back.position, f.position);
        assert_eq!(back.range, f.range);
        assert_eq!(back.color, f.color);
    }
}
