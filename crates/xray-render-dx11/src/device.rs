//! Direct3D 11 device + immediate context (Gate 1).

#[derive(Debug, Clone)]
pub enum Dx11Error {
    NotAvailable(&'static str),
    DeviceCreation(String),
    Swapchain(String),
    Other(String),
}

impl std::fmt::Display for Dx11Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable(s) => write!(f, "DX11 not available: {s}"),
            Self::DeviceCreation(s) => write!(f, "DX11 device: {s}"),
            Self::Swapchain(s) => write!(f, "DX11 swapchain: {s}"),
            Self::Other(s) => write!(f, "DX11: {s}"),
        }
    }
}

impl std::error::Error for Dx11Error {}

#[cfg(windows)]
mod win {
    use super::Dx11Error;
    use windows::core::Interface;
    use windows::Win32::Graphics::Direct3D::{
        D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL,
        D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_9_3,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        D3D11_CREATE_DEVICE_DEBUG, D3D11_SDK_VERSION,
    };
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    pub struct RealDevice {
        pub device: ID3D11Device,
        pub context: ID3D11DeviceContext,
        pub factory: IDXGIFactory1,
        pub feature_level: D3D_FEATURE_LEVEL,
    }

    impl RealDevice {
        pub fn create(enable_debug: bool) -> Result<Self, Dx11Error> {
            let mut flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            if enable_debug {
                flags |= D3D11_CREATE_DEVICE_DEBUG;
            }

            let feature_levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
                D3D_FEATURE_LEVEL_9_3,
            ];

            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let mut feature_level = D3D_FEATURE_LEVEL_11_0;

            let drivers = [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP];
            let mut last_err = None;
            for driver in drivers {
                let hr = unsafe {
                    D3D11CreateDevice(
                        None,
                        driver,
                        None,
                        flags,
                        Some(&feature_levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        Some(&mut feature_level),
                        Some(&mut context),
                    )
                };
                match hr {
                    Ok(()) if device.is_some() && context.is_some() => break,
                    Ok(()) => {
                        last_err = Some("D3D11CreateDevice returned null device".into());
                    }
                    Err(e) => {
                        if enable_debug {
                            let hr2 = unsafe {
                                D3D11CreateDevice(
                                    None,
                                    driver,
                                    None,
                                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                                    Some(&feature_levels),
                                    D3D11_SDK_VERSION,
                                    Some(&mut device),
                                    Some(&mut feature_level),
                                    Some(&mut context),
                                )
                            };
                            if hr2.is_ok() && device.is_some() && context.is_some() {
                                break;
                            }
                        }
                        last_err = Some(e.to_string());
                        device = None;
                        context = None;
                    }
                }
            }

            let device = device.ok_or_else(|| {
                Dx11Error::DeviceCreation(
                    last_err.unwrap_or_else(|| "no suitable D3D11 device".into()),
                )
            })?;
            let context = context.ok_or_else(|| {
                Dx11Error::DeviceCreation("immediate context is null".into())
            })?;

            let factory: IDXGIFactory1 = unsafe {
                CreateDXGIFactory1().map_err(|e| Dx11Error::DeviceCreation(e.to_string()))?
            };

            Ok(Self {
                device,
                context,
                factory,
                feature_level,
            })
        }

        pub fn feature_level_label(&self) -> &'static str {
            match self.feature_level {
                D3D_FEATURE_LEVEL_11_1 => "11_1",
                D3D_FEATURE_LEVEL_11_0 => "11_0",
                D3D_FEATURE_LEVEL_10_1 => "10_1",
                D3D_FEATURE_LEVEL_10_0 => "10_0",
                D3D_FEATURE_LEVEL_9_3 => "9_3",
                _ => "unknown",
            }
        }
    }
}

pub struct Dx11Device {
    #[cfg(windows)]
    real: Option<win::RealDevice>,
    headless: bool,
}

impl Dx11Device {
    pub fn headless() -> Self {
        Self {
            #[cfg(windows)]
            real: None,
            headless: true,
        }
    }

    pub fn is_headless(&self) -> bool {
        self.headless
    }

    pub fn create() -> Result<Self, Dx11Error> {
        Self::create_with_debug(cfg!(debug_assertions))
    }

    pub fn create_with_debug(enable_debug: bool) -> Result<Self, Dx11Error> {
        #[cfg(all(windows, feature = "d3d11"))]
        {
            let real = win::RealDevice::create(enable_debug)?;
            return Ok(Self {
                real: Some(real),
                headless: false,
            });
        }
        #[cfg(not(all(windows, feature = "d3d11")))]
        {
            let _ = enable_debug;
            Err(Dx11Error::NotAvailable(
                "enable feature `d3d11` on Windows to create a real device",
            ))
        }
    }

    #[cfg(windows)]
    pub(crate) fn real(&self) -> Result<&win::RealDevice, Dx11Error> {
        self.real
            .as_ref()
            .ok_or(Dx11Error::NotAvailable("device is headless"))
    }

    #[cfg(windows)]
    pub fn feature_level(&self) -> Option<&'static str> {
        self.real.as_ref().map(|r| r.feature_level_label())
    }

    #[cfg(not(windows))]
    pub fn feature_level(&self) -> Option<&'static str> {
        None
    }
}
