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
        // DepthDesc fields are public, so callers may bypass `DepthDesc::new`.
        // Keep the resource dimensions valid at the final allocation boundary.
        self.width = desc.width.max(1);
        self.height = desc.height.max(1);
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

    #[test]
    fn resize_clamps_zero_dimensions_even_for_direct_desc_construction() {
        let mut depth = DepthTarget::default();
        depth.resize(DepthDesc { width: 0, height: 0, enable_stencil: false }).unwrap();
        assert_eq!((depth.width, depth.height), (1, 1));
    }
}
