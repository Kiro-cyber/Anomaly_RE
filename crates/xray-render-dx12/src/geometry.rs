//! Phase 4 indexed geometry. Upload resources are immutable and retained until
//! the submission fence completes, including meshes destroyed during recording.

use std::mem::ManuallyDrop;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Error, HRESULT, Result as WinResult, s};

use crate::geometry_abi::{
    CameraConstants, MeshHandle, MeshRegistry, float_components_are_finite, indices_in_bounds,
    matrices_are_finite,
};
use crate::shaders::{ShaderCompileRequest, ShaderCompiler, ShaderTarget};

fn failure() -> Error {
    Error::from_hresult(HRESULT(0x80004005u32 as i32))
}

fn valid_render_extent(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && width <= i32::MAX as u32 && height <= i32::MAX as u32
}

fn valid_render_viewport(viewport: [u32; 4]) -> bool {
    let [x, y, width, height] = viewport;
    valid_render_extent(width, height)
        && x.checked_add(width)
            .is_some_and(|right| right <= i32::MAX as u32)
        && y.checked_add(height)
            .is_some_and(|bottom| bottom <= i32::MAX as u32)
}

fn valid_upload_sizes(vertex_size: usize, index_size: usize, stride: u32) -> bool {
    stride != 0
        && vertex_size <= u32::MAX as usize
        && index_size <= u32::MAX as usize
        && vertex_size.is_multiple_of(stride as usize)
}

fn valid_static_mesh_ranges(
    vertex_count: usize,
    indices: &[u16],
    ranges: &[StaticMeshRange],
) -> bool {
    ranges.iter().all(|range| {
        !range.vertices.is_empty()
            && range.vertices.start <= range.vertices.end
            && range.vertices.end <= vertex_count
            && !range.indices.is_empty()
            && range.indices.len().is_multiple_of(3)
            && range.indices.start <= range.indices.end
            && range.indices.end <= indices.len()
            && indices[range.indices.clone()]
                .iter()
                .all(|&index| usize::from(index) < range.vertices.len())
    })
}

fn valid_mesh_upload(
    vertex_size: usize,
    index_size: usize,
    count: u32,
    format: u32,
    stride: u32,
) -> bool {
    let index_stride = match format {
        crate::geometry_abi::INDEX_FORMAT_U16 => std::mem::size_of::<u16>(),
        crate::geometry_abi::INDEX_FORMAT_U32 => std::mem::size_of::<u32>(),
        _ => return false,
    };
    valid_upload_sizes(vertex_size, index_size, stride)
        && vertex_size != 0
        && index_size != 0
        && vertex_size % stride as usize == 0
        && count != 0
        && count.is_multiple_of(3)
        && index_size % index_stride == 0
        && count as usize <= index_size / index_stride
}

fn valid_mesh_upload_data(
    vertices: &[u8],
    indices: &[u8],
    count: u32,
    format: u32,
    stride: u32,
) -> bool {
    valid_mesh_upload(vertices.len(), indices.len(), count, format, stride)
        && float_components_are_finite(vertices)
        && indices_in_bounds(indices, format, (vertices.len() / stride as usize) as u32)
}

#[cfg(test)]
mod upload_validation_tests {
    #[test]
    fn draw_constants_include_neutral_material_color() {
        assert_eq!(std::mem::size_of::<PushDrawConstants>(), 48);
        assert_eq!(PushDrawConstants::default().base_color, [1.0; 4]);
    }

    use super::*;
    use crate::geometry_abi::{INDEX_FORMAT_U16, INDEX_FORMAT_U32};

    #[test]
    fn triangle_list_uploads_reject_incomplete_primitives() {
        let vertices = vec![0u8; 4 * 44];
        let indices = [0u16, 1, 2, 3];
        let index_bytes = unsafe {
            std::slice::from_raw_parts(
                indices.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&indices),
            )
        };
        assert!(valid_mesh_upload_data(
            &vertices,
            index_bytes,
            3,
            INDEX_FORMAT_U16,
            44
        ));
        assert!(!valid_mesh_upload_data(
            &vertices,
            index_bytes,
            4,
            INDEX_FORMAT_U16,
            44
        ));

        let valid = StaticMeshRange {
            vertices: 0..3,
            indices: 0..3,
        };
        let incomplete = StaticMeshRange {
            vertices: 0..4,
            indices: 0..4,
        };
        assert!(valid_static_mesh_ranges(4, &indices, &[valid]));
        assert!(!valid_static_mesh_ranges(4, &indices, &[incomplete]));
    }

    #[test]
    fn typed_hud_vertices_and_indices_are_validated_by_their_actual_stride() {
        let vertices = vec![0u8; 3 * std::mem::size_of::<crate::geometry_abi::HudVertex>()];
        let indices = [0u16, 1, 2];
        let index_bytes = unsafe {
            std::slice::from_raw_parts(
                indices.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&indices),
            )
        };
        assert_eq!(vertices.len(), 3 * 56);
        assert!(valid_mesh_upload_data(
            &vertices,
            index_bytes,
            3,
            INDEX_FORMAT_U16,
            56
        ));

        let out_of_range = [0u16, 1, 3];
        let out_of_range_bytes = unsafe {
            std::slice::from_raw_parts(
                out_of_range.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&out_of_range),
            )
        };
        assert!(!valid_mesh_upload_data(
            &vertices,
            out_of_range_bytes,
            3,
            INDEX_FORMAT_U16,
            56
        ));
    }

    #[test]
    fn typed_mesh_validation_accepts_u32_indices_and_rejects_non_finite_vertices() {
        let vertices = vec![0u8; 3 * 44];
        let indices = [0u32, 1, 2];
        let index_bytes = unsafe {
            std::slice::from_raw_parts(
                indices.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&indices),
            )
        };
        assert!(valid_mesh_upload_data(
            &vertices,
            index_bytes,
            3,
            INDEX_FORMAT_U32,
            44
        ));

        let mut invalid_vertices = vertices;
        invalid_vertices[12..16].copy_from_slice(&f32::NAN.to_ne_bytes());
        assert!(!valid_mesh_upload_data(
            &invalid_vertices,
            index_bytes,
            3,
            INDEX_FORMAT_U32,
            44
        ));
    }
}

pub(crate) struct UploadBuffer(pub(crate) ID3D12Resource);

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushDrawConstants {
    pub albedo_index: u32,
    pub normal_index: u32,
    pub material_index: u32,
    pub transform_index: u32,
    pub custom_param0: u32,
    pub custom_param1: u32,
    pub custom_param2: u32,
    pub custom_param3: u32,
    pub base_color: [f32; 4],
}

impl Default for PushDrawConstants {
    fn default() -> Self {
        Self {
            albedo_index: u32::MAX,
            normal_index: u32::MAX,
            material_index: u32::MAX,
            transform_index: u32::MAX,
            custom_param0: u32::MAX,
            custom_param1: u32::MAX,
            custom_param2: u32::MAX,
            custom_param3: u32::MAX,
            base_color: [1.0; 4],
        }
    }
}

impl UploadBuffer {
    pub(crate) fn new(device: &ID3D12Device, bytes: &[u8]) -> WinResult<Self> {
        if bytes.is_empty() || bytes.len() > u32::MAX as usize {
            return Err(failure());
        }
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_UPLOAD,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes.len() as u64,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        unsafe {
            let mut resource: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_GENERIC_READ,
                None,
                &mut resource,
            )?;
            let resource = resource.ok_or_else(failure)?;
            let mut mapped = std::ptr::null_mut();
            resource.Map(
                0,
                Some(&D3D12_RANGE { Begin: 0, End: 0 }),
                Some(&mut mapped),
            )?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast::<u8>(), bytes.len());
            resource.Unmap(
                0,
                Some(&D3D12_RANGE {
                    Begin: 0,
                    End: bytes.len(),
                }),
            );
            Ok(Self(resource))
        }
    }
}

struct Mesh {
    vertices: ID3D12Resource,
    indices: ID3D12Resource,
    vertex_view: D3D12_VERTEX_BUFFER_VIEW,
    index_view: D3D12_INDEX_BUFFER_VIEW,
    index_count: u32,
}

/// Element ranges in a packed static geometry page. Indices are local to each vertex range.
pub struct StaticMeshRange {
    pub vertices: std::ops::Range<usize>,
    pub indices: std::ops::Range<usize>,
}

fn create_static_buffer(
    device: &ID3D12Device,
    bytes: &[u8],
) -> WinResult<(ID3D12Resource, UploadBuffer)> {
    let staging = UploadBuffer::new(device, bytes)?;
    let heap = D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_DEFAULT,
        CreationNodeMask: 1,
        VisibleNodeMask: 1,
        ..Default::default()
    };
    let mut resource: Option<ID3D12Resource> = None;
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_NONE,
            &staging.0.GetDesc(),
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut resource,
        )?;
    }
    Ok((resource.ok_or_else(failure)?, staging))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HudBlend {
    #[default]
    Opaque,
    Alpha,
    Additive,
}

struct GeometryPipeline {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    depth_pso: ID3D12PipelineState,
    equal_depth_pso: ID3D12PipelineState,
    hud_alpha_pso: ID3D12PipelineState,
    hud_additive_pso: ID3D12PipelineState,
    srv_heap: ID3D12DescriptorHeap,
}

impl GeometryPipeline {
    /// The legacy deferred signature remains separate from this Phase 4 ABI.
    fn new(device: &ID3D12Device) -> WinResult<Self> {
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            NumDescriptors: u32::MAX,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        };
        let mut camera = D3D12_ROOT_PARAMETER::default();
        camera.ParameterType = D3D12_ROOT_PARAMETER_TYPE_CBV;
        camera.ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
        camera.Anonymous.Descriptor = D3D12_ROOT_DESCRIPTOR {
            ShaderRegister: 0,
            RegisterSpace: 0,
        };
        let mut textures = D3D12_ROOT_PARAMETER::default();
        textures.ParameterType = D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE;
        textures.ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        textures.Anonymous.DescriptorTable = D3D12_ROOT_DESCRIPTOR_TABLE {
            NumDescriptorRanges: 1,
            pDescriptorRanges: &range,
        };
        let mut push = D3D12_ROOT_PARAMETER::default();
        push.ParameterType = D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS;
        push.ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
        push.Anonymous.Constants = D3D12_ROOT_CONSTANTS {
            ShaderRegister: 1,
            RegisterSpace: 0,
            Num32BitValues: 12,
        };
        let mut transforms = D3D12_ROOT_PARAMETER::default();
        transforms.ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV;
        transforms.ShaderVisibility = D3D12_SHADER_VISIBILITY_ALL;
        transforms.Anonymous.Descriptor = D3D12_ROOT_DESCRIPTOR {
            ShaderRegister: 0,
            RegisterSpace: 1,
        };
        let mut lights = D3D12_ROOT_PARAMETER::default();
        lights.ParameterType = D3D12_ROOT_PARAMETER_TYPE_SRV;
        lights.ShaderVisibility = D3D12_SHADER_VISIBILITY_PIXEL;
        lights.Anonymous.Descriptor = D3D12_ROOT_DESCRIPTOR {
            ShaderRegister: 1,
            RegisterSpace: 1,
        };
        let parameters = [camera, textures, push, transforms, lights];
        // The contract permits clamp/wrap; choose linear wrap on all axes.
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D12_COMPARISON_FUNC_ALWAYS,
            MaxLOD: f32::MAX,
            ShaderRegister: 0,
            RegisterSpace: 0,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            ..Default::default()
        };
        let root_desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
        };
        let root: ID3D12RootSignature = unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(
                &root_desc,
                D3D_ROOT_SIGNATURE_VERSION_1_0,
                &mut blob,
                None,
            )?;
            let blob = blob.ok_or_else(failure)?;
            device.CreateRootSignature(
                0,
                std::slice::from_raw_parts(
                    blob.GetBufferPointer().cast::<u8>(),
                    blob.GetBufferSize(),
                ),
            )?
        };
        let source = include_str!("../shaders/geometry.hlsl");
        let compiler = match ShaderCompiler::new() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[GeometryPipeline] ShaderCompiler::new failed: {:?}", e);
                return Err(failure());
            }
        };
        let vs = match compiler.compile(&ShaderCompileRequest::new(
            source,
            "vs_main",
            ShaderTarget::Vertex6_0,
        )) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[GeometryPipeline] vs compile failed: {:?}", e);
                return Err(failure());
            }
        };
        let ps = match compiler.compile(&ShaderCompileRequest::new(
            source,
            "ps_main",
            ShaderTarget::Pixel6_0,
        )) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[GeometryPipeline] ps compile failed: {:?}", e);
                return Err(failure());
            }
        };
        let vs_depth = match compiler.compile(&ShaderCompileRequest::new(
            source,
            "vs_depth_main",
            ShaderTarget::Vertex6_0,
        )) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[GeometryPipeline] vs_depth compile failed: {:?}", e);
                return Err(failure());
            }
        };
        let alpha_vs = compiler
            .compile(&ShaderCompileRequest::new(
                source,
                "vs_hud_model_lq",
                ShaderTarget::Vertex6_0,
            ))
            .map_err(|error| {
                eprintln!("[GeometryPipeline] HUD model vertex shader compile failed: {error:?}");
                failure()
            })?;
        let alpha_ps = compiler
            .compile(&ShaderCompileRequest::new(
                source,
                "ps_hud_model_lq",
                ShaderTarget::Pixel6_0,
            ))
            .map_err(|error| {
                eprintln!("[GeometryPipeline] HUD model pixel shader compile failed: {error:?}");
                failure()
            })?;
        let layout = [
            (s!("POSITION"), DXGI_FORMAT_R32G32B32_FLOAT, 0),
            (s!("NORMAL"), DXGI_FORMAT_R32G32B32_FLOAT, 12),
            (s!("TEXCOORD"), DXGI_FORMAT_R32G32_FLOAT, 24),
            (s!("TANGENT"), DXGI_FORMAT_R32G32B32_FLOAT, 32),
        ]
        .map(|(semantic, format, offset)| D3D12_INPUT_ELEMENT_DESC {
            SemanticName: semantic,
            Format: format,
            AlignedByteOffset: offset,
            InputSlotClass: D3D12_INPUT_CLASSIFICATION_PER_VERTEX_DATA,
            ..Default::default()
        });
        let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC::default();
        desc.pRootSignature = ManuallyDrop::new(Some(root.clone()));
        desc.VS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: vs.as_ptr().cast(),
            BytecodeLength: vs.len(),
        };
        desc.PS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: ps.as_ptr().cast(),
            BytecodeLength: ps.len(),
        };
        desc.InputLayout = D3D12_INPUT_LAYOUT_DESC {
            pInputElementDescs: layout.as_ptr(),
            NumElements: 4,
        };
        desc.RasterizerState = D3D12_RASTERIZER_DESC {
            FillMode: D3D12_FILL_MODE_SOLID,
            CullMode: D3D12_CULL_MODE_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_ZERO,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_ZERO,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        desc.DepthStencilState = D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
            DepthFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
            StencilEnable: false.into(),
            ..Default::default()
        };
        desc.DSVFormat = DXGI_FORMAT_D32_FLOAT;
        desc.SampleMask = u32::MAX;
        desc.PrimitiveTopologyType = D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE;
        desc.NumRenderTargets = 1;
        desc.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        desc.SampleDesc = DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        };
        // Prepare Depth-only prepass / shadow mapping pipeline state (null pixel shader)
        let mut depth_desc = desc.clone();
        depth_desc.pRootSignature = ManuallyDrop::new(Some(root.clone()));
        depth_desc.VS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: vs_depth.as_ptr().cast(),
            BytecodeLength: vs_depth.len(),
        };
        depth_desc.PS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: std::ptr::null(),
            BytecodeLength: 0,
        };
        depth_desc.NumRenderTargets = 0;
        depth_desc.RTVFormats[0] = DXGI_FORMAT_UNKNOWN;
        depth_desc.DepthStencilState = D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
            DepthFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
            StencilEnable: false.into(),
            ..Default::default()
        };

        // Prepare Equal depth-test pipeline for early-Z prepass color shading
        let mut equal_desc = desc.clone();
        equal_desc.pRootSignature = ManuallyDrop::new(Some(root.clone()));
        equal_desc.DepthStencilState = D3D12_DEPTH_STENCIL_DESC {
            DepthEnable: true.into(),
            DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
            DepthFunc: D3D12_COMPARISON_FUNC_EQUAL,
            StencilEnable: false.into(),
            ..Default::default()
        };

        let pso = unsafe { device.CreateGraphicsPipelineState(&desc) };
        // Monolith's model_def_lq and Lua reticle passes use the default CCW
        // cull state. Keep the opaque legacy pipeline's existing raster state.
        desc.RasterizerState.CullMode = D3D12_CULL_MODE_BACK;
        desc.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ZERO;
        let blend = &mut desc.BlendState.RenderTarget[0];
        blend.BlendEnable = true.into();
        blend.SrcBlend = D3D12_BLEND_SRC_ALPHA;
        blend.DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
        let (vs_main, ps_main) = (desc.VS, desc.PS);
        desc.VS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: alpha_vs.as_ptr().cast(),
            BytecodeLength: alpha_vs.len(),
        };
        desc.PS = D3D12_SHADER_BYTECODE {
            pShaderBytecode: alpha_ps.as_ptr().cast(),
            BytecodeLength: alpha_ps.len(),
        };
        let hud_alpha_pso = unsafe { device.CreateGraphicsPipelineState(&desc) };
        desc.VS = vs_main;
        desc.PS = ps_main;
        desc.BlendState.RenderTarget[0].DestBlend = D3D12_BLEND_ONE;
        let hud_additive_pso = unsafe { device.CreateGraphicsPipelineState(&desc) };
        unsafe {
            ManuallyDrop::drop(&mut desc.pRootSignature);
        }
        let pso = match pso {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "[GeometryPipeline] CreateGraphicsPipelineState (main) failed: {:?}",
                    e
                );
                return Err(e);
            }
        };

        let depth_pso = unsafe { device.CreateGraphicsPipelineState(&depth_desc) };
        unsafe {
            ManuallyDrop::drop(&mut depth_desc.pRootSignature);
        }
        let depth_pso = match depth_pso {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "[GeometryPipeline] CreateGraphicsPipelineState (depth) failed: {:?}",
                    e
                );
                return Err(e);
            }
        };

        let equal_depth_pso = unsafe { device.CreateGraphicsPipelineState(&equal_desc) };
        unsafe {
            ManuallyDrop::drop(&mut equal_desc.pRootSignature);
        }
        let equal_depth_pso = match equal_depth_pso {
            Ok(p) => p,
            Err(e) => {
                eprintln!(
                    "[GeometryPipeline] CreateGraphicsPipelineState (equal_depth) failed: {:?}",
                    e
                );
                return Err(e);
            }
        };

        let srv_heap: ID3D12DescriptorHeap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 16,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?
        };
        // Valid null SRVs until a future texture-upload API supplies real textures.
        let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MipLevels: 1,
                    ..Default::default()
                },
            },
        };
        unsafe {
            let start = srv_heap.GetCPUDescriptorHandleForHeapStart();
            let step = device
                .GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
                as usize;
            for i in 0..16 {
                device.CreateShaderResourceView(
                    None::<&ID3D12Resource>,
                    Some(&srv),
                    D3D12_CPU_DESCRIPTOR_HANDLE {
                        ptr: start.ptr + i * step,
                    },
                );
            }
        }
        Ok(Self {
            root,
            pso,
            depth_pso,
            equal_depth_pso,
            hud_alpha_pso: hud_alpha_pso?,
            hud_additive_pso: hud_additive_pso?,
            srv_heap,
        })
    }
}

#[derive(Default)]
pub(crate) struct GeometryState {
    meshes: MeshRegistry<Mesh>,
    camera: Option<UploadBuffer>,
    transforms: Option<UploadBuffer>,
    default_transform: Option<UploadBuffer>,
    lights: Option<UploadBuffer>,
    default_lights: Option<UploadBuffer>,
    pipeline: Option<GeometryPipeline>,
    recording_resources: Vec<ID3D12Resource>,
    submitted_resources: Vec<(u64, Vec<ID3D12Resource>)>,
}

impl GeometryState {
    pub fn create_mesh(
        &mut self,
        device: &ID3D12Device,
        vertices: &[u8],
        indices: &[u8],
        count: u32,
        format: u32,
        stride: u32,
    ) -> WinResult<MeshHandle> {
        if !valid_mesh_upload_data(vertices, indices, count, format, stride) {
            return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
        }
        let vertices_buffer = UploadBuffer::new(device, vertices)?;
        let indices_buffer = UploadBuffer::new(device, indices)?;
        let mesh = Mesh {
            vertex_view: D3D12_VERTEX_BUFFER_VIEW {
                BufferLocation: unsafe { vertices_buffer.0.GetGPUVirtualAddress() },
                SizeInBytes: vertices.len() as u32,
                StrideInBytes: stride,
            },
            index_view: D3D12_INDEX_BUFFER_VIEW {
                BufferLocation: unsafe { indices_buffer.0.GetGPUVirtualAddress() },
                SizeInBytes: indices.len() as u32,
                Format: DXGI_FORMAT(format as i32),
            },
            vertices: vertices_buffer.0,
            indices: indices_buffer.0,
            index_count: count,
        };
        self.meshes.insert(mesh).ok_or_else(failure)
    }

    pub(crate) fn create_static_mesh_page(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        vertices: &[u8],
        stride: u32,
        indices: &[u16],
        ranges: &[StaticMeshRange],
    ) -> WinResult<Vec<MeshHandle>> {
        let vertex_size = vertices.len();
        let index_size = std::mem::size_of_val(indices);
        if !valid_upload_sizes(vertex_size, index_size, stride) {
            return Err(failure());
        }
        let vertex_count = vertex_size / stride as usize;
        if !valid_static_mesh_ranges(vertex_count, indices, ranges) {
            return Err(failure());
        }
        if ranges.is_empty() {
            return Ok(Vec::new());
        }
        let index_bytes =
            unsafe { std::slice::from_raw_parts(indices.as_ptr().cast::<u8>(), index_size) };
        let (vertex_buffer, vertex_staging) = create_static_buffer(device, vertices)?;
        let (index_buffer, index_staging) = create_static_buffer(device, index_bytes)?;
        for (buffer, staging, size, state) in [
            (
                &vertex_buffer,
                vertex_staging,
                vertex_size,
                D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
            ),
            (
                &index_buffer,
                index_staging,
                index_size,
                D3D12_RESOURCE_STATE_INDEX_BUFFER,
            ),
        ] {
            unsafe {
                cmd.CopyBufferRegion(buffer, 0, &staging.0, 0, size as u64);
                cmd.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                    Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 {
                        Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                            pResource: std::mem::transmute_copy(buffer),
                            Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                            StateBefore: D3D12_RESOURCE_STATE_COPY_DEST,
                            StateAfter: state,
                        }),
                    },
                }]);
            }
            self.recording_resources.extend([buffer.clone(), staging.0]);
        }

        let vertex_address = unsafe { vertex_buffer.GetGPUVirtualAddress() };
        let index_address = unsafe { index_buffer.GetGPUVirtualAddress() };
        ranges
            .iter()
            .map(|range| {
                self.meshes
                    .insert(Mesh {
                        vertices: vertex_buffer.clone(),
                        indices: index_buffer.clone(),
                        vertex_view: D3D12_VERTEX_BUFFER_VIEW {
                            BufferLocation: vertex_address
                                + range.vertices.start as u64 * u64::from(stride),
                            SizeInBytes: range.vertices.len() as u32 * stride,
                            StrideInBytes: stride,
                        },
                        index_view: D3D12_INDEX_BUFFER_VIEW {
                            BufferLocation: index_address + range.indices.start as u64 * 2,
                            SizeInBytes: range.indices.len() as u32 * 2,
                            Format: DXGI_FORMAT_R16_UINT,
                        },
                        index_count: range.indices.len() as u32,
                    })
                    .ok_or_else(failure)
            })
            .collect()
    }

    pub fn destroy_mesh(&mut self, handle: MeshHandle) -> bool {
        self.meshes.remove(handle).is_some()
    }

    pub fn has_mesh(&self, handle: MeshHandle) -> bool {
        self.meshes.get(handle).is_some()
    }

    pub fn has_camera(&self) -> bool {
        self.camera.is_some()
    }

    pub fn camera_gpu_va(&self) -> Option<u64> {
        self.camera
            .as_ref()
            .map(|c| unsafe { c.0.GetGPUVirtualAddress() })
    }

    pub fn track_resource(&mut self, res: ID3D12Resource) {
        self.recording_resources.push(res);
    }

    pub(crate) fn upload_csm_uniforms(
        &mut self,
        device: &ID3D12Device,
        uniforms: &xray_formats::sun::GpuCsmSplitUniforms,
    ) -> WinResult<u64> {
        let bytes = unsafe {
            std::slice::from_raw_parts(
                std::ptr::from_ref(uniforms).cast::<u8>(),
                std::mem::size_of_val(uniforms),
            )
        };
        let buffer = UploadBuffer::new(device, bytes)?;
        let address = unsafe { buffer.0.GetGPUVirtualAddress() };
        self.track_resource(buffer.0);
        Ok(address)
    }

    pub(crate) fn upload_lighting_uniforms(
        &mut self,
        device: &ID3D12Device,
        uniforms: &crate::deferred::GpuLightParams,
    ) -> WinResult<u64> {
        let bytes = unsafe {
            std::slice::from_raw_parts(
                std::ptr::from_ref(uniforms).cast::<u8>(),
                std::mem::size_of_val(uniforms),
            )
        };
        let buffer = UploadBuffer::new(device, bytes)?;
        let address = unsafe { buffer.0.GetGPUVirtualAddress() };
        self.track_resource(buffer.0);
        Ok(address)
    }

    pub fn update_camera(
        &mut self,
        device: &ID3D12Device,
        constants: &CameraConstants,
    ) -> WinResult<()> {
        if !constants.is_finite() {
            return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (constants as *const CameraConstants).cast::<u8>(),
                std::mem::size_of::<CameraConstants>(),
            )
        };
        let buffer = UploadBuffer::new(device, bytes)?;
        // Forward passes bind only a GPU address (unlike mesh draws, which retain
        // their resources). Keep every camera allocation until its submission
        // fence completes, including when a later HUD pass replaces the camera.
        self.recording_resources.push(buffer.0.clone());
        self.camera = Some(buffer);
        Ok(())
    }

    /// Update instance or bone transform matrices
    pub fn update_transforms(
        &mut self,
        device: &ID3D12Device,
        matrices: &[[[f32; 4]; 4]],
    ) -> WinResult<()> {
        if matrices.is_empty() {
            self.transforms = None;
            return Ok(());
        }
        if !matrices_are_finite(matrices) {
            return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(
                matrices.as_ptr().cast::<u8>(),
                std::mem::size_of_val(matrices),
            )
        };
        self.transforms = Some(UploadBuffer::new(device, bytes)?);
        Ok(())
    }

    /// Update dynamic light structured buffer
    pub fn update_lights(
        &mut self,
        device: &ID3D12Device,
        lights: &[crate::lighting::GpuLight],
    ) -> WinResult<()> {
        if lights.is_empty() {
            self.lights = None;
            return Ok(());
        }
        if !lights.iter().all(crate::lighting::GpuLight::is_valid) {
            return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
        }
        let bytes = crate::lighting::GpuLight::as_bytes(lights);
        self.lights = Some(UploadBuffer::new(device, bytes)?);
        Ok(())
    }

    /// Retrieve GPU virtual address for dynamic lights buffer (or default dummy buffer)
    pub fn lights_gpu_va(&mut self, device: &ID3D12Device) -> WinResult<u64> {
        if self.default_lights.is_none() {
            let dummy = [0u8; 64];
            self.default_lights = Some(UploadBuffer::new(device, &dummy)?);
        }
        let default_lt = self.default_lights.as_ref().ok_or_else(failure)?;
        let lt_buf = self.lights.as_ref().unwrap_or(default_lt);
        let address = unsafe { lt_buf.0.GetGPUVirtualAddress() };
        self.recording_resources.push(lt_buf.0.clone());
        Ok(address)
    }

    /// Caller validates frame, mesh and camera before recording any commands.
    pub fn draw(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        dsv: Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
        width: u32,
        height: u32,
        handle: MeshHandle,
        bindless_heap: Option<&ID3D12DescriptorHeap>,
        push_constants: Option<&PushDrawConstants>,
    ) -> WinResult<()> {
        if !valid_render_extent(width, height) {
            return Err(failure());
        }
        if self.pipeline.is_none() {
            self.pipeline = Some(GeometryPipeline::new(device)?);
        }
        let pipeline = self.pipeline.as_ref().ok_or_else(failure)?;
        let mesh = self.meshes.get(handle).ok_or_else(failure)?;
        let camera = self.camera.as_ref().ok_or_else(failure)?;
        let srv_heap = bindless_heap.unwrap_or(&pipeline.srv_heap);
        let default_push = PushDrawConstants::default();
        let push = push_constants.unwrap_or(&default_push);

        if self.default_transform.is_none() {
            let identity: [[[f32; 4]; 4]; 1] = [[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]];
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    identity.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&identity),
                )
            };
            self.default_transform = Some(UploadBuffer::new(device, bytes)?);
        }
        let default_tf = self.default_transform.as_ref().ok_or_else(failure)?;
        let tf_buf = self.transforms.as_ref().unwrap_or(default_tf);

        if self.default_lights.is_none() {
            let dummy = [0u8; 64];
            self.default_lights = Some(UploadBuffer::new(device, &dummy)?);
        }
        let default_lt = self.default_lights.as_ref().ok_or_else(failure)?;
        let lt_buf = self.lights.as_ref().unwrap_or(default_lt);

        // Clone BEFORE command recording so CPU destruction cannot invalidate a draw.
        self.recording_resources.extend([
            mesh.vertices.clone(),
            mesh.indices.clone(),
            camera.0.clone(),
            tf_buf.0.clone(),
            lt_buf.0.clone(),
        ]);
        unsafe {
            cmd.SetPipelineState(&pipeline.pso);
            cmd.SetGraphicsRootSignature(&pipeline.root);
            cmd.SetDescriptorHeaps(&[Some(srv_heap.clone())]);
            cmd.SetGraphicsRootConstantBufferView(0, camera.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootDescriptorTable(1, srv_heap.GetGPUDescriptorHandleForHeapStart());
            cmd.SetGraphicsRoot32BitConstants(2, 12, (push as *const PushDrawConstants).cast(), 0);
            cmd.SetGraphicsRootShaderResourceView(3, tf_buf.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootShaderResourceView(4, lt_buf.0.GetGPUVirtualAddress());
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            cmd.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            let dsv_ptr = dsv
                .as_ref()
                .map(|d| d as *const D3D12_CPU_DESCRIPTOR_HANDLE);
            cmd.OMSetRenderTargets(1, Some(&rtv), false, dsv_ptr);
            cmd.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cmd.IASetVertexBuffers(0, Some(&[mesh.vertex_view]));
            cmd.IASetIndexBuffer(Some(&mesh.index_view));
            cmd.DrawIndexedInstanced(mesh.index_count, 1, 0, 0, 0);
        }
        Ok(())
    }

    /// Record a first-person HUD mesh draw call with canonical X-Ray rmNear [0.0, 0.02] depth compression
    pub fn draw_hud(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        dsv: Option<D3D12_CPU_DESCRIPTOR_HANDLE>,
        width: u32,
        height: u32,
        handle: MeshHandle,
        bindless_heap: Option<&ID3D12DescriptorHeap>,
        push_constants: Option<&PushDrawConstants>,
        blend: HudBlend,
    ) -> WinResult<()> {
        if !valid_render_extent(width, height) {
            return Err(failure());
        }
        if self.pipeline.is_none() {
            self.pipeline = Some(GeometryPipeline::new(device)?);
        }
        let pipeline = self.pipeline.as_ref().ok_or_else(failure)?;
        let mesh = self.meshes.get(handle).ok_or_else(failure)?;
        let camera = self.camera.as_ref().ok_or_else(failure)?;
        let srv_heap = bindless_heap.unwrap_or(&pipeline.srv_heap);
        let default_push = PushDrawConstants::default();
        let push = push_constants.unwrap_or(&default_push);

        if self.default_transform.is_none() {
            let identity: [[[f32; 4]; 4]; 1] = [[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]];
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    identity.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&identity),
                )
            };
            self.default_transform = Some(UploadBuffer::new(device, bytes)?);
        }
        let default_tf = self.default_transform.as_ref().ok_or_else(failure)?;
        let tf_buf = self.transforms.as_ref().unwrap_or(default_tf);

        if self.default_lights.is_none() {
            let dummy = [0u8; 64];
            self.default_lights = Some(UploadBuffer::new(device, &dummy)?);
        }
        let default_lt = self.default_lights.as_ref().ok_or_else(failure)?;
        let lt_buf = self.lights.as_ref().unwrap_or(default_lt);

        // Clone BEFORE command recording so CPU destruction cannot invalidate a draw.
        self.recording_resources.extend([
            mesh.vertices.clone(),
            mesh.indices.clone(),
            camera.0.clone(),
            tf_buf.0.clone(),
            lt_buf.0.clone(),
        ]);
        unsafe {
            let pso = match blend {
                HudBlend::Opaque => &pipeline.pso,
                HudBlend::Alpha => &pipeline.hud_alpha_pso,
                HudBlend::Additive => &pipeline.hud_additive_pso,
            };
            cmd.SetPipelineState(pso);
            cmd.SetGraphicsRootSignature(&pipeline.root);
            cmd.SetDescriptorHeaps(&[Some(srv_heap.clone())]);
            cmd.SetGraphicsRootConstantBufferView(0, camera.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootDescriptorTable(1, srv_heap.GetGPUDescriptorHandleForHeapStart());
            cmd.SetGraphicsRoot32BitConstants(2, 12, (push as *const PushDrawConstants).cast(), 0);
            cmd.SetGraphicsRootShaderResourceView(3, tf_buf.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootShaderResourceView(4, lt_buf.0.GetGPUVirtualAddress());
            // Canonical Monolith CRender::rmNear: D3D_VIEWPORT VP = {0, 0, w, h, 0.0f, 0.02f}
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 0.02,
                ..Default::default()
            }]);
            cmd.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            let dsv_ptr = dsv
                .as_ref()
                .map(|d| d as *const D3D12_CPU_DESCRIPTOR_HANDLE);
            cmd.OMSetRenderTargets(1, Some(&rtv), false, dsv_ptr);
            cmd.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cmd.IASetVertexBuffers(0, Some(&[mesh.vertex_view]));
            cmd.IASetIndexBuffer(Some(&mesh.index_view));
            cmd.DrawIndexedInstanced(mesh.index_count, 1, 0, 0, 0);
        }
        Ok(())
    }

    /// Record a fast depth-only prepass or shadow pass draw call (null pixel shader)
    pub fn draw_depth(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        dsv: D3D12_CPU_DESCRIPTOR_HANDLE,
        width: u32,
        height: u32,
        handle: MeshHandle,
        transform_index: u32,
    ) -> WinResult<()> {
        self.draw_depth_viewport(
            device,
            cmd,
            dsv,
            [0, 0, width, height],
            handle,
            transform_index,
        )
    }

    /// Record a fast depth-only prepass or shadow pass draw call into an explicit `[x, y, w, h]` atlas viewport
    pub fn draw_depth_viewport(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        dsv: D3D12_CPU_DESCRIPTOR_HANDLE,
        viewport: [u32; 4],
        handle: MeshHandle,
        transform_index: u32,
    ) -> WinResult<()> {
        self.draw_depth_viewport_batch(device, cmd, dsv, viewport, &[(handle, transform_index)])
    }

    /// Record a sequence of depth draws sharing camera, target and viewport state.
    pub fn draw_depth_viewport_batch(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        dsv: D3D12_CPU_DESCRIPTOR_HANDLE,
        viewport: [u32; 4],
        draws: &[(MeshHandle, u32)],
    ) -> WinResult<()> {
        if draws.is_empty() {
            return Ok(());
        }
        if !valid_render_viewport(viewport) {
            return Err(failure());
        }
        if self.pipeline.is_none() {
            self.pipeline = Some(GeometryPipeline::new(device)?);
        }
        let pipeline = self.pipeline.as_ref().ok_or_else(failure)?;
        let camera = self.camera.as_ref().ok_or_else(failure)?;

        if self.default_transform.is_none() {
            let identity: [[[f32; 4]; 4]; 1] = [[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]];
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    identity.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&identity),
                )
            };
            self.default_transform = Some(UploadBuffer::new(device, bytes)?);
        }
        let default_tf = self.default_transform.as_ref().ok_or_else(failure)?;
        let tf_buf = self.transforms.as_ref().unwrap_or(default_tf);

        self.recording_resources
            .extend([camera.0.clone(), tf_buf.0.clone()]);
        let [vx, vy, vw, vh] = viewport;
        unsafe {
            cmd.SetPipelineState(&pipeline.depth_pso);
            cmd.SetGraphicsRootSignature(&pipeline.root);
            cmd.SetGraphicsRootConstantBufferView(0, camera.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootShaderResourceView(3, tf_buf.0.GetGPUVirtualAddress());
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: vx as f32,
                TopLeftY: vy as f32,
                Width: vw as f32,
                Height: vh as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            cmd.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: vx as i32,
                top: vy as i32,
                right: (vx + vw) as i32,
                bottom: (vy + vh) as i32,
            }]);
            cmd.OMSetRenderTargets(0, None, false, Some(&dsv));
            cmd.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            let mut current_transform = None;
            for &(handle, transform_index) in draws {
                if current_transform != Some(transform_index) {
                    let push = PushDrawConstants {
                        transform_index,
                        ..Default::default()
                    };
                    cmd.SetGraphicsRoot32BitConstants(
                        2,
                        12,
                        (&push as *const PushDrawConstants).cast(),
                        0,
                    );
                    current_transform = Some(transform_index);
                }
                let mesh = self.meshes.get(handle).ok_or_else(failure)?;
                self.recording_resources
                    .extend([mesh.vertices.clone(), mesh.indices.clone()]);
                cmd.IASetVertexBuffers(0, Some(&[mesh.vertex_view]));
                cmd.IASetIndexBuffer(Some(&mesh.index_view));
                cmd.DrawIndexedInstanced(mesh.index_count, 1, 0, 0, 0);
            }
        }
        Ok(())
    }

    /// Record a draw call with EQUAL depth testing (zero depth write) for early-Z shading
    pub fn draw_equal_depth(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
        dsv: D3D12_CPU_DESCRIPTOR_HANDLE,
        width: u32,
        height: u32,
        handle: MeshHandle,
        bindless_heap: Option<&ID3D12DescriptorHeap>,
        push_constants: Option<&PushDrawConstants>,
    ) -> WinResult<()> {
        if !valid_render_extent(width, height) {
            return Err(failure());
        }
        if self.pipeline.is_none() {
            self.pipeline = Some(GeometryPipeline::new(device)?);
        }
        let pipeline = self.pipeline.as_ref().ok_or_else(failure)?;
        let mesh = self.meshes.get(handle).ok_or_else(failure)?;
        let camera = self.camera.as_ref().ok_or_else(failure)?;
        let srv_heap = bindless_heap.unwrap_or(&pipeline.srv_heap);
        let default_push = PushDrawConstants::default();
        let push = push_constants.unwrap_or(&default_push);

        if self.default_transform.is_none() {
            let identity: [[[f32; 4]; 4]; 1] = [[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]];
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    identity.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&identity),
                )
            };
            self.default_transform = Some(UploadBuffer::new(device, bytes)?);
        }
        let default_tf = self.default_transform.as_ref().ok_or_else(failure)?;
        let tf_buf = self.transforms.as_ref().unwrap_or(default_tf);

        if self.default_lights.is_none() {
            let dummy = [0u8; 64];
            self.default_lights = Some(UploadBuffer::new(device, &dummy)?);
        }
        let default_lt = self.default_lights.as_ref().ok_or_else(failure)?;
        let lt_buf = self.lights.as_ref().unwrap_or(default_lt);

        self.recording_resources.extend([
            mesh.vertices.clone(),
            mesh.indices.clone(),
            camera.0.clone(),
            tf_buf.0.clone(),
            lt_buf.0.clone(),
        ]);
        unsafe {
            cmd.SetPipelineState(&pipeline.equal_depth_pso);
            cmd.SetGraphicsRootSignature(&pipeline.root);
            cmd.SetDescriptorHeaps(&[Some(srv_heap.clone())]);
            cmd.SetGraphicsRootConstantBufferView(0, camera.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootDescriptorTable(1, srv_heap.GetGPUDescriptorHandleForHeapStart());
            cmd.SetGraphicsRoot32BitConstants(2, 12, (push as *const PushDrawConstants).cast(), 0);
            cmd.SetGraphicsRootShaderResourceView(3, tf_buf.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootShaderResourceView(4, lt_buf.0.GetGPUVirtualAddress());
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            cmd.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            cmd.OMSetRenderTargets(1, Some(&rtv), false, Some(&dsv));
            cmd.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cmd.IASetVertexBuffers(0, Some(&[mesh.vertex_view]));
            cmd.IASetIndexBuffer(Some(&mesh.index_view));
            cmd.DrawIndexedInstanced(mesh.index_count, 1, 0, 0, 0);
        }
        Ok(())
    }

    /// Record a G-Buffer MRT draw call (writes Albedo, Normal, Material, Depth)
    pub fn draw_gbuffer(
        &mut self,
        device: &ID3D12Device,
        cmd: &ID3D12GraphicsCommandList,
        gbuffer_pso: &ID3D12PipelineState,
        gbuffer_root: &ID3D12RootSignature,
        srv_heap: &ID3D12DescriptorHeap,
        rtvs: &[D3D12_CPU_DESCRIPTOR_HANDLE],
        dsv: D3D12_CPU_DESCRIPTOR_HANDLE,
        width: u32,
        height: u32,
        handle: MeshHandle,
        push_constants: &PushDrawConstants,
        surface_constants: &[u32; 8],
        max_depth: f32,
        forward_lighting: Option<u64>,
    ) -> WinResult<()> {
        if !valid_render_extent(width, height) {
            return Err(failure());
        }
        let mesh = self.meshes.get(handle).ok_or_else(failure)?;
        let camera = self.camera.as_ref().ok_or_else(failure)?;

        if self.default_transform.is_none() {
            let identity: [[[f32; 4]; 4]; 1] = [[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ]];
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    identity.as_ptr().cast::<u8>(),
                    std::mem::size_of_val(&identity),
                )
            };
            self.default_transform = Some(UploadBuffer::new(device, bytes)?);
        }
        let default_tf = self.default_transform.as_ref().ok_or_else(failure)?;
        let tf_buf = self.transforms.as_ref().unwrap_or(default_tf);

        if self.default_lights.is_none() {
            let dummy = [0u8; 64];
            self.default_lights = Some(UploadBuffer::new(device, &dummy)?);
        }
        let default_lt = self.default_lights.as_ref().ok_or_else(failure)?;
        let lt_buf = self.lights.as_ref().unwrap_or(default_lt);

        self.recording_resources.extend([
            mesh.vertices.clone(),
            mesh.indices.clone(),
            camera.0.clone(),
            tf_buf.0.clone(),
            lt_buf.0.clone(),
        ]);
        unsafe {
            cmd.SetPipelineState(gbuffer_pso);
            cmd.SetGraphicsRootSignature(gbuffer_root);
            cmd.SetDescriptorHeaps(&[Some(srv_heap.clone())]);
            cmd.SetGraphicsRootConstantBufferView(0, camera.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootDescriptorTable(1, srv_heap.GetGPUDescriptorHandleForHeapStart());
            cmd.SetGraphicsRoot32BitConstants(
                2,
                12,
                (push_constants as *const PushDrawConstants).cast(),
                0,
            );
            cmd.SetGraphicsRootShaderResourceView(3, tf_buf.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRootShaderResourceView(4, lt_buf.0.GetGPUVirtualAddress());
            cmd.SetGraphicsRoot32BitConstants(
                5,
                surface_constants.len() as u32,
                surface_constants.as_ptr().cast(),
                0,
            );
            if let Some(lighting) = forward_lighting {
                cmd.SetGraphicsRootConstantBufferView(6, lighting);
                cmd.SetGraphicsRootDescriptorTable(
                    7,
                    srv_heap.GetGPUDescriptorHandleForHeapStart(),
                );
            }
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: max_depth,
                ..Default::default()
            }]);
            cmd.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            cmd.OMSetRenderTargets(rtvs.len() as u32, Some(rtvs.as_ptr()), false, Some(&dsv));
            cmd.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cmd.IASetVertexBuffers(0, Some(&[mesh.vertex_view]));
            cmd.IASetIndexBuffer(Some(&mesh.index_view));
            cmd.DrawIndexedInstanced(mesh.index_count, 1, 0, 0, 0);
        }
        Ok(())
    }

    /// Called before submission. u64::MAX keeps resources alive if Signal fails.
    pub fn prepare_submission(&mut self) {
        self.submitted_resources
            .push((u64::MAX, std::mem::take(&mut self.recording_resources)));
    }

    pub fn tag_submission(&mut self, fence: u64) {
        self.submitted_resources.last_mut().unwrap().0 = fence;
    }

    pub fn retire(&mut self, completed: u64) {
        // UINT64_MAX is D3D12's device-removal sentinel, not a completed fence.
        if completed != u64::MAX {
            self.submitted_resources
                .retain(|(fence, _)| *fence > completed);
        }
    }
}

#[cfg(test)]
mod camera_lifetime_tests {
    use super::*;

    #[test]
    fn render_extents_and_viewports_reject_zero_and_overflow() {
        assert!(!valid_render_extent(0, 1));
        assert!(!valid_render_extent(1, 0));
        assert!(!valid_render_extent(u32::MAX, 1));
        assert!(valid_render_extent(1920, 1080));

        assert!(valid_render_viewport([0, 0, 1920, 1080]));
        assert!(!valid_render_viewport([u32::MAX, 0, 2, 1]));
        assert!(!valid_render_viewport([0, 0, 0, 1]));
    }

    #[test]
    fn cascade_uniforms_remain_immutable_until_each_submission_finishes() {
        use xray_formats::sun::GpuCsmSplitUniforms;

        let renderer = crate::renderer::Dx12Renderer::new(2).expect("DX12 device required");
        let device = &renderer.device_ctx.device;
        let mut state = GeometryState::default();
        let mut uniforms = GpuCsmSplitUniforms {
            cascade_view_proj: [[[0.0; 4]; 4]; 3],
            atlas_uv_scale_offset: [[0.0; 4]; 3],
            cascade_uv_clamp: [[0.0; 4]; 3],
            cascade_bias_texel: [[0.0; 4]; 3],
            split_distances_and_blend: [0.0; 4],
            atlas_dims_inv: [0.0; 4],
            padding: [0.0; 36],
        };
        let a = state.upload_csm_uniforms(device, &uniforms).unwrap();
        state.prepare_submission();
        state.tag_submission(1);
        uniforms.cascade_view_proj[0][0][0] = 1.0;
        let b = state.upload_csm_uniforms(device, &uniforms).unwrap();
        state.prepare_submission();
        state.tag_submission(2);
        assert_ne!(a, b);
        state.retire(0);
        let old = &state.submitted_resources[0].1[0];
        unsafe {
            assert_eq!(old.GetGPUVirtualAddress(), a);
            let mut bytes = std::ptr::null_mut();
            old.Map(0, Some(&D3D12_RANGE { Begin: 0, End: 4 }), Some(&mut bytes))
                .unwrap();
            assert_eq!(*bytes.cast::<f32>(), 0.0);
            old.Unmap(0, Some(&D3D12_RANGE { Begin: 0, End: 0 }));
        }
        state.retire(1);
        assert_eq!(state.submitted_resources.len(), 1);
        assert_eq!(
            unsafe { state.submitted_resources[0].1[0].GetGPUVirtualAddress() },
            b
        );
    }

    #[test]
    fn forward_camera_survives_replacement_until_submission_retirement() {
        let renderer = crate::renderer::Dx12Renderer::new(2).expect("DX12 device required");
        let mut state = GeometryState::default();
        let camera = CameraConstants::default();
        state
            .update_camera(&renderer.device_ctx.device, &camera)
            .unwrap();
        let sky_camera_va = state.camera_gpu_va().unwrap();
        state
            .update_camera(&renderer.device_ctx.device, &camera)
            .unwrap();
        assert_ne!(state.camera_gpu_va().unwrap(), sky_camera_va);
        state.prepare_submission();
        state.tag_submission(7);
        state.retire(6);
        assert!(
            state
                .submitted_resources
                .iter()
                .flat_map(|(_, resources)| resources)
                .any(|r| unsafe { r.GetGPUVirtualAddress() } == sky_camera_va),
            "forward pass camera address must remain backed by a live resource"
        );
        state.retire(7);
        assert!(state.submitted_resources.is_empty());
    }
}

#[cfg(test)]
mod validation_tests {
    use super::{StaticMeshRange, valid_mesh_upload, valid_static_mesh_ranges, valid_upload_sizes};

    #[test]
    fn rejects_zero_stride_and_oversized_uploads() {
        assert!(!valid_upload_sizes(128, 64, 0));
        assert!(valid_upload_sizes(128, 64, 32));
        assert!(!valid_upload_sizes(129, 64, 32));
        assert!(valid_upload_sizes(0, 64, 32));
        assert!(valid_upload_sizes(128, 0, 32));
        assert!(!valid_mesh_upload(
            0,
            2,
            1,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        assert!(!valid_mesh_upload(
            16,
            0,
            1,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        assert!(!valid_mesh_upload(
            10,
            4,
            2,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        assert!(!valid_mesh_upload(
            16,
            3,
            1,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        assert!(!valid_mesh_upload(
            16,
            4,
            3,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        assert!(!valid_mesh_upload(16, 4, 2, 99, 4));
        assert!(valid_mesh_upload(
            16,
            6,
            3,
            crate::geometry_abi::INDEX_FORMAT_U16,
            4
        ));
        let ranges = [StaticMeshRange {
            vertices: 0..3,
            indices: 0..3,
        }];
        assert!(valid_static_mesh_ranges(3, &[0, 1, 2], &ranges));
        assert!(!valid_static_mesh_ranges(3, &[0, 1, 3], &ranges));
        assert!(!valid_static_mesh_ranges(
            3,
            &[0, 1, 2],
            &[StaticMeshRange {
                vertices: 0..2,
                indices: 0..3
            }]
        ));
        assert!(!valid_static_mesh_ranges(
            3,
            &[0, 1, 2],
            &[StaticMeshRange {
                vertices: std::ops::Range { start: 2, end: 1 },
                indices: 0..1
            }]
        ));
        assert!(!valid_static_mesh_ranges(
            3,
            &[0, 1, 2],
            &[StaticMeshRange {
                vertices: 0..1,
                indices: std::ops::Range { start: 2, end: 1 }
            }]
        ));
        #[cfg(target_pointer_width = "64")]
        {
            assert!(!valid_upload_sizes(u32::MAX as usize + 1, 64, 32));
            assert!(!valid_upload_sizes(128, u32::MAX as usize + 1, 32));
        }
    }
}
