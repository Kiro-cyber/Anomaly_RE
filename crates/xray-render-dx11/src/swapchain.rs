//! DXGI swap chain for DX11 (Gate 1): create, resize, clear, present.

use super::device::{Dx11Device, Dx11Error};
use xray_render_api::ColorRgba;

#[cfg(windows)]
mod win {
    use super::super::device::{Dx11Device, Dx11Error};
    use windows::core::Interface;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Direct3D11::{
        ID3D11RenderTargetView, ID3D11Texture2D, D3D11_VIEWPORT,
    };
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_MODE_DESC, DXGI_MODE_SCALING_UNSPECIFIED,
        DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
        DXGI_ALPHA_MODE_IGNORE,
    };
    use windows::Win32::Graphics::Dxgi::{
        IDXGIFactory2, IDXGISwapChain, IDXGISwapChain1, DXGI_SWAP_CHAIN_DESC,
        DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH, DXGI_SWAP_EFFECT_DISCARD,
        DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT, DXGI_SCALING_STRETCH,
    };

    pub struct RealSwapchain {
        pub swapchain: IDXGISwapChain,
        pub rtv: Option<ID3D11RenderTargetView>,
        pub width: u32,
        pub height: u32,
        pub hwnd: HWND,
    }

    fn create_rtv(
        device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
        swapchain: &IDXGISwapChain,
    ) -> Result<ID3D11RenderTargetView, Dx11Error> {
        let backbuffer: ID3D11Texture2D = unsafe {
            swapchain
                .GetBuffer(0)
                .map_err(|e| Dx11Error::Swapchain(format!("GetBuffer: {e}")))?
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        unsafe {
            device
                .CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))
                .map_err(|e| Dx11Error::Swapchain(format!("CreateRenderTargetView: {e}")))?;
        }
        rtv.ok_or_else(|| Dx11Error::Swapchain("RTV is null".into()))
    }

    impl RealSwapchain {
        pub fn create(
            device: &Dx11Device,
            hwnd: HWND,
            width: u32,
            height: u32,
        ) -> Result<Self, Dx11Error> {
            let real = device.real()?;
            let width = width.max(1);
            let height = height.max(1);

            let swapchain: IDXGISwapChain = if let Ok(factory2) = real.factory.cast::<IDXGIFactory2>()
            {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: width,
                    Height: height,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    Stereo: false.into(),
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    Flags: 0,
                };
                let sc1: IDXGISwapChain1 = unsafe {
                    factory2
                        .CreateSwapChainForHwnd(&real.device, hwnd, &desc, None, None)
                        .map_err(|e| Dx11Error::Swapchain(e.to_string()))?
                };
                sc1.cast().map_err(|e| Dx11Error::Swapchain(e.to_string()))?
            } else {
                let desc = DXGI_SWAP_CHAIN_DESC {
                    BufferDesc: DXGI_MODE_DESC {
                        Width: width,
                        Height: height,
                        RefreshRate: DXGI_RATIONAL { Numerator: 0, Denominator: 1 },
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ScanlineOrdering: DXGI_MODE_SCANLINE_ORDER_UNSPECIFIED,
                        Scaling: DXGI_MODE_SCALING_UNSPECIFIED,
                    },
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 1,
                    OutputWindow: hwnd,
                    Windowed: true.into(),
                    SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
                    Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH.0 as u32,
                };
                unsafe {
                    real.factory
                        .CreateSwapChain(&real.device, &desc)
                        .map_err(|e| Dx11Error::Swapchain(e.to_string()))?
                }
            };

            let rtv = create_rtv(&real.device, &swapchain)?;
            Ok(Self { swapchain, rtv: Some(rtv), width, height, hwnd })
        }

        pub fn resize(
            &mut self,
            device: &Dx11Device,
            width: u32,
            height: u32,
        ) -> Result<(), Dx11Error> {
            let real = device.real()?;
            let width = width.max(1);
            let height = height.max(1);
            if width == self.width && height == self.height {
                if self.rtv.is_none() {
                    self.rtv = Some(create_rtv(&real.device, &self.swapchain)?);
                }
                return Ok(());
            }

            unsafe { real.context.OMSetRenderTargets(None, None); }
            self.rtv = None;
            let resize_result = unsafe {
                self.swapchain
                    .ResizeBuffers(0, width, height, DXGI_FORMAT_R8G8B8A8_UNORM, 0)
            };
            if let Err(error) = resize_result {
                // A failed ResizeBuffers leaves the old buffers valid. Restore their
                // RTV so the renderer can continue using its previous dimensions.
                self.rtv = create_rtv(&real.device, &self.swapchain).ok();
                return Err(Dx11Error::Swapchain(format!("ResizeBuffers: {error}")));
            }

            // Commit the new dimensions before RTV creation. If RTV creation fails,
            // a retry at the same size will recreate the missing view without calling
            // ResizeBuffers again.
            self.width = width;
            self.height = height;
            self.rtv = Some(create_rtv(&real.device, &self.swapchain)?);
            Ok(())
        }

        pub fn clear(&self, device: &Dx11Device, color: [f32; 4]) -> Result<(), Dx11Error> {
            let real = device.real()?;
            let rtv = self.rtv.as_ref().ok_or_else(|| Dx11Error::Swapchain("no RTV".into()))?;
            unsafe {
                real.context.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
                real.context.RSSetViewports(&[D3D11_VIEWPORT {
                    TopLeftX: 0.0,
                    TopLeftY: 0.0,
                    Width: self.width as f32,
                    Height: self.height as f32,
                    MinDepth: 0.0,
                    MaxDepth: 1.0,
                }]);
                real.context.ClearRenderTargetView(rtv, &color);
            }
            Ok(())
        }

        pub fn present(&self, vsync: bool) -> Result<(), Dx11Error> {
            let interval = if vsync { 1u32 } else { 0u32 };
            unsafe {
                self.swapchain
                    .Present(interval, 0)
                    .map_err(|e| Dx11Error::Swapchain(format!("Present: {e}")))?;
            }
            Ok(())
        }
    }
}

pub struct Dx11Swapchain {
    width: u32,
    height: u32,
    pub last_clear: ColorRgba,
    #[cfg(windows)]
    real: Option<win::RealSwapchain>,
    vsync: bool,
}

impl Dx11Swapchain {
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            last_clear: [0.0; 4],
            #[cfg(windows)]
            real: None,
            vsync: true,
        }
    }

    #[cfg(windows)]
    pub fn create_for_hwnd(
        device: &Dx11Device,
        hwnd: windows::Win32::Foundation::HWND,
        width: u32,
        height: u32,
    ) -> Result<Self, Dx11Error> {
        let real = win::RealSwapchain::create(device, hwnd, width, height)?;
        Ok(Self {
            width: real.width,
            height: real.height,
            last_clear: [0.0; 4],
            real: Some(real),
            vsync: true,
        })
    }

    #[cfg(not(windows))]
    pub fn create_for_hwnd(
        _device: &Dx11Device,
        _hwnd: *mut std::ffi::c_void,
        _width: u32,
        _height: u32,
    ) -> Result<Self, Dx11Error> {
        Err(Dx11Error::NotAvailable("swapchain requires Windows"))
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
    }

    pub fn resize(&mut self, device: &Dx11Device, width: u32, height: u32) -> Result<(), Dx11Error> {
        let width = width.max(1);
        let height = height.max(1);
        #[cfg(windows)]
        if let Some(sc) = self.real.as_mut() {
            sc.resize(device, width, height)?;
        }
        #[cfg(not(windows))]
        let _ = device;
        // Commit dimensions only after the real swap chain accepted the resize.
        self.width = width;
        self.height = height;
        Ok(())
    }

    pub fn clear(&mut self, device: &Dx11Device, color: ColorRgba) -> Result<(), Dx11Error> {
        if color.iter().any(|channel| !channel.is_finite()) {
            return Err(Dx11Error::Other("clear color contains non-finite values".into()));
        }
        self.last_clear = color;
        #[cfg(windows)]
        if let Some(sc) = self.real.as_ref() {
            sc.clear(device, color)?;
        }
        #[cfg(not(windows))]
        let _ = device;
        Ok(())
    }

    pub fn present(&mut self) -> Result<(), Dx11Error> {
        #[cfg(windows)]
        if let Some(sc) = self.real.as_ref() {
            sc.present(self.vsync)?;
        }
        Ok(())
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn is_real(&self) -> bool {
        #[cfg(windows)]
        { self.real.is_some() }
        #[cfg(not(windows))]
        { false }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_clear_rejects_non_finite_color_without_mutating_state() {
        let mut swapchain = Dx11Swapchain::headless(640, 480);
        let device = Dx11Device::headless();
        swapchain.last_clear = [0.2, 0.3, 0.4, 1.0];

        let result = swapchain.clear(&device, [0.0, f32::NAN, 0.0, 1.0]);

        assert!(result.unwrap_err().to_string().contains("non-finite"));
        assert_eq!(swapchain.last_clear, [0.2, 0.3, 0.4, 1.0]);
    }

    #[test]
    fn headless_clear_accepts_finite_hdr_values() {
        let mut swapchain = Dx11Swapchain::headless(640, 480);
        let device = Dx11Device::headless();
        let color = [2.0, 0.5, 0.25, 1.0];

        swapchain.clear(&device, color).unwrap();

        assert_eq!(swapchain.last_clear, color);
    }
}
