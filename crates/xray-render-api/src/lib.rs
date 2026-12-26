//! Renderer-neutral contracts (Gate 2).
//! Backend: `xray-render-dx12` (sole supported graphics backend).

#![forbid(unsafe_op_in_unsafe_fn)]

pub type Mat4 = [[f32; 4]; 4];
pub type Vec3 = [f32; 3];
pub type ColorRgba = [f32; 4];

#[derive(Clone, Copy, Debug)]
pub struct CameraFrame {
    pub view: Mat4,
    pub projection: Mat4,
    pub view_projection: Mat4,
    pub position: Vec3,
    pub near_z: f32,
    pub far_z: f32,
    pub fov_y_deg: f32,
}

impl Default for CameraFrame {
    fn default() -> Self {
        Self::identity()
    }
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
    /// Four local bone indices per vertex, paired with bone_weights.
    pub bone_indices: Vec<[u16; 4]>,
    /// Non-negative blend weights per vertex; normalized during skinning.
    pub bone_weights: Vec<[f32; 4]>,
}

/// Transform a normal with the inverse-transpose of the bone's linear transform.
/// Translation is intentionally ignored. A singular transform contributes a zero
/// vector; the caller's normalization fallback then supplies a stable normal.
fn transform_normal(matrix: Mat4, normal: Vec3) -> Vec3 {
    let a = matrix;
    let cofactors = [
        [
            a[1][1] * a[2][2] - a[1][2] * a[2][1],
            a[1][2] * a[2][0] - a[1][0] * a[2][2],
            a[1][0] * a[2][1] - a[1][1] * a[2][0],
        ],
        [
            a[0][2] * a[2][1] - a[0][1] * a[2][2],
            a[0][0] * a[2][2] - a[0][2] * a[2][0],
            a[0][1] * a[2][0] - a[0][0] * a[2][1],
        ],
        [
            a[0][1] * a[1][2] - a[0][2] * a[1][1],
            a[0][2] * a[1][0] - a[0][0] * a[1][2],
            a[0][0] * a[1][1] - a[0][1] * a[1][0],
        ],
    ];
    let determinant =
        a[0][0] * cofactors[0][0] + a[0][1] * cofactors[0][1] + a[0][2] * cofactors[0][2];
    if !determinant.is_finite() || determinant.abs() <= f32::EPSILON {
        return [0.0; 3];
    }
    let inverse_determinant = determinant.recip();
    [
        (cofactors[0][0] * normal[0] + cofactors[0][1] * normal[1] + cofactors[0][2] * normal[2])
            * inverse_determinant,
        (cofactors[1][0] * normal[0] + cofactors[1][1] * normal[1] + cofactors[1][2] * normal[2])
            * inverse_determinant,
        (cofactors[2][0] * normal[0] + cofactors[2][1] * normal[1] + cofactors[2][2] * normal[2])
            * inverse_determinant,
    ]
}

impl SkinnedMeshPacket {
    /// CPU skinning fallback shared by renderer backends without a GPU bone palette.
    pub fn skin_cpu(&self) -> Result<MeshPacket, FrameValidationError> {
        let count = self.mesh.vertices_xyz.len();
        if self.bone_indices.len() != count || self.bone_weights.len() != count {
            return Err(FrameValidationError(
                "skinned mesh bone indices/weights must match vertex count",
            ));
        }
        if self.bone_matrices.is_empty()
            || self
                .bone_matrices
                .iter()
                .flatten()
                .flatten()
                .any(|v| !v.is_finite())
        {
            return Err(FrameValidationError(
                "skinned mesh bone palette is empty or non-finite",
            ));
        }
        if count < 3
            || (!self.mesh.normals.is_empty() && self.mesh.normals.len() != count)
            || (!self.mesh.uvs.is_empty() && self.mesh.uvs.len() != count)
        {
            return Err(FrameValidationError(
                "skinned mesh vertex attributes or triangle topology are invalid",
            ));
        }
        let index_count = if self.mesh.indices.is_empty() {
            count
        } else {
            self.mesh.indices.len()
        };
        if index_count < 3
            || index_count % 3 != 0
            || self
                .mesh
                .indices
                .iter()
                .any(|index| *index as usize >= count)
        {
            return Err(FrameValidationError(
                "skinned mesh has invalid triangle-list indices",
            ));
        }
        if self
            .mesh
            .vertices_xyz
            .iter()
            .flatten()
            .any(|value| !value.is_finite())
            || self
                .mesh
                .normals
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || self
                .mesh
                .uvs
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || self
                .mesh
                .world
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || self
                .mesh
                .material
                .as_ref()
                .is_some_and(|material| material.base_color.iter().any(|value| !value.is_finite()))
        {
            return Err(FrameValidationError(
                "skinned mesh contains non-finite source mesh data",
            ));
        }
        let mut output = self.mesh.clone();
        for vertex in 0..count {
            let weights = self.bone_weights[vertex];
            if weights
                .iter()
                .any(|weight| !weight.is_finite() || *weight < 0.0)
            {
                return Err(FrameValidationError(
                    "skinned mesh has invalid bone weights",
                ));
            }
            let total: f32 = weights.iter().sum();
            if !total.is_finite() || total <= f32::EPSILON {
                return Err(FrameValidationError(
                    "skinned mesh vertex has zero total bone weight",
                ));
            }
            let mut position = [0.0; 3];
            let mut normal = [0.0; 3];
            for influence in 0..4 {
                let weight = weights[influence] / total;
                if weight == 0.0 {
                    continue;
                }
                let bone = usize::from(self.bone_indices[vertex][influence]);
                let matrix = self.bone_matrices.get(bone).ok_or(FrameValidationError(
                    "skinned mesh bone index is outside its palette",
                ))?;
                let source_normal = self
                    .mesh
                    .normals
                    .get(vertex)
                    .copied()
                    .unwrap_or([0.0, 1.0, 0.0]);
                let transformed_normal = transform_normal(*matrix, source_normal);
                for row in 0..3 {
                    let p = matrix[row][0] * self.mesh.vertices_xyz[vertex][0]
                        + matrix[row][1] * self.mesh.vertices_xyz[vertex][1]
                        + matrix[row][2] * self.mesh.vertices_xyz[vertex][2]
                        + matrix[row][3];
                    position[row] += p * weight;
                    normal[row] += transformed_normal[row] * weight;
                }
            }
            let length =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            if length.is_finite() && length > f32::EPSILON {
                for value in &mut normal {
                    *value /= length;
                }
            } else {
                normal = [0.0, 1.0, 0.0];
            }
            if position.iter().chain(normal.iter()).any(|v| !v.is_finite()) {
                return Err(FrameValidationError(
                    "skinned mesh produced non-finite vertex data",
                ));
            }
            output.vertices_xyz[vertex] = position;
            if output.normals.len() == count {
                output.normals[vertex] = normal;
            }
        }
        Ok(output)
    }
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

#[derive(Clone, Debug)]
pub struct MaterialDesc {
    pub name: String,
    pub diffuse_vpath: Option<String>,
    pub bump_vpath: Option<String>,
    pub base_color: ColorRgba,
}

impl Default for MaterialDesc {
    fn default() -> Self {
        Self {
            name: String::new(),
            diffuse_vpath: None,
            bump_vpath: None,
            base_color: [1.0; 4],
        }
    }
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

impl TextureUpload {
    /// Validate dimensions, mip-chain length and the exact tightly-packed byte count.
    pub fn validate(&self) -> Result<(), TextureUploadError> {
        if self.name.trim().is_empty() {
            return Err(TextureUploadError::EmptyName);
        }
        if self.width == 0 || self.height == 0 {
            return Err(TextureUploadError::ZeroDimensions);
        }
        if self.mip_levels == 0 {
            return Err(TextureUploadError::ZeroMipLevels);
        }
        let max_mips = 32 - self.width.max(self.height).leading_zeros();
        if self.mip_levels > max_mips {
            return Err(TextureUploadError::TooManyMipLevels {
                supplied: self.mip_levels,
                maximum: max_mips,
            });
        }

        let mut expected = 0usize;
        let (block_bytes, bytes_per_pixel) = match self.format {
            TextureFormat::Rgba8 | TextureFormat::Bgra8 => (0usize, 4usize),
            TextureFormat::R8 => (0, 1),
            TextureFormat::Bc1 => (8, 0),
            TextureFormat::Bc3 | TextureFormat::Bc5 | TextureFormat::Bc7 => (16, 0),
        };
        let (mut width, mut height) = (self.width, self.height);
        for _ in 0..self.mip_levels {
            let level_bytes = if block_bytes != 0 {
                let blocks_w = (width as usize).div_ceil(4);
                let blocks_h = (height as usize).div_ceil(4);
                blocks_w
                    .checked_mul(blocks_h)
                    .and_then(|n| n.checked_mul(block_bytes))
            } else {
                (width as usize)
                    .checked_mul(height as usize)
                    .and_then(|n| n.checked_mul(bytes_per_pixel))
            }
            .ok_or(TextureUploadError::SizeOverflow)?;
            expected = expected
                .checked_add(level_bytes)
                .ok_or(TextureUploadError::SizeOverflow)?;
            width = (width / 2).max(1);
            height = (height / 2).max(1);
        }
        if self.pixels.len() != expected {
            return Err(TextureUploadError::InvalidByteLength {
                expected,
                actual: self.pixels.len(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureUploadError {
    EmptyName,
    ZeroDimensions,
    ZeroMipLevels,
    TooManyMipLevels { supplied: u32, maximum: u32 },
    SizeOverflow,
    InvalidByteLength { expected: usize, actual: usize },
}

impl std::fmt::Display for TextureUploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyName => write!(f, "texture upload name must not be empty"),
            Self::ZeroDimensions => write!(f, "texture dimensions must be non-zero"),
            Self::ZeroMipLevels => write!(f, "texture must contain at least one mip level"),
            Self::TooManyMipLevels { supplied, maximum } => write!(
                f,
                "texture has {supplied} mip levels; maximum for dimensions is {maximum}"
            ),
            Self::SizeOverflow => write!(f, "texture upload byte size overflow"),
            Self::InvalidByteLength { expected, actual } => {
                write!(f, "texture upload has {actual} bytes; expected {expected}")
            }
        }
    }
}

impl std::error::Error for TextureUploadError {}

#[derive(Clone, Debug)]
pub struct UiDrawPacket {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Normalized texture coordinates in [u0, v0, u1, v1] order.
    pub uv_rect: [f32; 4],
    pub color: ColorRgba,
    pub texture_vpath: Option<String>,
}

impl Default for UiDrawPacket {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            color: [0.0; 4],
            texture_vpath: None,
        }
    }
}

/// Renderer-neutral glyph geometry for a pre-shaped bitmap-font run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiGlyphPacket {
    pub screen_rect: [f32; 4],
    pub uv_rect: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct UiTextPacket {
    /// Original text retained for diagnostics, accessibility and backend logging.
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size_px: f32,
    pub color: ColorRgba,
    /// VFS path of the resolved bitmap-font atlas texture.
    pub font_vpath: Option<String>,
    /// Glyph quads generated by the shared font/layout layer.
    pub glyphs: Vec<UiGlyphPacket>,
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

/// Shared numeric validation for renderer-neutral frame packets. Backends call this
/// before touching GPU state so malformed data is rejected consistently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameValidationError(pub &'static str);

impl std::fmt::Display for FrameValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for FrameValidationError {}

impl FrameSubmit {
    pub fn validate(&self) -> Result<(), FrameValidationError> {
        let finite = |values: &[f32]| values.iter().all(|value| value.is_finite());
        let camera = self
            .camera
            .view
            .iter()
            .flatten()
            .chain(self.camera.projection.iter().flatten())
            .chain(self.camera.view_projection.iter().flatten())
            .copied()
            .chain(self.camera.position)
            .chain([self.camera.near_z, self.camera.far_z, self.camera.fov_y_deg]);
        if !camera.into_iter().all(f32::is_finite) {
            return Err(FrameValidationError("camera contains non-finite values"));
        }
        if self.camera.near_z <= 0.0
            || self.camera.far_z <= self.camera.near_z
            || !(0.0..180.0).contains(&self.camera.fov_y_deg)
        {
            return Err(FrameValidationError(
                "camera projection parameters are outside valid ranges",
            ));
        }
        if !finite(&self.clear_color) {
            return Err(FrameValidationError(
                "clear color contains non-finite values",
            ));
        }
        for light in &self.lights {
            if !finite(&light.position)
                || !finite(&light.color)
                || !finite(&light.direction)
                || !finite(&light.spot_params)
                || !finite(&light.attenuation)
                || !light.range.is_finite()
                || light.range < 0.0
            {
                return Err(FrameValidationError(
                    "light contains invalid numeric values",
                ));
            }
        }
        for mesh in self.static_meshes.iter().chain(&self.dynamic_meshes) {
            if mesh.vertices_xyz.iter().flatten().any(|v| !v.is_finite())
                || mesh.normals.iter().flatten().any(|v| !v.is_finite())
                || mesh.uvs.iter().flatten().any(|v| !v.is_finite())
                || mesh.world.iter().flatten().any(|v| !v.is_finite())
                || mesh
                    .material
                    .as_ref()
                    .is_some_and(|material| !finite(&material.base_color))
            {
                return Err(FrameValidationError(
                    "mesh contains non-finite vertex, transform, or material data",
                ));
            }
            if mesh.material.as_ref().is_some_and(|material| {
                material
                    .diffuse_vpath
                    .as_deref()
                    .is_some_and(|path| path.trim().is_empty())
                    || material
                        .bump_vpath
                        .as_deref()
                        .is_some_and(|path| path.trim().is_empty())
            }) {
                return Err(FrameValidationError(
                    "mesh material contains an empty texture path",
                ));
            }
            let vertex_count = mesh.vertices_xyz.len();
            if vertex_count < 3 {
                return Err(FrameValidationError(
                    "mesh must contain at least three vertices",
                ));
            }
            if (!mesh.normals.is_empty() && mesh.normals.len() != vertex_count)
                || (!mesh.uvs.is_empty() && mesh.uvs.len() != vertex_count)
            {
                return Err(FrameValidationError(
                    "mesh normal/UV counts must be zero or match vertex count",
                ));
            }
            let index_count = if mesh.indices.is_empty() {
                vertex_count
            } else {
                mesh.indices.len()
            };
            if index_count < 3 || index_count % 3 != 0 {
                return Err(FrameValidationError(
                    "triangle-list mesh index count must be a non-zero multiple of three",
                ));
            }
            if mesh
                .indices
                .iter()
                .any(|index| *index as usize >= vertex_count)
            {
                return Err(FrameValidationError("mesh index is outside vertex range"));
            }
        }
        for skinned in &self.skinned_meshes {
            let mesh = &skinned.mesh;
            if mesh.vertices_xyz.iter().flatten().any(|v| !v.is_finite())
                || mesh.normals.iter().flatten().any(|v| !v.is_finite())
                || mesh.uvs.iter().flatten().any(|v| !v.is_finite())
                || mesh.world.iter().flatten().any(|v| !v.is_finite())
                || mesh
                    .material
                    .as_ref()
                    .is_some_and(|material| !finite(&material.base_color))
            {
                return Err(FrameValidationError(
                    "skinned mesh contains non-finite vertex, transform, or material data",
                ));
            }
            if mesh.material.as_ref().is_some_and(|material| {
                material
                    .diffuse_vpath
                    .as_deref()
                    .is_some_and(|path| path.trim().is_empty())
                    || material
                        .bump_vpath
                        .as_deref()
                        .is_some_and(|path| path.trim().is_empty())
            }) {
                return Err(FrameValidationError(
                    "skinned mesh material contains an empty texture path",
                ));
            }
            let vertex_count = mesh.vertices_xyz.len();
            if vertex_count < 3 {
                return Err(FrameValidationError(
                    "skinned mesh must contain at least three vertices",
                ));
            }
            if (!mesh.normals.is_empty() && mesh.normals.len() != vertex_count)
                || (!mesh.uvs.is_empty() && mesh.uvs.len() != vertex_count)
            {
                return Err(FrameValidationError(
                    "skinned mesh normal/UV counts must match vertex count",
                ));
            }
            let index_count = if mesh.indices.is_empty() {
                vertex_count
            } else {
                mesh.indices.len()
            };
            if index_count < 3
                || index_count % 3 != 0
                || mesh
                    .indices
                    .iter()
                    .any(|index| *index as usize >= vertex_count)
            {
                return Err(FrameValidationError(
                    "skinned mesh has invalid triangle-list indices",
                ));
            }
            if skinned
                .bone_matrices
                .iter()
                .flatten()
                .flatten()
                .any(|v| !v.is_finite())
            {
                return Err(FrameValidationError(
                    "skinned mesh contains non-finite bone transforms",
                ));
            }
            if skinned.bone_indices.len() != skinned.mesh.vertices_xyz.len()
                || skinned.bone_weights.len() != skinned.mesh.vertices_xyz.len()
            {
                return Err(FrameValidationError(
                    "skinned mesh bone indices/weights must match vertex count",
                ));
            }
            if skinned.bone_weights.iter().any(|weights| {
                let total = weights.iter().sum::<f32>();
                weights
                    .iter()
                    .any(|weight| !weight.is_finite() || *weight < 0.0)
                    || !total.is_finite()
                    || total <= f32::EPSILON
            }) {
                return Err(FrameValidationError(
                    "skinned mesh contains invalid bone weights",
                ));
            }
            for (indices, weights) in skinned.bone_indices.iter().zip(&skinned.bone_weights) {
                if indices.iter().zip(weights).any(|(index, weight)| {
                    *weight > 0.0 && usize::from(*index) >= skinned.bone_matrices.len()
                }) {
                    return Err(FrameValidationError(
                        "skinned mesh bone index is outside its palette",
                    ));
                }
            }
        }
        for particle in &self.particles {
            if !finite(&particle.position)
                || !finite(&particle.size)
                || !particle.rotation_radians.is_finite()
                || !finite(&particle.color)
                || particle.size.iter().any(|size| *size < 0.0)
            {
                return Err(FrameValidationError(
                    "particle contains invalid numeric values",
                ));
            }
            if particle
                .texture_vpath
                .as_deref()
                .is_some_and(|path| path.trim().is_empty())
            {
                return Err(FrameValidationError(
                    "particle contains an empty texture path",
                ));
            }
        }
        for rect in &self.ui {
            if !finite(&[rect.x, rect.y, rect.w, rect.h])
                || !finite(&rect.color)
                || rect.w < 0.0
                || rect.h < 0.0
                || !(rect.x + rect.w).is_finite()
                || !(rect.y + rect.h).is_finite()
            {
                return Err(FrameValidationError(
                    "UI rectangle contains invalid numeric values",
                ));
            }
            if rect
                .uv_rect
                .iter()
                .any(|uv| !uv.is_finite() || !(0.0..=1.0).contains(uv))
                || rect.uv_rect[2] < rect.uv_rect[0]
                || rect.uv_rect[3] < rect.uv_rect[1]
            {
                return Err(FrameValidationError(
                    "UI rectangle contains invalid texture coordinates",
                ));
            }
            if rect
                .texture_vpath
                .as_deref()
                .is_some_and(|path| path.trim().is_empty())
            {
                return Err(FrameValidationError(
                    "UI rectangle contains an empty texture path",
                ));
            }
        }
        for text in &self.ui_text {
            if !finite(&[text.x, text.y, text.size_px])
                || !finite(&text.color)
                || text.size_px <= 0.0
            {
                return Err(FrameValidationError(
                    "UI text contains invalid numeric values",
                ));
            }
            if text.glyphs.iter().any(|glyph| {
                !finite(&glyph.screen_rect)
                    || !finite(&glyph.uv_rect)
                    || glyph.screen_rect[2] < 0.0
                    || glyph.screen_rect[3] < 0.0
                    || !(glyph.screen_rect[0] + glyph.screen_rect[2]).is_finite()
                    || !(glyph.screen_rect[1] + glyph.screen_rect[3]).is_finite()
                    || glyph.uv_rect.iter().any(|uv| !(0.0..=1.0).contains(uv))
                    || glyph.uv_rect[2] < glyph.uv_rect[0]
                    || glyph.uv_rect[3] < glyph.uv_rect[1]
            }) {
                return Err(FrameValidationError(
                    "UI text contains invalid glyph geometry",
                ));
            }
            if !text.glyphs.is_empty()
                && text
                    .font_vpath
                    .as_deref()
                    .is_none_or(|path| path.trim().is_empty())
            {
                return Err(FrameValidationError(
                    "UI text glyphs require a non-empty font atlas path",
                ));
            }
        }
        let mut texture_names =
            std::collections::HashSet::with_capacity(self.texture_uploads.len());
        for texture in &self.texture_uploads {
            texture
                .validate()
                .map_err(|_| FrameValidationError("texture upload payload is invalid"))?;
            let normalized_name = texture.name.to_ascii_lowercase().replace('\\', "/");
            if !texture_names.insert(normalized_name) {
                return Err(FrameValidationError(
                    "frame contains duplicate texture upload names",
                ));
            }
        }
        Ok(())
    }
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
    fn resize(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn begin_frame(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn submit(
        &mut self,
        frame: &FrameSubmit,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn present(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
}

impl<T> RendererBackendDyn for T
where
    T: RendererBackend,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    fn resize(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::resize(self, width, height).map_err(Into::into)
    }
    fn begin_frame(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::begin_frame(self).map_err(Into::into)
    }
    fn submit(
        &mut self,
        frame: &FrameSubmit,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::submit(self, frame).map_err(Into::into)
    }
    fn present(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        RendererBackend::present(self).map_err(Into::into)
    }
}

#[cfg(test)]
mod skinning_contract_tests {
    use super::*;
    #[test]
    fn cpu_skinning_applies_weighted_bone_transform_and_normalizes_weights() {
        let mut matrix = CameraFrame::identity().view;
        matrix[0][3] = 2.0;
        let packet = SkinnedMeshPacket {
            mesh: MeshPacket {
                vertices_xyz: vec![[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
                normals: vec![[0.0, 1.0, 0.0]; 3],
                indices: vec![0, 1, 2],
                ..Default::default()
            },
            bone_matrices: vec![matrix],
            bone_indices: vec![[0; 4]; 3],
            bone_weights: vec![[2.0, 0.0, 0.0, 0.0]; 3],
        };
        let result = packet.skin_cpu().unwrap();
        assert_eq!(result.vertices_xyz[0], [3.0, 0.0, 0.0]);
        assert_eq!(result.normals[0], [0.0, 1.0, 0.0]);
    }
    #[test]
    fn cpu_skinning_uses_inverse_transpose_for_non_uniform_scale() {
        let mut matrix = CameraFrame::identity().view;
        matrix[0][0] = 2.0;
        let packet = SkinnedMeshPacket {
            mesh: MeshPacket {
                vertices_xyz: vec![[0.0, 0.0, 0.0]; 3],
                normals: vec![[1.0, 1.0, 0.0]; 3],
                indices: vec![0, 1, 2],
                ..Default::default()
            },
            bone_matrices: vec![matrix],
            bone_indices: vec![[0; 4]; 3],
            bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        };
        let result = packet.skin_cpu().unwrap();
        let normal = result.normals[0];
        let expected = 1.0 / 5.0_f32.sqrt();
        assert!((normal[0] - expected).abs() < 1.0e-5);
        assert!((normal[1] - 2.0 * expected).abs() < 1.0e-5);
        assert!(normal[2].abs() < 1.0e-5);
    }

    #[test]
    fn cpu_skinning_rejects_bad_bone_indices_and_zero_weights() {
        let packet = SkinnedMeshPacket {
            mesh: MeshPacket {
                vertices_xyz: vec![[0.0; 3]],
                ..Default::default()
            },
            bone_matrices: vec![CameraFrame::identity().view],
            bone_indices: vec![[1, 0, 0, 0]],
            bone_weights: vec![[1.0, 0.0, 0.0, 0.0]],
        };
        assert!(
            packet
                .skin_cpu()
                .unwrap_err()
                .0
                .contains("triangle topology")
        );
        let valid_mesh = MeshPacket {
            vertices_xyz: vec![[0.0; 3]; 3],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let invalid_index = SkinnedMeshPacket {
            mesh: valid_mesh.clone(),
            bone_matrices: vec![CameraFrame::identity().view],
            bone_indices: vec![[1, 0, 0, 0]; 3],
            bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        };
        assert!(invalid_index.skin_cpu().unwrap_err().0.contains("outside"));
        let zero = SkinnedMeshPacket {
            mesh: valid_mesh,
            bone_matrices: vec![CameraFrame::identity().view],
            bone_indices: vec![[0; 4]; 3],
            bone_weights: vec![[0.0; 4]; 3],
        };
        assert!(zero.skin_cpu().unwrap_err().0.contains("zero total"));
    }

    #[test]
    fn cpu_skinning_rejects_malformed_optional_vertex_attributes() {
        let packet = SkinnedMeshPacket {
            mesh: MeshPacket {
                vertices_xyz: vec![[0.0; 3]; 3],
                normals: vec![[0.0, 1.0, 0.0]],
                ..Default::default()
            },
            bone_matrices: vec![CameraFrame::identity().view],
            bone_indices: vec![[0; 4]; 3],
            bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        };
        assert!(
            packet
                .skin_cpu()
                .unwrap_err()
                .0
                .contains("vertex attributes")
        );
    }

    #[test]
    fn cpu_skinning_rejects_non_finite_source_mesh_data() {
        let packet = SkinnedMeshPacket {
            mesh: MeshPacket {
                vertices_xyz: vec![[f32::NAN, 0.0, 0.0]; 3],
                ..Default::default()
            },
            bone_matrices: vec![CameraFrame::identity().view],
            bone_indices: vec![[0; 4]; 3],
            bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
        };
        assert!(
            packet
                .skin_cpu()
                .unwrap_err()
                .0
                .contains("non-finite source")
        );
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn default_material_base_color_is_neutral_white() {
        assert_eq!(MaterialDesc::default().base_color, [1.0; 4]);
    }

    use super::*;

    #[test]
    fn default_frame_has_a_valid_identity_camera() {
        assert!(FrameSubmit::default().validate().is_ok());
        assert_eq!(CameraFrame::default().view, CameraFrame::identity().view);
    }

    #[test]
    fn frame_validation_rejects_invalid_camera_projection_ranges() {
        for camera in [
            CameraFrame {
                near_z: 0.0,
                ..CameraFrame::identity()
            },
            CameraFrame {
                near_z: 10.0,
                far_z: 10.0,
                ..CameraFrame::identity()
            },
            CameraFrame {
                fov_y_deg: 180.0,
                ..CameraFrame::identity()
            },
            CameraFrame {
                fov_y_deg: -1.0,
                ..CameraFrame::identity()
            },
        ] {
            let frame = FrameSubmit {
                camera,
                ..Default::default()
            };
            assert!(
                frame
                    .validate()
                    .unwrap_err()
                    .to_string()
                    .contains("projection parameters")
            );
        }
    }

    #[test]
    fn frame_validation_rejects_invalid_ui_texture_coordinates() {
        for uv_rect in [
            [f32::NAN, 0.0, 1.0, 1.0],
            [0.0, 0.0, 1.01, 1.0],
            [0.0, 0.0, -0.1, 1.0],
            [0.8, 0.0, 0.2, 1.0],
            [0.0, 0.9, 1.0, 0.1],
        ] {
            let frame = FrameSubmit {
                ui: vec![UiDrawPacket {
                    texture_vpath: Some("textures/ui/map.dds".into()),
                    uv_rect,
                    ..Default::default()
                }],
                ..Default::default()
            };
            assert!(
                frame
                    .validate()
                    .unwrap_err()
                    .to_string()
                    .contains("texture coordinates")
            );
        }
        assert!(
            FrameSubmit {
                ui: vec![UiDrawPacket {
                    texture_vpath: Some("textures/ui/map.dds".into()),
                    uv_rect: [0.1, 0.2, 0.9, 0.8],
                    ..Default::default()
                }],
                ..Default::default()
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn frame_validation_rejects_non_finite_and_negative_packet_values() {
        let bad_camera = FrameSubmit {
            camera: CameraFrame {
                position: [f32::NAN, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(
            bad_camera
                .validate()
                .unwrap_err()
                .to_string()
                .contains("camera")
        );

        let bad_particle = FrameSubmit {
            particles: vec![ParticlePacket {
                size: [-1.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            bad_particle
                .validate()
                .unwrap_err()
                .to_string()
                .contains("particle")
        );

        let bad_ui = FrameSubmit {
            ui: vec![UiDrawPacket {
                w: f32::INFINITY,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            bad_ui
                .validate()
                .unwrap_err()
                .to_string()
                .contains("UI rectangle")
        );

        assert!(FrameSubmit::default().validate().is_ok());
    }

    #[test]
    fn frame_validation_rejects_ui_rectangles_whose_edges_overflow() {
        let rectangle = FrameSubmit {
            ui: vec![UiDrawPacket {
                x: f32::MAX,
                y: 0.0,
                w: f32::MAX,
                h: 1.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            rectangle
                .validate()
                .unwrap_err()
                .to_string()
                .contains("UI rectangle")
        );

        let glyph = FrameSubmit {
            ui_text: vec![UiTextPacket {
                size_px: 16.0,
                font_vpath: Some("textures/ui/font.dds".into()),
                glyphs: vec![UiGlyphPacket {
                    screen_rect: [0.0, f32::MAX, 1.0, f32::MAX],
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            glyph
                .validate()
                .unwrap_err()
                .to_string()
                .contains("glyph geometry")
        );
    }

    #[test]
    fn frame_validation_rejects_malformed_mesh_topology_and_attributes() {
        let short = FrameSubmit {
            static_meshes: vec![MeshPacket {
                vertices_xyz: vec![[0.0; 3]; 2],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            short
                .validate()
                .unwrap_err()
                .to_string()
                .contains("three vertices")
        );

        let mismatched = FrameSubmit {
            dynamic_meshes: vec![MeshPacket {
                vertices_xyz: vec![[0.0; 3]; 3],
                normals: vec![[0.0, 1.0, 0.0]; 2],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            mismatched
                .validate()
                .unwrap_err()
                .to_string()
                .contains("normal/UV")
        );

        let out_of_range = FrameSubmit {
            static_meshes: vec![MeshPacket {
                vertices_xyz: vec![[0.0; 3]; 3],
                indices: vec![0, 1, 3],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            out_of_range
                .validate()
                .unwrap_err()
                .to_string()
                .contains("outside vertex range")
        );
    }

    #[test]
    fn frame_validation_checks_skinned_geometry_and_material_color() {
        let bad_skinned = FrameSubmit {
            skinned_meshes: vec![SkinnedMeshPacket {
                mesh: MeshPacket {
                    vertices_xyz: vec![[f32::NAN, 0.0, 0.0]],
                    ..Default::default()
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            bad_skinned
                .validate()
                .unwrap_err()
                .to_string()
                .contains("mesh")
        );

        let bad_material = FrameSubmit {
            static_meshes: vec![MeshPacket {
                material: Some(MaterialDesc {
                    base_color: [1.0, f32::INFINITY, 1.0, 1.0],
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            bad_material
                .validate()
                .unwrap_err()
                .to_string()
                .contains("material")
        );

        let bad_skinned_material = FrameSubmit {
            skinned_meshes: vec![SkinnedMeshPacket {
                mesh: MeshPacket {
                    vertices_xyz: vec![[0.0; 3]; 3],
                    material: Some(MaterialDesc {
                        bump_vpath: Some(" ".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                bone_matrices: vec![CameraFrame::identity().view],
                bone_indices: vec![[0; 4]; 3],
                bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
            }],
            ..Default::default()
        };
        assert!(
            bad_skinned_material
                .validate()
                .unwrap_err()
                .to_string()
                .contains("skinned mesh material")
        );
    }

    #[test]
    fn frame_validation_rejects_inverted_glyph_uv_rectangles() {
        for uv_rect in [[0.8, 0.0, 0.2, 1.0], [0.0, 0.9, 1.0, 0.1]] {
            let frame = FrameSubmit {
                ui_text: vec![UiTextPacket {
                    size_px: 16.0,
                    font_vpath: Some("textures/ui/font.dds".into()),
                    glyphs: vec![UiGlyphPacket {
                        screen_rect: [0.0, 0.0, 8.0, 12.0],
                        uv_rect,
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            };
            assert!(
                frame
                    .validate()
                    .unwrap_err()
                    .to_string()
                    .contains("glyph geometry")
            );
        }
    }

    #[test]
    fn frame_validation_rejects_empty_render_resource_paths() {
        let material = FrameSubmit {
            static_meshes: vec![MeshPacket {
                vertices_xyz: vec![[0.0; 3]; 3],
                material: Some(MaterialDesc {
                    diffuse_vpath: Some("  ".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            material
                .validate()
                .unwrap_err()
                .to_string()
                .contains("material")
        );

        let particle = FrameSubmit {
            particles: vec![ParticlePacket {
                texture_vpath: Some(String::new()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            particle
                .validate()
                .unwrap_err()
                .to_string()
                .contains("particle")
        );

        let rectangle = FrameSubmit {
            ui: vec![UiDrawPacket {
                texture_vpath: Some(" ".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            rectangle
                .validate()
                .unwrap_err()
                .to_string()
                .contains("UI rectangle")
        );

        let text = FrameSubmit {
            ui_text: vec![UiTextPacket {
                size_px: 16.0,
                glyphs: vec![UiGlyphPacket {
                    screen_rect: [0.0, 0.0, 1.0, 1.0],
                    uv_rect: [0.0, 0.0, 1.0, 1.0],
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            text.validate()
                .unwrap_err()
                .to_string()
                .contains("font atlas")
        );
    }

    #[test]
    fn renderer_backend_dyn_is_object_safe() {
        fn accepts_runtime_backend(_: &mut dyn RendererBackendDyn) {}
        struct Mock;
        impl RendererBackend for Mock {
            type Error = std::io::Error;
            fn resize(&mut self, _: u32, _: u32) -> Result<(), Self::Error> {
                Ok(())
            }
            fn begin_frame(&mut self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn submit(&mut self, _: &FrameSubmit) -> Result<(), Self::Error> {
                Ok(())
            }
            fn present(&mut self) -> Result<(), Self::Error> {
                Ok(())
            }
        }
        accepts_runtime_backend(&mut Mock);
    }

    #[test]
    fn texture_upload_validation_checks_uncompressed_and_block_compressed_mips() {
        let rgba = TextureUpload {
            name: "test/rgba".into(),
            width: 4,
            height: 2,
            mip_levels: 2,
            format: TextureFormat::Rgba8,
            pixels: vec![0; 40],
            ..Default::default()
        };
        assert_eq!(rgba.validate(), Ok(()));
        let bc1 = TextureUpload {
            name: "test/bc1".into(),
            width: 5,
            height: 5,
            mip_levels: 2,
            format: TextureFormat::Bc1,
            // 2x2 BC1 blocks at 5x5, then one 2x2 block at 2x2.
            pixels: vec![0; 40],
            ..Default::default()
        };
        assert_eq!(bc1.validate(), Ok(()));
    }

    #[test]
    fn texture_upload_validation_rejects_empty_names() {
        let empty = TextureUpload {
            name: "  ".into(),
            width: 1,
            height: 1,
            mip_levels: 1,
            format: TextureFormat::R8,
            pixels: vec![0],
        };
        assert_eq!(empty.validate(), Err(TextureUploadError::EmptyName));
    }

    #[test]
    fn frame_validation_rejects_duplicate_texture_upload_names_after_normalization() {
        let texture = |name: &str| TextureUpload {
            name: name.into(),
            width: 1,
            height: 1,
            mip_levels: 1,
            format: TextureFormat::R8,
            pixels: vec![255],
        };
        let frame = FrameSubmit {
            texture_uploads: vec![
                texture("Textures\\UI\\Atlas.dds"),
                texture("textures/ui/atlas.dds"),
            ],
            ..Default::default()
        };
        assert!(
            frame
                .validate()
                .unwrap_err()
                .to_string()
                .contains("duplicate texture upload")
        );
    }

    #[test]
    fn texture_upload_validation_rejects_bad_dimensions_mips_and_lengths() {
        let zero = TextureUpload {
            name: "zero".into(),
            width: 0,
            height: 4,
            mip_levels: 1,
            ..Default::default()
        };
        assert_eq!(zero.validate(), Err(TextureUploadError::ZeroDimensions));
        let too_many = TextureUpload {
            name: "too-many-mips".into(),
            width: 2,
            height: 2,
            mip_levels: 3,
            format: TextureFormat::R8,
            pixels: vec![0; 5],
            ..Default::default()
        };
        assert!(matches!(
            too_many.validate(),
            Err(TextureUploadError::TooManyMipLevels { .. })
        ));
        let short = TextureUpload {
            name: "short-payload".into(),
            width: 2,
            height: 2,
            mip_levels: 1,
            format: TextureFormat::R8,
            pixels: vec![0; 3],
            ..Default::default()
        };
        assert_eq!(
            short.validate(),
            Err(TextureUploadError::InvalidByteLength {
                expected: 4,
                actual: 3
            })
        );
    }

    #[test]
    fn frame_validation_accepts_pre_shaped_ui_glyph_packets() {
        let frame = FrameSubmit {
            ui_text: vec![UiTextPacket {
                text: "A".into(),
                x: 4.0,
                y: 8.0,
                size_px: 16.0,
                color: [1.0; 4],
                font_vpath: Some("textures/ui/font.dds".into()),
                glyphs: vec![UiGlyphPacket {
                    screen_rect: [4.0, 8.0, 9.0, 14.0],
                    uv_rect: [0.1, 0.2, 0.3, 0.4],
                }],
            }],
            ..Default::default()
        };
        assert!(frame.validate().is_ok());
    }

    #[test]
    fn frame_validation_rejects_invalid_glyph_geometry() {
        let frame = FrameSubmit {
            ui_text: vec![UiTextPacket {
                text: "A".into(),
                size_px: 16.0,
                glyphs: vec![UiGlyphPacket {
                    screen_rect: [0.0, 0.0, 10.0, 10.0],
                    uv_rect: [0.0, 0.0, 1.1, 1.0],
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(frame.validate().unwrap_err().to_string().contains("glyph"));
    }

    #[test]
    fn frame_contract_carries_texture_uploads_and_text_ui() {
        let frame = FrameSubmit {
            texture_uploads: vec![TextureUpload {
                name: "ui/frame".into(),
                width: 4,
                height: 4,
                mip_levels: 1,
                format: TextureFormat::Rgba8,
                pixels: vec![255; 64],
            }],
            ui_text: vec![UiTextPacket {
                text: "Loading".into(),
                x: 10.0,
                y: 20.0,
                size_px: 18.0,
                color: [1.0; 4],
                font_vpath: Some("fonts/ui.fnt".into()),
                glyphs: Vec::new(),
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
                bone_indices: Vec::new(),
                bone_weights: Vec::new(),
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
        assert_eq!(
            frame.static_meshes[0].material.as_ref().unwrap().name,
            material.name
        );
        assert_eq!(frame.skinned_meshes[0].bone_matrices.len(), 1);
        assert_eq!(frame.particles[0].blend, ParticleBlendMode::Additive);
    }
}
