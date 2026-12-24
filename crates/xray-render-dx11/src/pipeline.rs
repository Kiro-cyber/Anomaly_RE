//! Gate 3 — minimal DX11 pipeline state (input layout descriptors + topology).

use xray_render_api::Mat4;

pub const VERTEX_STRIDE: u32 = (3 + 3 + 2) * 4;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FrameConstants {
    pub view_proj: Mat4,
    pub world: Mat4,
}

impl FrameConstants {
    pub fn identity() -> Self {
        let id = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        Self {
            view_proj: id,
            world: id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveTopology {
    TriangleList,
    TriangleStrip,
    LineList,
}

impl Default for PrimitiveTopology {
    fn default() -> Self {
        Self::TriangleList
    }
}

#[derive(Clone, Debug, Default)]
pub struct PipelineDesc {
    pub topology: PrimitiveTopology,
    pub depth_enable: bool,
    pub solid_fill: bool,
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn frame_constants_have_stable_c_buffer_layout() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!(size_of::<FrameConstants>(), 128);
        assert_eq!(align_of::<FrameConstants>(), 4);
        assert_eq!(offset_of!(FrameConstants, view_proj), 0);
        assert_eq!(offset_of!(FrameConstants, world), 64);
    }

    #[test]
    fn stride_matches_vertex() {
        assert_eq!(VERTEX_STRIDE, 32);
    }
}
