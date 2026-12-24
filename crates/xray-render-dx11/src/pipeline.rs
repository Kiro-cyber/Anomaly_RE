//! Gate 3 — minimal DX11 pipeline state (input layout descriptors + topology).

use xray_render_api::Mat4;

pub const VERTEX_STRIDE: u32 = (3 + 3 + 2) * 4;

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
    fn stride_matches_vertex() {
        assert_eq!(VERTEX_STRIDE, 32);
    }
}
