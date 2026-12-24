//! Gate 3 — constant buffer upload for FrameConstants.

use crate::device::{Dx11Device, Dx11Error};
use crate::pipeline::FrameConstants;

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11Buffer, D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_SUBRESOURCE_DATA,
        D3D11_USAGE_DEFAULT,
    };

    pub fn create_frame_cbuffer(
        device: &Dx11Device,
        constants: &FrameConstants,
    ) -> Result<ID3D11Buffer, Dx11Error> {
        let real = device.real()?;
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (constants as *const FrameConstants) as *const u8,
                std::mem::size_of::<FrameConstants>(),
            )
        };
        let size = ((bytes.len() + 15) / 16) * 16;
        let mut padded = vec![0u8; size];
        padded[..bytes.len()].copy_from_slice(bytes);

        let desc = D3D11_BUFFER_DESC {
            ByteWidth: size as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER,
            CPUAccessFlags: Default::default(),
            MiscFlags: Default::default(),
            StructureByteStride: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: padded.as_ptr() as *const _,
            SysMemPitch: 0,
            SysMemSlicePitch: 0,
        };
        let mut buf: Option<ID3D11Buffer> = None;
        unsafe {
            real.device
                .CreateBuffer(&desc, Some(&init), Some(&mut buf))
                .map_err(|e| Dx11Error::Other(format!("cbuffer: {e}")))?;
        }
        buf.ok_or_else(|| Dx11Error::Other("null cbuffer".into()))
    }
}

#[derive(Debug, Clone)]
pub struct FrameConstantBuffer {
    pub bytes: usize,
    #[cfg(windows)]
    pub(crate) gpu: Option<windows::Win32::Graphics::Direct3D11::ID3D11Buffer>,
}

impl FrameConstantBuffer {
    pub fn create(device: &Dx11Device, constants: &FrameConstants) -> Result<Self, Dx11Error> {
        let bytes = std::mem::size_of::<FrameConstants>();
        #[cfg(all(windows, feature = "d3d11"))]
        {
            if !device.is_headless() {
                let gpu = win::create_frame_cbuffer(device, constants)?;
                return Ok(Self {
                    bytes,
                    gpu: Some(gpu),
                });
            }
        }
        let _ = (device, constants);
        Ok(Self {
            bytes,
            #[cfg(windows)]
            gpu: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Dx11Device;

    #[test]
    fn headless_cbuffer_size() {
        let dev = Dx11Device::headless();
        let cb = FrameConstantBuffer::create(&dev, &FrameConstants::identity()).unwrap();
        assert!(cb.bytes >= 128);
    }
}
