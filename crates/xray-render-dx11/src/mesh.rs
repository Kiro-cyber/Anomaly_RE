//! Gate 3 — DX11 vertex/index buffer upload for MeshPacket (Windows).

use crate::device::{Dx11Device, Dx11Error};
use xray_render_api::{MaterialDesc, MeshPacket};

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Buffer, D3D11_BIND_INDEX_BUFFER, D3D11_BIND_VERTEX_BUFFER, D3D11_BUFFER_DESC,
        D3D11_SUBRESOURCE_DATA, D3D11_USAGE_DEFAULT,
    };

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Vertex {
        pub pos: [f32; 3],
        pub nrm: [f32; 3],
        pub uv: [f32; 2],
    }

    pub struct GpuMesh {
        pub vb: ID3D11Buffer,
        pub ib: Option<ID3D11Buffer>,
        pub index_count: u32,
        pub vertex_count: u32,
    }

    pub fn upload_mesh(device: &Dx11Device, packet: &MeshPacket) -> Result<GpuMesh, Dx11Error> {
        let real = device.real()?;
        let n = packet.vertices_xyz.len();
        let mut verts = Vec::with_capacity(n);
        for i in 0..n {
            let pos = packet.vertices_xyz[i];
            let nrm = packet.normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]);
            let uv = packet.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            verts.push(Vertex { pos, nrm, uv });
        }
        let vb = create_buffer(&real.device, bytes_of_slice(&verts), D3D11_BIND_VERTEX_BUFFER)?;
        let (ib, index_count) = if packet.indices.is_empty() {
            (None, n as u32)
        } else {
            let ib = create_buffer(
                &real.device,
                bytes_of_slice(&packet.indices),
                D3D11_BIND_INDEX_BUFFER,
            )?;
            (Some(ib), packet.indices.len() as u32)
        };
        Ok(GpuMesh {
            vb,
            ib,
            index_count,
            vertex_count: n as u32,
        })
    }

    fn bytes_of_slice<T>(v: &[T]) -> &[u8] {
        let len = std::mem::size_of_val(v);
        unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, len) }
    }

    fn create_buffer(
        device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
        data: &[u8],
        bind: windows::Win32::Graphics::Direct3D11::D3D11_BIND_FLAG,
    ) -> Result<ID3D11Buffer, Dx11Error> {
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: u32::try_from(data.len()).map_err(|_| {
                Dx11Error::Other("buffer exceeds the D3D11 32-bit byte-width limit".into())
            })?,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind,
            CPUAccessFlags: Default::default(),
            MiscFlags: Default::default(),
            StructureByteStride: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: data.as_ptr() as *const _,
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        };
        let mut buf: Option<ID3D11Buffer> = None;
        unsafe {
            device
                .CreateBuffer(&desc, Some(&init), Some(&mut buf))
                .map_err(|e| Dx11Error::Other(format!("CreateBuffer: {e}")))?;
        }
        buf.ok_or_else(|| Dx11Error::Other("null buffer".into()))
    }
}

#[derive(Debug, Clone)]
pub struct UploadedMesh {
    pub vertex_count: u32,
    pub index_count: u32,
    /// Material metadata retained alongside uploaded geometry for the draw pipeline.
    /// Texture resolution and GPU binding are performed by the renderer at draw time.
    pub material: Option<MaterialDesc>,
    #[cfg(windows)]
    pub(crate) gpu: Option<std::sync::Arc<win::GpuMesh>>,
}

impl UploadedMesh {
    pub fn upload(device: &Dx11Device, packet: &MeshPacket) -> Result<Self, Dx11Error> {
        validate_packet(packet)?;
        #[cfg(all(windows, feature = "d3d11"))]
        {
            if !device.is_headless() {
                let gpu = win::upload_mesh(device, packet)?;
                return Ok(Self {
                    vertex_count: gpu.vertex_count,
                    index_count: gpu.index_count,
                    material: packet.material.clone(),
                    gpu: Some(std::sync::Arc::new(gpu)),
                });
            }
        }
        let _ = device;
        Ok(Self {
            vertex_count: packet.vertices_xyz.len() as u32,
            index_count: if packet.indices.is_empty() {
                packet.vertices_xyz.len() as u32
            } else {
                packet.indices.len() as u32
            },
            material: packet.material.clone(),
            #[cfg(windows)]
            gpu: None,
        })
    }
}

fn validate_packet(packet: &MeshPacket) -> Result<(), Dx11Error> {
    if packet.material.as_ref().is_some_and(|material| {
        material.base_color.iter().any(|value| !value.is_finite())
    }) {
        return Err(Dx11Error::Other("mesh material contains non-finite base color".into()));
    }
    if packet.world.iter().flatten().any(|value| !value.is_finite()) {
        return Err(Dx11Error::Other("mesh world transform contains non-finite values".into()));
    }
    let vertex_count = u32::try_from(packet.vertices_xyz.len())
        .map_err(|_| Dx11Error::Other("mesh has too many vertices for D3D11".into()))?;
    if vertex_count == 0 {
        return Err(Dx11Error::Other("empty mesh".into()));
    }
    if !packet.normals.is_empty() && packet.normals.len() != packet.vertices_xyz.len() {
        return Err(Dx11Error::Other(
            "mesh normal count must be zero or match vertex count".into(),
        ));
    }
    if !packet.uvs.is_empty() && packet.uvs.len() != packet.vertices_xyz.len() {
        return Err(Dx11Error::Other(
            "mesh UV count must be zero or match vertex count".into(),
        ));
    }
    if packet
        .vertices_xyz
        .iter()
        .flatten()
        .chain(packet.normals.iter().flatten())
        .chain(packet.uvs.iter().flatten())
        .any(|value| !value.is_finite())
    {
        return Err(Dx11Error::Other("mesh contains non-finite vertex data".into()));
    }
    let index_count = if packet.indices.is_empty() {
        vertex_count
    } else {
        u32::try_from(packet.indices.len())
            .map_err(|_| Dx11Error::Other("mesh has too many indices for D3D11".into()))?
    };
    if index_count < 3 || index_count % 3 != 0 {
        return Err(Dx11Error::Other(
            "triangle-list mesh index/vertex count must be a non-zero multiple of three".into(),
        ));
    }
    if let Some(index) = packet.indices.iter().copied().find(|&i| i >= vertex_count) {
        return Err(Dx11Error::Other(format!(
            "mesh index {index} is outside vertex range 0..{vertex_count}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dx11Device;

    #[test]
    fn rejects_mismatched_optional_vertex_attributes() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            ..Default::default()
        };
        let error = UploadedMesh::upload(&dev, &packet).unwrap_err();
        assert!(error.to_string().contains("normal count"));
    }

    #[test]
    fn rejects_non_finite_vertex_attributes() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket {
            vertices_xyz: vec![[f32::NAN, 0.0, 0.0]],
            ..Default::default()
        };
        let error = UploadedMesh::upload(&dev, &packet).unwrap_err();
        assert!(error.to_string().contains("non-finite"));
    }

    #[test]
    fn rejects_non_finite_world_transform() {
        let dev = Dx11Device::headless();
        let mut world = [[0.0; 4]; 4];
        world[0][0] = f32::INFINITY;
        let packet = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0]],
            world,
            ..Default::default()
        };
        let error = UploadedMesh::upload(&dev, &packet).unwrap_err();
        assert!(error.to_string().contains("world transform"));
    }

    #[test]
    fn upload_preserves_material_metadata_for_the_draw_pipeline() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            material: Some(Default::default()),
            ..Default::default()
        };
        let uploaded = UploadedMesh::upload(&dev, &packet).unwrap();
        assert_eq!(uploaded.material.as_ref().unwrap().base_color, [1.0; 4]);
    }

    #[test]
    fn rejects_empty_mesh() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket::default();
        assert!(UploadedMesh::upload(&dev, &packet).is_err());
    }

    #[test]
    fn rejects_triangle_lists_with_incomplete_primitives() {
        let dev = Dx11Device::headless();
        let non_indexed = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0]; 4],
            ..Default::default()
        };
        assert!(UploadedMesh::upload(&dev, &non_indexed)
            .unwrap_err().to_string().contains("multiple of three"));

        let indexed = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0]; 3],
            indices: vec![0, 1, 2, 0],
            ..Default::default()
        };
        assert!(UploadedMesh::upload(&dev, &indexed)
            .unwrap_err().to_string().contains("multiple of three"));
    }

    #[test]
    fn rejects_out_of_range_indices() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket {
            vertices_xyz: vec![[0.0, 0.0, 0.0]; 3],
            indices: vec![0, 1, 3],
            ..Default::default()
        };
        let error = UploadedMesh::upload(&dev, &packet).unwrap_err();
        assert!(error.to_string().contains("outside vertex range"));
    }

    #[test]
    fn headless_upload_counts() {
        let dev = Dx11Device::headless();
        let packet = MeshPacket {
            name: "tri".into(),
            vertices_xyz: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![],
            uvs: vec![],
            indices: vec![0, 1, 2],
            world: Default::default(),
        };
        let m = UploadedMesh::upload(&dev, &packet).unwrap();
        assert_eq!(m.vertex_count, 3);
        assert_eq!(m.index_count, 3);
    }
}
