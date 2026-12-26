//! Directional Sunlight Shadow Mapping Subsystem for DirectX 12
//!
//! Allocates dedicated DXGI_FORMAT_R32_TYPELESS depth textures with D32_FLOAT DSVs
//! for shadow generation and R32_FLOAT SRVs in the bindless descriptor heap for
//! real-time sunlight shadow evaluation across terrain and skeletal meshes.

use std::mem::ManuallyDrop;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Error, HRESULT, Result as WinResult};

use crate::bindless::{BindlessIndexAllocator, DescriptorIndex};
use xray_formats::sun::{CsmAtlasPacking, CsmAtlasPlan};

fn failure() -> Error {
    Error::from_hresult(HRESULT(0x80004005u32 as i32))
}

fn invalid_argument() -> Error {
    Error::from_hresult(HRESULT(0x80070057u32 as i32))
}

const MAX_TEXTURE_DIMENSION: u32 = 16_384;

fn valid_atlas_plan(
    plan: &CsmAtlasPlan,
    atlas_width: u32,
    atlas_height: u32,
    tile_size: u32,
    packing: CsmAtlasPacking,
) -> bool {
    if plan.atlas_width != atlas_width
        || plan.atlas_height != atlas_height
        || plan.tile_size != tile_size
        || plan.packing != packing
        || atlas_dimensions(tile_size, packing) != Some((atlas_width, atlas_height))
        || !plan.blend_band_fraction.is_finite()
        || !(0.0..=0.5).contains(&plan.blend_band_fraction)
        || plan
            .split_distances
            .iter()
            .any(|distance| !distance.is_finite() || *distance <= 0.0)
        || !(plan.split_distances[0] < plan.split_distances[1]
            && plan.split_distances[1] < plan.split_distances[2])
    {
        return false;
    }

    plan.slots.iter().enumerate().all(|(index, slot)| {
        let expected_origin = match packing {
            CsmAtlasPacking::Row3x1 => [tile_size * index as u32, 0],
            CsmAtlasPacking::Column1x3 => [0, tile_size * index as u32],
            CsmAtlasPacking::Quad2x2 => match index {
                0 => [0, 0],
                1 => [tile_size, 0],
                _ => [0, tile_size],
            },
        };
        let [x, y, width, height] = slot.viewport_px;
        let [scale_u, scale_v, offset_u, offset_v] = slot.atlas_uv_scale_offset;
        let [min_u, min_v, max_u, max_v] = slot.texel_clamp_uv_bounds;
        let uv_finite = slot
            .atlas_uv_scale_offset
            .iter()
            .all(|value| value.is_finite())
            && slot
                .texel_clamp_uv_bounds
                .iter()
                .all(|value| value.is_finite());
        let matrix_finite = slot
            .col_major_view_proj
            .iter()
            .flatten()
            .all(|value| value.is_finite())
            && slot
                .view_proj
                .iter()
                .flatten()
                .all(|value| value.is_finite());
        let matrix_transpose_matches = (0..4).all(|row| {
            (0..4).all(|column| {
                (slot.col_major_view_proj[row][column] - slot.view_proj[column][row]).abs() <= 1e-5
            })
        });
        let frustum_finite = slot
            .cull_frustum
            .planes
            .iter()
            .all(|plane| plane.n.iter().all(|value| value.is_finite()) && plane.d.is_finite());
        let expected_scale_u = tile_size as f32 / atlas_width as f32;
        let expected_scale_v = tile_size as f32 / atlas_height as f32;
        let expected_offset_u = x as f32 / atlas_width as f32;
        let expected_offset_v = y as f32 / atlas_height as f32;
        let uv_matches_viewport = (scale_u - expected_scale_u).abs() <= 1e-6
            && (scale_v - expected_scale_v).abs() <= 1e-6
            && (offset_u - expected_offset_u).abs() <= 1e-6
            && (offset_v - expected_offset_v).abs() <= 1e-6;
        slot.cascade_index == index as u32
            && [x, y] == expected_origin
            && width == tile_size
            && height == tile_size
            && width > 0
            && height > 0
            && x.checked_add(width)
                .is_some_and(|right| right <= atlas_width)
            && y.checked_add(height)
                .is_some_and(|bottom| bottom <= atlas_height)
            && slot.split_distance.is_finite()
            && slot.split_distance > 0.0
            && (slot.split_distance - plan.split_distances[index]).abs()
                <= plan.split_distances[index].abs().max(1.0) * 1e-5
            && slot.depth_bias.is_finite()
            && slot.texel_world_size.is_finite()
            && slot.texel_world_size > 0.0
            && uv_finite
            && uv_matches_viewport
            && min_u < max_u
            && min_v < max_v
            && min_u >= offset_u
            && min_v >= offset_v
            && max_u <= offset_u + scale_u
            && max_v <= offset_v + scale_v
            && matrix_finite
            && matrix_transpose_matches
            && frustum_finite
    })
}

fn atlas_dimensions(tile_size: u32, packing: CsmAtlasPacking) -> Option<(u32, u32)> {
    if tile_size == 0 {
        return None;
    }
    let (columns, rows) = match packing {
        CsmAtlasPacking::Row3x1 => (3, 1),
        CsmAtlasPacking::Column1x3 => (1, 3),
        CsmAtlasPacking::Quad2x2 => (2, 2),
    };
    let width = tile_size.checked_mul(columns)?;
    let height = tile_size.checked_mul(rows)?;
    (width <= MAX_TEXTURE_DIMENSION && height <= MAX_TEXTURE_DIMENSION).then_some((width, height))
}

/// Manages a high-resolution directional shadow depth map and its bindless descriptor
pub struct DirectionalShadowMap {
    pub resolution: u32,
    pub resource: ID3D12Resource,
    pub dsv_heap: ID3D12DescriptorHeap,
    pub srv_index: DescriptorIndex,
    pub current_state: D3D12_RESOURCE_STATES,
    pub light_view_proj: [[f32; 4]; 4],
    pub light_dir: [f32; 4],
}

impl DirectionalShadowMap {
    /// Allocate a directional shadow map with dedicated DSV and bindless SRV
    pub fn new(
        device: &ID3D12Device,
        resolution: u32,
        bindless_allocator: &mut BindlessIndexAllocator,
        bindless_heap: &ID3D12DescriptorHeap,
        srv_descriptor_size: u32,
        _fence_value: u64,
    ) -> WinResult<Self> {
        if resolution == 0 || resolution > MAX_TEXTURE_DIMENSION || srv_descriptor_size == 0 {
            return Err(invalid_argument());
        }
        let heap_props = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        };

        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: resolution as u64,
            Height: resolution,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32_TYPELESS,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            Alignment: 0,
        };

        let clear_val = D3D12_CLEAR_VALUE {
            Format: DXGI_FORMAT_D32_FLOAT,
            Anonymous: D3D12_CLEAR_VALUE_0 {
                DepthStencil: D3D12_DEPTH_STENCIL_VALUE {
                    Depth: 1.0,
                    Stencil: 0,
                },
            },
        };

        let mut resource: Option<ID3D12Resource> = None;
        unsafe {
            device.CreateCommittedResource(
                &heap_props,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                Some(&clear_val),
                &mut resource,
            )?;
        }
        let resource = resource.ok_or_else(failure)?;

        // Dedicated DSV heap
        let dsv_heap_desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
            NodeMask: 0,
        };
        let dsv_heap: ID3D12DescriptorHeap =
            unsafe { device.CreateDescriptorHeap(&dsv_heap_desc)? };

        let dsv_desc = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            Flags: D3D12_DSV_FLAG_NONE,
            Anonymous: D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_DSV { MipSlice: 0 },
            },
        };

        unsafe {
            device.CreateDepthStencilView(
                &resource,
                Some(&dsv_desc),
                dsv_heap.GetCPUDescriptorHandleForHeapStart(),
            );
        }

        // Allocate bindless SRV slot and populate with R32_FLOAT view
        let srv_index = bindless_allocator.allocate().ok_or_else(failure)?;
        let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    PlaneSlice: 0,
                    ResourceMinLODClamp: 0.0,
                },
            },
        };

        unsafe {
            let start = bindless_heap.GetCPUDescriptorHandleForHeapStart();
            let dest_handle = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: start.ptr + (srv_index.0 as usize) * (srv_descriptor_size as usize),
            };
            device.CreateShaderResourceView(Some(&resource), Some(&srv_desc), dest_handle);
        }

        let mut identity = [[0.0f32; 4]; 4];
        for (i, row) in identity.iter_mut().enumerate() {
            row[i] = 1.0;
        }

        Ok(Self {
            resolution,
            resource,
            dsv_heap,
            srv_index,
            current_state: D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            light_view_proj: identity,
            light_dir: [0.577, 0.577, 0.577, 0.0],
        })
    }

    /// Retrieve the DSV CPU descriptor handle
    pub fn dsv_handle(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        unsafe { self.dsv_heap.GetCPUDescriptorHandleForHeapStart() }
    }

    /// Retrieve the allocated bindless SRV descriptor index
    pub fn descriptor_index(&self) -> DescriptorIndex {
        self.srv_index
    }

    /// Transition to DEPTH_WRITE, clear shadow depth buffer, and bind DSV as render target
    pub fn begin_shadow_pass(&mut self, cmd: &ID3D12GraphicsCommandList) {
        if self.current_state != D3D12_RESOURCE_STATE_DEPTH_WRITE {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: unsafe { std::mem::transmute_copy(&self.resource) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: self.current_state,
                        StateAfter: D3D12_RESOURCE_STATE_DEPTH_WRITE,
                    }),
                },
            };
            unsafe {
                cmd.ResourceBarrier(&[barrier]);
            }
            self.current_state = D3D12_RESOURCE_STATE_DEPTH_WRITE;
        }

        let dsv = self.dsv_handle();
        unsafe {
            cmd.ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
            cmd.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: self.resolution as f32,
                Height: self.resolution as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            cmd.RSSetScissorRects(&[RECT {
                left: 0,
                top: 0,
                right: self.resolution as i32,
                bottom: self.resolution as i32,
            }]);
            cmd.OMSetRenderTargets(0, None, false, Some(&dsv));
        }
    }

    /// Transition from DEPTH_WRITE to PIXEL_SHADER_RESOURCE for bindless shader sampling
    pub fn end_shadow_pass(&mut self, cmd: &ID3D12GraphicsCommandList) {
        if self.current_state != D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: unsafe { std::mem::transmute_copy(&self.resource) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: self.current_state,
                        StateAfter: D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    }),
                },
            };
            unsafe {
                cmd.ResourceBarrier(&[barrier]);
            }
            self.current_state = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        }
    }

    /// Update light matrices for directional sunlight projection
    pub fn set_light_camera(&mut self, light_view_proj: [[f32; 4]; 4], light_dir: [f32; 4]) {
        self.light_view_proj = light_view_proj;
        self.light_dir = light_dir;
    }
}

/// Manages a 3-split Cascaded Shadow Map (CSM) depth atlas and its bindless descriptor
pub struct CascadedShadowAtlas {
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub tile_size: u32,
    pub packing: CsmAtlasPacking,
    pub resource: ID3D12Resource,
    pub dsv_heap: ID3D12DescriptorHeap,
    pub srv_index: DescriptorIndex,
    pub current_state: D3D12_RESOURCE_STATES,
    pub plan: Option<CsmAtlasPlan>,
}

impl CascadedShadowAtlas {
    pub fn new(
        device: &ID3D12Device,
        tile_size: u32,
        packing: CsmAtlasPacking,
        bindless_allocator: &mut BindlessIndexAllocator,
        bindless_heap: &ID3D12DescriptorHeap,
        srv_descriptor_size: u32,
    ) -> WinResult<Self> {
        if srv_descriptor_size == 0 {
            return Err(invalid_argument());
        }
        let (atlas_width, atlas_height) =
            atlas_dimensions(tile_size, packing).ok_or_else(invalid_argument)?;

        let heap_props = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        };

        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: atlas_width as u64,
            Height: atlas_height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32_TYPELESS,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
            Alignment: 0,
        };

        let clear_val = D3D12_CLEAR_VALUE {
            Format: DXGI_FORMAT_D32_FLOAT,
            Anonymous: D3D12_CLEAR_VALUE_0 {
                DepthStencil: D3D12_DEPTH_STENCIL_VALUE {
                    Depth: 1.0,
                    Stencil: 0,
                },
            },
        };

        let mut resource: Option<ID3D12Resource> = None;
        unsafe {
            device.CreateCommittedResource(
                &heap_props,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                Some(&clear_val),
                &mut resource,
            )?;
        }
        let resource = resource.ok_or_else(failure)?;

        // Dedicated DSV heap
        let dsv_heap_desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
            NumDescriptors: 1,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
            NodeMask: 0,
        };
        let dsv_heap: ID3D12DescriptorHeap =
            unsafe { device.CreateDescriptorHeap(&dsv_heap_desc)? };

        let dsv_desc = D3D12_DEPTH_STENCIL_VIEW_DESC {
            Format: DXGI_FORMAT_D32_FLOAT,
            ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
            Flags: D3D12_DSV_FLAG_NONE,
            Anonymous: D3D12_DEPTH_STENCIL_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_DSV { MipSlice: 0 },
            },
        };

        unsafe {
            device.CreateDepthStencilView(
                &resource,
                Some(&dsv_desc),
                dsv_heap.GetCPUDescriptorHandleForHeapStart(),
            );
        }

        // Allocate bindless SRV slot and populate with R32_FLOAT view
        let srv_index = bindless_allocator.allocate().ok_or_else(failure)?;
        let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                    PlaneSlice: 0,
                    ResourceMinLODClamp: 0.0,
                },
            },
        };

        unsafe {
            let start = bindless_heap.GetCPUDescriptorHandleForHeapStart();
            let dest_handle = D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: start.ptr + (srv_index.0 as usize) * (srv_descriptor_size as usize),
            };
            device.CreateShaderResourceView(Some(&resource), Some(&srv_desc), dest_handle);
        }

        Ok(Self {
            atlas_width,
            atlas_height,
            tile_size,
            packing,
            resource,
            dsv_heap,
            srv_index,
            current_state: D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            plan: None,
        })
    }

    pub fn dsv_handle(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        unsafe { self.dsv_heap.GetCPUDescriptorHandleForHeapStart() }
    }

    pub fn update_plan(&mut self, plan: CsmAtlasPlan) -> WinResult<()> {
        if !valid_atlas_plan(
            &plan,
            self.atlas_width,
            self.atlas_height,
            self.tile_size,
            self.packing,
        ) {
            return Err(invalid_argument());
        }
        // Deferred lighting uploads a snapshot with the commands that sample the atlas.
        self.plan = Some(plan);
        Ok(())
    }

    pub fn begin_atlas_pass(&mut self, cmd: &ID3D12GraphicsCommandList) {
        if self.current_state != D3D12_RESOURCE_STATE_DEPTH_WRITE {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: unsafe { std::mem::transmute_copy(&self.resource) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: self.current_state,
                        StateAfter: D3D12_RESOURCE_STATE_DEPTH_WRITE,
                    }),
                },
            };
            unsafe {
                cmd.ResourceBarrier(&[barrier]);
            }
            self.current_state = D3D12_RESOURCE_STATE_DEPTH_WRITE;
        }

        let dsv = self.dsv_handle();
        unsafe {
            cmd.ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 1.0, 0, None);
        }
    }

    pub fn set_cascade_viewport(&self, cmd: &ID3D12GraphicsCommandList, cascade_idx: usize) {
        if let Some(plan) = &self.plan {
            if let Some(slot) = plan.slots.get(cascade_idx) {
                let dsv = self.dsv_handle();
                let x = slot.viewport_px[0];
                let y = slot.viewport_px[1];
                let w = slot.viewport_px[2];
                let h = slot.viewport_px[3];
                unsafe {
                    cmd.RSSetViewports(&[D3D12_VIEWPORT {
                        TopLeftX: x as f32,
                        TopLeftY: y as f32,
                        Width: w as f32,
                        Height: h as f32,
                        MinDepth: 0.0,
                        MaxDepth: 1.0,
                    }]);
                    cmd.RSSetScissorRects(&[RECT {
                        left: x as i32,
                        top: y as i32,
                        right: (x + w) as i32,
                        bottom: (y + h) as i32,
                    }]);
                    cmd.OMSetRenderTargets(0, None, false, Some(&dsv));
                }
            }
        }
    }

    pub fn end_atlas_pass(&mut self, cmd: &ID3D12GraphicsCommandList) {
        if self.current_state != D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: unsafe { std::mem::transmute_copy(&self.resource) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: self.current_state,
                        StateAfter: D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                    }),
                },
            };
            unsafe {
                cmd.ResourceBarrier(&[barrier]);
            }
            self.current_state = D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE;
        }
    }
}

#[cfg(test)]
mod dimension_tests {
    use super::*;

    #[test]
    fn shadow_atlas_plan_rejects_mismatched_and_out_of_bounds_viewports() {
        let slot = xray_formats::sun::CsmCascadeAtlasSlot {
            cascade_index: 0,
            split_distance: 1.0,
            depth_bias: 0.0,
            texel_world_size: 1.0,
            viewport_px: [0, 0, 64, 64],
            atlas_uv_scale_offset: [1.0 / 3.0, 1.0, 0.0, 0.0],
            texel_clamp_uv_bounds: [0.001, 0.001, 1.0 / 3.0 - 0.001, 0.999],
            view_proj: xray_formats::ogf::XRAY_IDENTITY_MATRIX,
            col_major_view_proj: xray_formats::ogf::XRAY_IDENTITY_MATRIX,
            cull_frustum: xray_formats::hom::ClipFrustum { planes: Vec::new() },
        };
        let plan = CsmAtlasPlan {
            atlas_width: 192,
            atlas_height: 64,
            tile_size: 64,
            packing: CsmAtlasPacking::Row3x1,
            split_distances: [1.0, 2.0, 3.0],
            blend_band_fraction: 0.1,
            slots: [
                slot.clone(),
                xray_formats::sun::CsmCascadeAtlasSlot {
                    cascade_index: 1,
                    split_distance: 2.0,
                    viewport_px: [64, 0, 64, 64],
                    atlas_uv_scale_offset: [1.0 / 3.0, 1.0, 1.0 / 3.0, 0.0],
                    texel_clamp_uv_bounds: [1.0 / 3.0 + 0.001, 0.001, 2.0 / 3.0 - 0.001, 0.999],
                    ..slot.clone()
                },
                xray_formats::sun::CsmCascadeAtlasSlot {
                    cascade_index: 2,
                    split_distance: 3.0,
                    viewport_px: [128, 0, 64, 64],
                    atlas_uv_scale_offset: [1.0 / 3.0, 1.0, 2.0 / 3.0, 0.0],
                    texel_clamp_uv_bounds: [2.0 / 3.0 + 0.001, 0.001, 1.0 - 0.001, 0.999],
                    ..slot
                },
            ],
        };
        assert!(valid_atlas_plan(
            &plan,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));
        assert!(!valid_atlas_plan(
            &plan,
            64,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));
        assert!(!valid_atlas_plan(
            &plan,
            192,
            64,
            32,
            CsmAtlasPacking::Row3x1
        ));

        let mut invalid = plan.clone();
        invalid.slots[2].viewport_px = [u32::MAX, 0, 64, 64];
        assert!(!valid_atlas_plan(
            &invalid,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));
        let mut overlapping = plan.clone();
        overlapping.slots[2].viewport_px = [64, 0, 64, 64];
        assert!(!valid_atlas_plan(
            &overlapping,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut invalid_split = plan.clone();
        invalid_split.split_distances[1] = f32::NAN;
        assert!(!valid_atlas_plan(
            &invalid_split,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut invalid_matrix = plan.clone();
        invalid_matrix.slots[0].col_major_view_proj[0][0] = f32::INFINITY;
        assert!(!valid_atlas_plan(
            &invalid_matrix,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut mismatched_matrix = plan.clone();
        mismatched_matrix.slots[0].col_major_view_proj[0][1] = 4.0;
        assert!(!valid_atlas_plan(
            &mismatched_matrix,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut mismatched_split = plan.clone();
        mismatched_split.slots[1].split_distance = 1.0;
        assert!(!valid_atlas_plan(
            &mismatched_split,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut invalid_uv = plan.clone();
        invalid_uv.slots[1].atlas_uv_scale_offset[2] = 0.0;
        assert!(!valid_atlas_plan(
            &invalid_uv,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));

        let mut invalid_blend = plan.clone();
        invalid_blend.blend_band_fraction = f32::NAN;
        assert!(!valid_atlas_plan(
            &invalid_blend,
            192,
            64,
            64,
            CsmAtlasPacking::Row3x1
        ));
    }

    #[test]
    fn shadow_atlas_dimensions_reject_zero_and_overflowing_tiles() {
        assert_eq!(atlas_dimensions(0, CsmAtlasPacking::Row3x1), None);
        assert_eq!(
            atlas_dimensions(5_461, CsmAtlasPacking::Row3x1),
            Some((16_383, 5_461))
        );
        assert_eq!(atlas_dimensions(5_462, CsmAtlasPacking::Row3x1), None);
        assert_eq!(
            atlas_dimensions(8_192, CsmAtlasPacking::Quad2x2),
            Some((16_384, 16_384))
        );
        assert_eq!(atlas_dimensions(8_193, CsmAtlasPacking::Quad2x2), None);
        assert_eq!(atlas_dimensions(16_384, CsmAtlasPacking::Column1x3), None);
    }
}
