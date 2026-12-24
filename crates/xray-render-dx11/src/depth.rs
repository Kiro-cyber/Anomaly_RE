//! Gate 3 — depth stencil buffer helpers for DX11.

use crate::device::Dx11Error;

#[derive(Clone, Copy, Debug)]
pub struct DepthDesc {
    pub width: u32,
    pub height: u32,
    pub enable_stencil: bool,
}

impl DepthDesc {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            enable_stencil: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct DepthTarget {
    pub width: u32,
    pub height: u32,
}

impl DepthTarget {
    pub fn resize(&mut self, desc: DepthDesc) -> Result<(), Dx11Error> {
        self.width = desc.width;
        self.height = desc.height;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_updates_size() {
        let mut d = DepthTarget::default();
        d.resize(DepthDesc::new(1280, 720)).unwrap();
        assert_eq!((d.width, d.height), (1280, 720));
    }
}
