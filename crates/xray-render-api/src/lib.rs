//! Renderer-neutral contracts (Gate 2).
//! Backends: primary `xray-render-dx12` and additional `xray-render-dx11`.

#![forbid(unsafe_op_in_unsafe_fn)]

pub type Mat4 = [[f32; 4]; 4];
pub type Vec3 = [f32; 3];
pub type ColorRgba = [f32; 4];

#[derive(Clone, Copy, Debug, Default)]
pub struct CameraFrame {
    pub view: Mat4,
    pub projection: Mat4,
    pub view_projection: Mat4,
    pub position: Vec3,
    pub near_z: f32,
    pub far_z: f32,
    pub fov_y_deg: f32,
}

impl CameraFrame {
    pub fn identity() -> Self {
        let id = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        Self {
            view: id,
            projection: id,
            view_projection: id,
            position: [0.0; 3],
            near_z: 0.1,
            far_z: 500.0,
            fov_y_deg: 67.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FrameLight {
    pub position: Vec3,
    pub range: f32,
    pub color: ColorRgba,
    pub direction: Vec3,
    pub light_type: u32,
    pub spot_params: [f32; 2],
    pub attenuation: [f32; 2],
}

impl Default for FrameLight {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            range: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            direction: [0.0, -1.0, 0.0],
            light_type: 0,
            spot_params: [1.0, 0.5],
            attenuation: [1.0, 0.5],
        }
    }
}

impl FrameLight {
    pub fn point(position: Vec3, range: f32, color: ColorRgba) -> Self {
        Self {
            position,
            range,
            color,
            light_type: 0,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeshPacket {
    pub name: String,
    pub vertices_xyz: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub world: Mat4,
    pub material: Option<MaterialDesc>,
}

/// Renderer-neutral skinning data. Matrices are supplied in mesh-local bone order.
#[derive(Clone, Debug, Default)]
pub struct SkinnedMeshPacket {
    pub mesh: MeshPacket,
    pub bone_matrices: Vec<Mat4>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParticleBlendMode {
    #[default]
    Alpha,
    Additive,
}

/// A world-space particle instance; texture lookup remains VFS/backend neutral.
#[derive(Clone, Debug, Default)]
pub struct ParticlePacket {
    pub position: Vec3,
    pub size: [f32; 2],
    pub rotation_radians: f32,
    pub color: ColorRgba,
    pub texture_vpath: Option<String>,
    pub blend: ParticleBlendMode,
}

#[derive(Clone, Debug, Default)]
pub struct MaterialDesc {
    pub name: String,
    pub diffuse_vpath: Option<String>,
    pub bump_vpath: Option<String>,
    pub base_color: ColorRgba,
}

/// CPU-side texture upload description. Pixels are tightly packed in the declared format; backends own GPU allocation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextureUpload {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub mip_levels: u32,
    pub format: TextureFormat,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextureFormat {
    #[default]
    Rgba8,
    Bgra8,
    R8,
    Bc1,
    Bc3,
    Bc5,
    Bc7,
}

#[derive(Clone, Debug, Default)]
pub struct UiDrawPacket {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: ColorRgba,
    pub texture_vpath: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct UiTextPacket {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size_px: f32,
    pub color: ColorRgba,
    pub font_vpath: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct FrameSubmit {
    pub camera: CameraFrame,
    pub lights: Vec<FrameLight>,
    pub static_meshes: Vec<MeshPacket>,
    pub dynamic_meshes: Vec<MeshPacket>,
    pub skinned_meshes: Vec<SkinnedMeshPacket>,
    pub particles: Vec<ParticlePacket>,
    pub texture_uploads: Vec<TextureUpload>,
    pub ui: Vec<UiDrawPacket>,
    pub ui_text: Vec<UiTextPacket>,
    pub clear_color: ColorRgba,
    pub vsync: bool,
}

pub trait RendererBackend {
    type Error: std::fmt::Debug;
    fn resize(&mut self, width: u32, height: u32) -> Result<(), Self::Error>;
    fn begin_frame(&mut self) -> Result<(), Self::Error>;
    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Self::Error>;
    fn present(&mut self) -> Result<(), Self::Error>;
}

/// Object-safe facade for runtime-selected renderers. Concrete backends keep their
/// native error types through RendererBackend; engine orchestration uses this facade.
pub trait RendererBackendDyn {
    fn resize(&mut self, width: u32, height: u32) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn begin_frame(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn present(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

impl<T> RendererBackendDyn for T
where
    T: RendererBackend,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    fn resize(&mut self, width: u32, height: u32) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::resize(self, width, height).map_err(Into::into)
    }
    fn begin_frame(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::begin_frame(self).map_err(Into::into)
    }
    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::submit(self, frame).map_err(Into::into)
    }
    fn present(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::present(self).map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_backend_dyn_is_object_safe() {
        fn accepts_runtime_backend(_: &mut dyn RendererBackendDyn) {}
        struct Mock;
        impl RendererBackend for Mock {
            type Error = std::io::Error;
            fn resize(&mut self, _: u32, _: u32) -> Result<(), Self::Error> { Ok(()) }
            fn begin_frame(&mut self) -> Result<(), Self::Error> { Ok(()) }
            fn submit(&mut self, _: &FrameSubmit) -> Result<(), Self::Error> { Ok(()) }
            fn present(&mut self) -> Result<(), Self::Error> { Ok(()) }
        }
        accepts_runtime_backend(&mut Mock);
    }

    #[test]
    fn frame_contract_carries_texture_uploads_and_text_ui() {
        let frame = FrameSubmit {
            texture_uploads: vec![TextureUpload {
                name: "ui/frame".into(), width: 4, height: 4, mip_levels: 1,
                format: TextureFormat::Rgba8, pixels: vec![255; 64],
            }],
            ui_text: vec![UiTextPacket {
                text: "Loading".into(), x: 10.0, y: 20.0, size_px: 18.0,
                color: [1.0; 4], font_vpath: Some("fonts/ui.fnt".into()),
            }],
            ..Default::default()
        };
        assert_eq!(frame.texture_uploads[0].pixels.len(), 64);
        assert_eq!(frame.ui_text[0].text, "Loading");
    }

    #[test]
    fn frame_contract_carries_skinning_particles_and_materials() {
        let material = MaterialDesc {
            name: "stalker/default".into(),
            diffuse_vpath: Some("textures/actors/stalker.dds".into()),
            ..Default::default()
        };
        let frame = FrameSubmit {
            static_meshes: vec![MeshPacket {
                material: Some(material.clone()),
                ..Default::default()
            }],
            skinned_meshes: vec![SkinnedMeshPacket {
                mesh: MeshPacket::default(),
                bone_matrices: vec![CameraFrame::identity().view],
            }],
            particles: vec![ParticlePacket {
                position: [1.0, 2.0, 3.0],
                size: [0.5, 0.5],
                texture_vpath: Some("textures/particles/smoke.dds".into()),
                blend: ParticleBlendMode::Additive,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(frame.static_meshes[0].material.as_ref().unwrap().name, material.name);
        assert_eq!(frame.skinned_meshes[0].bone_matrices.len(), 1);
        assert_eq!(frame.particles[0].blend, ParticleBlendMode::Additive);
    }
}
