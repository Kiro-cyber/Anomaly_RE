//! RendererBackend adapter for the primary DirectX 12 renderer.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::geometry_abi::{MeshHandle, XRayVertex};
use crate::lighting::GpuLight;
use crate::particle::GpuParticleInstance;
use crate::renderer::Dx12Renderer;
use xray_render_api::{FrameLight, FrameSubmit, MeshPacket, ParticleBlendMode, RendererBackend};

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

fn encode_texture_upload_dds(
    upload: &xray_render_api::TextureUpload,
) -> Result<Vec<u8>, Dx12BackendError> {
    upload
        .validate()
        .map_err(|error| Dx12BackendError(error.to_string()))?;
    let (format, is_dx10) = match upload.format {
        xray_render_api::TextureFormat::Rgba8 => (28u32, true),
        xray_render_api::TextureFormat::Bgra8 => (87u32, true),
        xray_render_api::TextureFormat::R8 => (61u32, true),
        xray_render_api::TextureFormat::Bc1 => (71u32, true),
        xray_render_api::TextureFormat::Bc3 => (77u32, true),
        xray_render_api::TextureFormat::Bc5 => (83u32, true),
        xray_render_api::TextureFormat::Bc7 => (98u32, true),
    };
    let mut bytes = vec![0u8; if is_dx10 { 148 } else { 128 }];
    let put = |bytes: &mut [u8], offset: usize, value: u32| {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
    };
    put(&mut bytes, 0, crate::texture::DDS_MAGIC);
    put(&mut bytes, 4, 124);
    let compressed = matches!(
        upload.format,
        xray_render_api::TextureFormat::Bc1
            | xray_render_api::TextureFormat::Bc3
            | xray_render_api::TextureFormat::Bc5
            | xray_render_api::TextureFormat::Bc7
    );
    let size_flag = if compressed { 0x0008_0000 } else { 0x0000_0008 }; // DDSD_LINEARSIZE / DDSD_PITCH
    let mut flags = crate::texture::DDSD_CAPS
        | crate::texture::DDSD_HEIGHT
        | crate::texture::DDSD_WIDTH
        | crate::texture::DDSD_PIXELFORMAT
        | size_flag;
    if upload.mip_levels > 1 {
        flags |= crate::texture::DDSD_MIPMAPCOUNT;
    }
    put(&mut bytes, 8, flags);
    put(&mut bytes, 12, upload.height);
    put(&mut bytes, 16, upload.width);
    let top_size = match upload.format {
        xray_render_api::TextureFormat::Rgba8 | xray_render_api::TextureFormat::Bgra8 => {
            u64::from(upload.width) * 4
        }
        xray_render_api::TextureFormat::R8 => u64::from(upload.width),
        xray_render_api::TextureFormat::Bc1 => {
            u64::from(upload.width.div_ceil(4)) * u64::from(upload.height.div_ceil(4)) * 8
        }
        xray_render_api::TextureFormat::Bc3
        | xray_render_api::TextureFormat::Bc5
        | xray_render_api::TextureFormat::Bc7 => {
            u64::from(upload.width.div_ceil(4)) * u64::from(upload.height.div_ceil(4)) * 16
        }
    };
    let top_size = u32::try_from(top_size).map_err(|_| {
        Dx12BackendError("texture top mip pitch/linear size exceeds DDS limits".into())
    })?;
    put(&mut bytes, 20, top_size);
    put(&mut bytes, 28, upload.mip_levels);
    put(&mut bytes, 76, 32);
    put(&mut bytes, 80, crate::texture::DDPF_FOURCC);
    put(&mut bytes, 84, crate::texture::FOURCC_DX10);
    put(
        &mut bytes,
        108,
        if upload.mip_levels > 1 {
            0x0040_1008
        } else {
            0x1000
        },
    );
    put(&mut bytes, 128, format);
    put(&mut bytes, 132, 3); // D3D10_RESOURCE_DIMENSION_TEXTURE2D
    put(&mut bytes, 140, 1); // array size
    bytes.extend_from_slice(&upload.pixels);
    Ok(bytes)
}
fn packet_to_gpu_mesh(
    packet: &MeshPacket,
) -> Result<(Vec<XRayVertex>, Vec<u32>, [[f32; 4]; 4]), Dx12BackendError> {
    let count = packet.vertices_xyz.len();
    if count < 3 || u32::try_from(count).is_err() {
        return Err(Dx12BackendError(format!(
            "mesh '{}' has unsupported vertex count {count}",
            packet.name
        )));
    }
    if (!packet.normals.is_empty() && packet.normals.len() != count)
        || (!packet.uvs.is_empty() && packet.uvs.len() != count)
    {
        return Err(Dx12BackendError(format!(
            "mesh '{}' normal/UV counts must be zero or match its vertices",
            packet.name
        )));
    }
    if packet
        .vertices_xyz
        .iter()
        .flatten()
        .chain(packet.normals.iter().flatten())
        .chain(packet.uvs.iter().flatten())
        .any(|v| !v.is_finite())
        || packet.world.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(Dx12BackendError(format!(
            "mesh '{}' contains non-finite vertex or transform data",
            packet.name
        )));
    }
    let indices = if packet.indices.is_empty() {
        (0..count).map(|i| i as u32).collect::<Vec<_>>()
    } else {
        packet.indices.clone()
    };
    if indices.len() < 3 || indices.len() % 3 != 0 {
        return Err(Dx12BackendError(format!(
            "mesh '{}' index count must be a non-zero multiple of three",
            packet.name
        )));
    }
    if let Some(index) = indices
        .iter()
        .copied()
        .find(|index| *index as usize >= count)
    {
        return Err(Dx12BackendError(format!(
            "mesh '{}' index {index} is outside the vertex range",
            packet.name
        )));
    }
    if u32::try_from(indices.len()).is_err() {
        return Err(Dx12BackendError(format!(
            "mesh '{}' has too many indices for DX12",
            packet.name
        )));
    }
    let gpu_vertices = packet
        .vertices_xyz
        .iter()
        .enumerate()
        .map(|(i, position)| XRayVertex {
            position: *position,
            normal: packet.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
            uv: packet.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            tangent: [1.0, 0.0, 0.0],
        })
        .collect();
    let gpu_indices = indices;
    let mut world = packet.world;
    // MeshPacket's derived Default is a zero matrix; treat that sentinel as identity.
    if world.iter().flatten().all(|value| *value == 0.0) {
        world = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
    }
    Ok((gpu_vertices, gpu_indices, world))
}

fn mesh_cache_key(packet: &MeshPacket) -> (String, u64) {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    packet.name.hash(&mut hasher);
    // Delimit each attribute stream: identical flattened floats can represent
    // different vertex layouts (e.g. normals versus UVs).
    packet.vertices_xyz.len().hash(&mut hasher);
    for value in packet.vertices_xyz.iter().flatten() {
        value.to_bits().hash(&mut hasher);
    }
    packet.normals.len().hash(&mut hasher);
    for value in packet.normals.iter().flatten() {
        value.to_bits().hash(&mut hasher);
    }
    packet.uvs.len().hash(&mut hasher);
    for value in packet.uvs.iter().flatten() {
        value.to_bits().hash(&mut hasher);
    }
    packet.indices.len().hash(&mut hasher);
    packet.indices.hash(&mut hasher);
    (packet.name.clone(), hasher.finish())
}

pub struct Dx12Backend {
    pub renderer: Dx12Renderer,
    last_vsync: bool,
    mesh_cache: HashMap<(String, u64), MeshHandle>,
}

impl Dx12Backend {
    pub fn new(worker_count: usize) -> Result<Self, Dx12BackendError> {
        Ok(Self {
            renderer: Dx12Renderer::new(worker_count)?,
            last_vsync: true,
            mesh_cache: HashMap::new(),
        })
    }
    pub fn from_renderer(renderer: Dx12Renderer) -> Self {
        Self {
            renderer,
            last_vsync: true,
            mesh_cache: HashMap::new(),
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
    frame
        .validate()
        .map_err(|error| Dx12BackendError(error.to_string()))?;
    if !frame.clear_color.iter().all(|value| value.is_finite()) {
        return Err(Dx12BackendError(
            "DX12 RendererBackend clear color contains non-finite values".into(),
        ));
    }
    if !camera_constants_from_frame(&frame.camera).is_finite() {
        return Err(Dx12BackendError(
            "DX12 RendererBackend camera contains non-finite values".into(),
        ));
    }
    if frame
        .lights
        .iter()
        .map(gpu_light_from_frame)
        .any(|light| !light.is_valid())
    {
        return Err(Dx12BackendError(
            "DX12 RendererBackend received invalid light data".into(),
        ));
    }
    for packet in frame
        .static_meshes
        .iter()
        .chain(frame.dynamic_meshes.iter())
    {
        packet_to_gpu_mesh(packet)?;
    }
    for skinned in &frame.skinned_meshes {
        let mesh = skinned
            .skin_cpu()
            .map_err(|error| Dx12BackendError(error.to_string()))?;
        packet_to_gpu_mesh(&mesh)?;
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
        self.renderer.begin_frame()?;
        Ok(())
    }
    fn submit(&mut self, frame: &FrameSubmit) -> Result<(), Self::Error> {
        validate_frame(frame)?;
        self.last_vsync = frame.vsync;
        self.renderer
            .update_camera(&camera_constants_from_frame(&frame.camera))?;
        self.renderer.clear_backbuffer(frame.clear_color);
        let gpu_lights: Vec<GpuLight> = frame.lights.iter().map(gpu_light_from_frame).collect();
        self.renderer.update_lights(&gpu_lights)?;

        // Upload renderer-neutral texture payloads through the existing DDS staging path.
        for upload in &frame.texture_uploads {
            let dds = encode_texture_upload_dds(upload)?;
            self.renderer.load_texture_from_dds(&upload.name, &dds)?;
        }

        let skinned_packets = frame
            .skinned_meshes
            .iter()
            .map(|packet| {
                packet
                    .skin_cpu()
                    .map_err(|error| Dx12BackendError(error.to_string()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Static geometry is immutable and benefits from persistent caching. Dynamic
        // and CPU-skinned geometry can change every frame, so retain it only through
        // this submission instead of leaking a new cached GPU mesh for every pose.
        let packets = frame
            .static_meshes
            .iter()
            .map(|packet| (packet, true))
            .chain(frame.dynamic_meshes.iter().map(|packet| (packet, false)))
            .chain(skinned_packets.iter().map(|packet| (packet, false)));
        let mut transient_meshes = Vec::new();
        let mesh_result: Result<(), Dx12BackendError> = (|| {
            let mut transforms = Vec::new();
            let mut draws = Vec::new();
            for (packet, cache_static) in packets {
                let (vertices, indices, world) = packet_to_gpu_mesh(packet)?;
                let handle = if cache_static {
                    let key = mesh_cache_key(packet);
                    if let Some(handle) = self.mesh_cache.get(&key).copied() {
                        handle
                    } else {
                        let handle = self.renderer.create_mesh_u32(&vertices, &indices)?;
                        self.mesh_cache.insert(key, handle);
                        handle
                    }
                } else {
                    let handle = self.renderer.create_mesh_u32(&vertices, &indices)?;
                    transient_meshes.push(handle);
                    handle
                };
                let transform_index = u32::try_from(transforms.len()).map_err(|_| {
                    Dx12BackendError("too many mesh transforms in one frame".into())
                })?;
                transforms.push(world);
                let material = if let Some(material) = packet.material.as_ref() {
                    let albedo = material
                        .diffuse_vpath
                        .as_deref()
                        .map(|path| {
                            self.renderer
                                .get_texture(path)
                                .map(|texture| texture.descriptor_index)
                                .ok_or_else(|| {
                                    Dx12BackendError(format!(
                                        "material '{}' diffuse texture '{}' is not loaded",
                                        material.name, path
                                    ))
                                })
                        })
                        .transpose()?;
                    let normal = material
                        .bump_vpath
                        .as_deref()
                        .map(|path| {
                            self.renderer
                                .get_texture(path)
                                .map(|texture| texture.descriptor_index)
                                .ok_or_else(|| {
                                    Dx12BackendError(format!(
                                        "material '{}' bump texture '{}' is not loaded",
                                        material.name, path
                                    ))
                                })
                        })
                        .transpose()?;
                    Some((albedo, normal, material.base_color))
                } else {
                    None
                };
                draws.push((handle, transform_index, material));
            }
            if !transforms.is_empty() {
                self.renderer.update_transforms(&transforms)?;
                for (handle, transform_index, material) in draws {
                    if let Some((albedo, normal, base_color)) = material {
                        self.renderer.draw_textured_material_mesh_with_transform(
                            handle,
                            albedo,
                            normal,
                            None,
                            transform_index,
                            base_color,
                        )?;
                    } else {
                        self.renderer
                            .draw_mesh_with_transform(handle, transform_index)?;
                    }
                }
            }
            Ok(())
        })();
        // destroy_mesh defers resource release until the submission fence completes.
        for handle in transient_meshes {
            self.renderer.destroy_mesh(handle);
        }
        mesh_result?;

        // World-space particle billboards use the renderer's native instanced pipeline.
        let mut particles = Vec::with_capacity(frame.particles.len());
        for packet in &frame.particles {
            let texture_index = packet
                .texture_vpath
                .as_deref()
                .map(|path| {
                    self.renderer
                        .get_texture(path)
                        .map(|texture| texture.descriptor_index.0)
                        .ok_or_else(|| {
                            Dx12BackendError(format!("particle texture '{}' is not loaded", path))
                        })
                })
                .transpose()?
                .unwrap_or(u32::MAX);
            particles.push(GpuParticleInstance {
                position: packet.position,
                rotation: packet.rotation_radians,
                size: packet.size,
                color: packet.color,
                texture_index,
                blend_mode: if packet.blend == ParticleBlendMode::Additive {
                    1
                } else {
                    0
                },
                ..Default::default()
            });
        }
        if !particles.is_empty() {
            let mut start = 0;
            while start < frame.particles.len() {
                let additive = frame.particles[start].blend == ParticleBlendMode::Additive;
                let mut end = start + 1;
                while end < frame.particles.len()
                    && (frame.particles[end].blend == ParticleBlendMode::Additive) == additive
                {
                    end += 1;
                }
                self.renderer
                    .draw_particles(&particles[start..end], additive)?;
                start = end;
            }
        }

        // Generic solid UI rectangles are queued and flushed as one batch.
        for rect in &frame.ui {
            if let Some(path) = rect.texture_vpath.as_deref() {
                let texture = self.renderer.get_texture(path).ok_or_else(|| {
                    Dx12BackendError(format!(
                        "UI texture '{}' is not loaded in the DX12 texture registry",
                        path
                    ))
                })?;
                self.renderer.ui_draw_textured_rect(
                    [rect.x, rect.y, rect.w, rect.h],
                    rect.uv_rect,
                    texture.descriptor_index,
                    rect.color,
                );
            } else {
                self.renderer
                    .ui_fill_rect([rect.x, rect.y, rect.w, rect.h], rect.color);
            }
        }
        // Text packets carry shaped glyph quads and the resolved atlas VFS path;
        // the backend only resolves the GPU texture and submits the common glyph geometry.
        for text in &frame.ui_text {
            if text.glyphs.is_empty() {
                continue;
            }
            let path = text.font_vpath.as_deref().ok_or_else(|| {
                Dx12BackendError(format!(
                    "UI text '{}' has glyphs but no font atlas path",
                    text.text
                ))
            })?;
            let texture = self.renderer.get_texture(path).ok_or_else(|| {
                Dx12BackendError(format!(
                    "UI font atlas '{}' is not loaded in the DX12 texture registry",
                    path
                ))
            })?;
            let glyphs: Vec<crate::ui_canvas::GlyphQuad> = text
                .glyphs
                .iter()
                .map(|glyph| crate::ui_canvas::GlyphQuad {
                    screen_rect: glyph.screen_rect,
                    uv_rect: glyph.uv_rect,
                })
                .collect();
            self.renderer
                .ui_draw_glyph_quads(&glyphs, texture.descriptor_index, text.color);
        }
        if !frame.ui.is_empty() || frame.ui_text.iter().any(|text| !text.glyphs.is_empty()) {
            self.renderer
                .ui_flush(self.renderer.width, self.renderer.height)?;
        }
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
    fn generic_ui_text_with_shaped_glyphs_passes_dx12_frame_validation() {
        let frame = FrameSubmit {
            ui_text: vec![xray_render_api::UiTextPacket {
                text: "A".into(),
                size_px: 16.0,
                font_vpath: Some("textures/ui/font.dds".into()),
                glyphs: vec![xray_render_api::UiGlyphPacket {
                    screen_rect: [0.0, 0.0, 8.0, 12.0],
                    uv_rect: [0.0, 0.0, 0.5, 0.5],
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_frame(&frame).is_ok());
    }

    #[test]
    fn allows_solid_ui_particle_and_texture_upload_packets() {
        let solid_ui = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket {
                x: 2.0,
                y: 3.0,
                w: 40.0,
                h: 12.0,
                color: [1.0; 4],
                texture_vpath: None,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_frame(&solid_ui).is_ok());

        let particles = FrameSubmit {
            particles: vec![xray_render_api::ParticlePacket::default()],
            ..Default::default()
        };
        assert!(validate_frame(&particles).is_ok());

        let textured_ui = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket {
                texture_vpath: Some("textures\\ui\\panel".into()),
                ..Default::default()
            }],
            texture_uploads: vec![xray_render_api::TextureUpload {
                name: "textures\\ui\\panel".into(),
                width: 1,
                height: 1,
                mip_levels: 1,
                pixels: vec![255, 255, 255, 255],
                format: xray_render_api::TextureFormat::Rgba8,
            }],
            ..Default::default()
        };
        assert!(validate_frame(&textured_ui).is_ok());
        let dds = encode_texture_upload_dds(&textured_ui.texture_uploads[0]).unwrap();
        assert_eq!(crate::texture::parse_dds(&dds).unwrap().width, 1);
        assert_eq!(
            u32::from_le_bytes(dds[8..12].try_into().unwrap()) & 0x8,
            0x8
        );
        assert_eq!(u32::from_le_bytes(dds[20..24].try_into().unwrap()), 4);

        let bc1 = xray_render_api::TextureUpload {
            name: "textures/bc1-test".into(),
            width: 5,
            height: 7,
            mip_levels: 1,
            format: xray_render_api::TextureFormat::Bc1,
            pixels: vec![0; 32],
            ..Default::default()
        };
        let compressed_dds = encode_texture_upload_dds(&bc1).unwrap();
        let flags = u32::from_le_bytes(compressed_dds[8..12].try_into().unwrap());
        assert_eq!(flags & 0x80000, 0x80000);
        assert_eq!(
            u32::from_le_bytes(compressed_dds[20..24].try_into().unwrap()),
            32
        );
    }

    #[test]
    fn rejects_invalid_ui_packet_numbers_before_feature_dispatch() {
        let frame = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket {
                h: f32::INFINITY,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            validate_frame(&frame)
                .unwrap_err()
                .to_string()
                .contains("UI rectangle")
        );
    }

    #[test]
    fn rejects_non_finite_skinned_mesh_material_color() {
        let frame = FrameSubmit {
            skinned_meshes: vec![xray_render_api::SkinnedMeshPacket {
                mesh: MeshPacket {
                    material: Some(xray_render_api::MaterialDesc {
                        base_color: [1.0, f32::NAN, 1.0, 1.0],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            validate_frame(&frame)
                .unwrap_err()
                .to_string()
                .contains("material")
        );
    }

    #[test]
    fn rejects_non_finite_clear_color() {
        let frame = FrameSubmit {
            clear_color: [0.0, f32::NAN, 0.0, 1.0],
            ..Default::default()
        };
        assert!(
            validate_frame(&frame)
                .unwrap_err()
                .to_string()
                .contains("clear color")
        );
    }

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
    fn mesh_cache_key_ignores_per_instance_world_transform() {
        let mut first = MeshPacket {
            name: "shared-static".into(),
            vertices_xyz: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let mut second = first.clone();
        second.world[3][0] = 128.0;
        assert_eq!(mesh_cache_key(&first), mesh_cache_key(&second));
        first.uvs.push([0.0, 0.0]);
        assert_ne!(mesh_cache_key(&first), mesh_cache_key(&second));
    }

    #[test]
    fn mesh_cache_key_distinguishes_normal_and_uv_attribute_streams() {
        let vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let with_normals = MeshPacket {
            name: "same".into(),
            vertices_xyz: vertices.clone(),
            normals: vec![[0.0, 1.0, 0.0]; 3],
            ..Default::default()
        };
        let with_uvs = MeshPacket {
            name: "same".into(),
            vertices_xyz: vertices,
            uvs: vec![[0.0, 1.0]; 3],
            ..Default::default()
        };

        assert_ne!(mesh_cache_key(&with_normals), mesh_cache_key(&with_uvs));
    }

    #[test]
    fn converts_renderer_neutral_mesh_to_dx12_wire_format() {
        let packet = MeshPacket {
            name: "triangle".into(),
            vertices_xyz: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let (vertices, indices, world) = packet_to_gpu_mesh(&packet).unwrap();
        assert_eq!(vertices.len(), 3);
        assert_eq!(indices, vec![0, 1, 2]);
        assert_eq!(vertices[0].normal, [0.0, 1.0, 0.0]);
        assert_eq!(world[0][0], 1.0);
        assert_eq!(world[3][3], 1.0);
    }
    #[test]
    fn supports_large_meshes_with_32_bit_indices() {
        let mut vertices = vec![[0.0; 3]; u16::MAX as usize + 2];
        vertices[0] = [0.0, 0.0, 0.0];
        vertices[1] = [1.0, 0.0, 0.0];
        let last_vertex = vertices.len() - 1;
        vertices[last_vertex] = [0.0, 1.0, 0.0];
        let last = last_vertex as u32;
        let packet = MeshPacket {
            vertices_xyz: vertices,
            indices: vec![0, 1, last],
            ..Default::default()
        };
        let (gpu_vertices, gpu_indices, _) = packet_to_gpu_mesh(&packet).unwrap();
        assert_eq!(gpu_vertices.len(), u16::MAX as usize + 2);
        assert_eq!(gpu_indices, vec![0, 1, last]);
    }

    #[test]
    fn rejects_invalid_mesh_indices_and_materials() {
        let invalid = MeshPacket {
            vertices_xyz: vec![[0.0; 3]; 3],
            indices: vec![0, 1, 3],
            ..Default::default()
        };
        assert!(
            packet_to_gpu_mesh(&invalid)
                .unwrap_err()
                .to_string()
                .contains("index")
        );
        let material = MeshPacket {
            vertices_xyz: vec![[0.0; 3]; 3],
            indices: vec![0, 1, 2],
            material: Some(Default::default()),
            ..Default::default()
        };
        assert!(packet_to_gpu_mesh(&material).is_ok());
    }
    #[test]
    fn rejects_non_finite_camera_and_light_values() {
        let camera = FrameSubmit {
            camera: xray_render_api::CameraFrame {
                position: [f32::NAN, 0.0, 0.0],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(
            validate_frame(&camera)
                .unwrap_err()
                .to_string()
                .contains("camera")
        );
        let light = FrameSubmit {
            lights: vec![FrameLight {
                range: f32::NAN,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(
            validate_frame(&light)
                .unwrap_err()
                .to_string()
                .contains("light")
        );
    }
    #[test]
    fn accepts_supported_ui_skinning_particles_and_texture_uploads() {
        let ui = FrameSubmit {
            ui: vec![xray_render_api::UiDrawPacket {
                w: 12.0,
                h: 8.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_frame(&ui).is_ok());

        let skin = FrameSubmit {
            skinned_meshes: vec![xray_render_api::SkinnedMeshPacket {
                mesh: MeshPacket {
                    vertices_xyz: vec![[0.0, 0.0, 0.0]; 3],
                    indices: vec![0, 1, 2],
                    ..Default::default()
                },
                bone_matrices: vec![[
                    [1.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 0.0],
                    [0.0, 0.0, 1.0, 0.0],
                    [0.0, 0.0, 0.0, 1.0],
                ]],
                bone_indices: vec![[0; 4]; 3],
                bone_weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
            }],
            ..Default::default()
        };
        assert!(validate_frame(&skin).is_ok());

        let particle = FrameSubmit {
            particles: vec![Default::default()],
            ..Default::default()
        };
        assert!(validate_frame(&particle).is_ok());

        let texture = FrameSubmit {
            texture_uploads: vec![xray_render_api::TextureUpload {
                name: "test/rgba".into(),
                width: 1,
                height: 1,
                mip_levels: 1,
                pixels: vec![0; 4],
                format: xray_render_api::TextureFormat::Rgba8,
            }],
            ..Default::default()
        };
        assert!(validate_frame(&texture).is_ok());
    }
    #[test]
    fn light_roundtrip_preserves_fields() {
        let f = FrameLight::point([1.0, 2.0, 3.0], 7.5, [1.0, 0.7, 0.3, 2.0]);
        let back = frame_light_from_gpu(&gpu_light_from_frame(&f));
        assert_eq!(back.position, f.position);
        assert_eq!(back.range, f.range);
        assert_eq!(back.color, f.color);
    }
}
