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

pub struct Dx11Device {
    headless: bool,
}

impl Dx11Device {
    pub fn headless() -> Self {
        Self { headless: true }
    }

    pub fn is_headless(&self) -> bool {
        self.headless
    }

    pub fn create() -> Result<Self, Dx11Error> {
        Err(Dx11Error::NotAvailable(
            "enable feature `d3d11` on Windows to create a real device",
        ))
    }
}
