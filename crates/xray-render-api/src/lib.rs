//! Renderer-neutral contracts (Gate 2).
//! Backends: temporary `xray-render-dx12` (`Dx12Backend`), target `xray-render-dx11`.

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
}

#[derive(Clone, Debug, Default)]
pub struct MaterialDesc {
    pub name: String,
    pub diffuse_vpath: Option<String>,
    pub bump_vpath: Option<String>,
    pub base_color: ColorRgba,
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
pub struct FrameSubmit {
    pub camera: CameraFrame,
    pub lights: Vec<FrameLight>,
    pub static_meshes: Vec<MeshPacket>,
    pub dynamic_meshes: Vec<MeshPacket>,
    pub ui: Vec<UiDrawPacket>,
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
