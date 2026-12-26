//! First-person camera system with X-Ray left-handed coordinate conventions
//!
//! Generates view and projection matrices, updates orientations from mouse deltas,
//! and packs hardware constant buffers for DirectX 12 rendering pipelines.

use std::f32::consts::FRAC_PI_2;
use xray_formats::camera::{matrix_build_camera_dir, matrix_build_projection};
use xray_formats::ogf::{
    XRayMatrix, matrix_invert_43, matrix_mul_43, matrix_mul_44, matrix_set_hpb,
};
use xray_render_api::CameraFrame;

pub const PITCH_LIMIT: f32 = FRAC_PI_2 - 0.01; // ~89.4 degrees
pub const DEFAULT_FOV_DEG: f32 = 67.5;
pub const DEFAULT_NEAR_Z: f32 = 0.1;
pub const DEFAULT_FAR_Z: f32 = 1000.0;

/// Monolith's first-person bobbing effector. The animation is applied to a
/// render camera copy so locomotion, saved aim and hitscan use the actor camera.
#[derive(Debug)]
pub(crate) struct HeadBobbing {
    walk: [f32; 2],
    run: [f32; 2],
    limp: [f32; 2],
    limp_health: [f32; 2],
    limp_power: [f32; 2],
    limping: bool,
    time: f32,
    weight: f32,
    pub(crate) factor: f32,
    angle: [f32; 2],
}

impl Default for HeadBobbing {
    fn default() -> Self {
        Self {
            walk: [0.005, 6.26],
            run: [0.0075, 6.74],
            limp: [0.011, 4.6],
            limp_health: [0.09, 0.12],
            limp_power: [0.18, 0.29],
            limping: false,
            time: 0.0,
            weight: 0.0,
            factor: 1.0,
            angle: [0.0; 2],
        }
    }
}

impl HeadBobbing {
    pub(crate) fn reset(&mut self) {
        self.time = 0.0;
        self.weight = 0.0;
        self.angle = [0.0; 2];
        self.limping = false;
    }

    pub(crate) fn configure(&mut self, settings: &xray_core::ltx_loader::OwnedLtxDocument) {
        let [walk_amplitude, walk_speed] = &mut self.walk;
        let [run_amplitude, run_speed] = &mut self.run;
        let [limp_amplitude, limp_speed] = &mut self.limp;
        let [limping_health_begin, limping_health_end] = &mut self.limp_health;
        let [limping_power_begin, limping_power_end] = &mut self.limp_power;
        for (section, key, value) in [
            ("bobbing_effector", "walk_amplitude", walk_amplitude),
            ("bobbing_effector", "walk_speed", walk_speed),
            ("bobbing_effector", "run_amplitude", run_amplitude),
            ("bobbing_effector", "run_speed", run_speed),
            ("bobbing_effector", "limp_amplitude", limp_amplitude),
            ("bobbing_effector", "limp_speed", limp_speed),
            (
                "actor_condition",
                "limping_health_begin",
                limping_health_begin,
            ),
            ("actor_condition", "limping_health_end", limping_health_end),
            (
                "actor_condition",
                "limping_power_begin",
                limping_power_begin,
            ),
            ("actor_condition", "limping_power_end", limping_power_end),
        ] {
            if let Some(setting) = settings
                .read_str(section, key)
                .and_then(|text| text.parse::<f32>().ok())
                .filter(|setting| setting.is_finite() && *setting >= 0.0)
            {
                *value = setting;
            }
        }
    }

    pub(crate) fn update_limp(&mut self, [health, power]: [f32; 2]) -> bool {
        if health < self.limp_health[0] || power < self.limp_power[0] {
            self.limping = true;
        } else if health > self.limp_health[1] && power > self.limp_power[1] {
            self.limping = false;
        }
        self.limping
    }

    pub(crate) fn step(
        &mut self,
        dt: f32,
        moving: bool,
        accelerated: bool,
        limping: bool,
        crouching: bool,
    ) {
        if !dt.is_finite() || dt <= 0.0 || !self.factor.is_finite() {
            return;
        }
        self.time += dt;
        self.weight = (self.weight + if moving { 5.0 * dt } else { -5.0 * dt }).clamp(0.0, 1.0);
        let [amplitude, speed] = if accelerated {
            self.run
        } else if limping {
            self.limp
        } else {
            self.walk
        };
        let crouch = if crouching { 0.75 } else { 1.0 };
        let amplitude = amplitude * crouch * self.weight * self.factor;
        let (sin, cos) = (self.time * speed * crouch).sin_cos();
        self.angle = [cos * amplitude, sin.abs() * amplitude];
    }

    pub(crate) fn apply(&self, camera: &FirstPersonCamera) -> Option<FirstPersonCamera> {
        let [roll, rise] = self.angle;
        if roll == 0.0 && rise == 0.0 {
            return None;
        }
        let mut camera = camera.with_render_offset(&matrix_set_hpb(roll, rise, roll));
        camera.position[1] += rise;
        Some(camera)
    }
}

#[derive(Debug, Clone)]
pub struct FirstPersonCamera {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov_deg: f32,
    pub aspect: f32, // X-Ray convention: height / width
    pub near_z: f32,
    pub far_z: f32,
    render_basis: Option<XRayMatrix>,
}

impl Default for FirstPersonCamera {
    fn default() -> Self {
        Self::new(1280, 720)
    }
}

impl FirstPersonCamera {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        Self {
            position: [0.0, 1.8, 0.0], // Standard stalker eye level: 1.8m
            yaw: 0.0,
            pitch: 0.0,
            fov_deg: DEFAULT_FOV_DEG,
            aspect: h / w,
            near_z: DEFAULT_NEAR_Z,
            far_z: DEFAULT_FAR_Z,
            render_basis: None,
        }
    }

    /// Update aspect ratio upon window resizing
    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        self.aspect = h / w;
    }

    /// Rotate camera using mouse delta
    pub fn rotate(&mut self, delta_x: f32, delta_y: f32, sensitivity: f32) {
        if !delta_x.is_finite()
            || !delta_y.is_finite()
            || !sensitivity.is_finite()
            || !self.yaw.is_finite()
            || !self.pitch.is_finite()
        {
            return;
        }
        let next_yaw = self.yaw + delta_x * sensitivity;
        let next_pitch = self.pitch - delta_y * sensitivity;
        if !next_yaw.is_finite() || !next_pitch.is_finite() {
            return;
        }

        // Normalize yaw to [0, 2pi) and clamp pitch to avoid gimbal lock.
        const TWO_PI: f32 = std::f32::consts::PI * 2.0;
        self.yaw = next_yaw.rem_euclid(TWO_PI);
        self.pitch = next_pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Forward unit vector
    #[inline]
    pub fn forward(&self) -> [f32; 3] {
        if let Some(basis) = self.render_basis {
            return basis[2][..3].try_into().unwrap();
        }
        let cos_pitch = self.pitch.cos();
        [
            cos_pitch * self.yaw.sin(),
            self.pitch.sin(),
            cos_pitch * self.yaw.cos(),
        ]
    }

    /// Right unit vector (horizontal plane)
    #[inline]
    pub fn right(&self) -> [f32; 3] {
        if let Some(basis) = self.render_basis {
            return basis[0][..3].try_into().unwrap();
        }
        [self.yaw.cos(), 0.0, -self.yaw.sin()]
    }

    /// Up unit vector
    #[inline]
    pub fn up(&self) -> [f32; 3] {
        if let Some(basis) = self.render_basis {
            return basis[1][..3].try_into().unwrap();
        }
        [0.0, 1.0, 0.0]
    }

    /// Compose a local camera animation for rendering without changing the actor's aim.
    pub(crate) fn with_render_offset(&self, local: &XRayMatrix) -> Self {
        let mut camera = self.clone();
        if let Some(world) = matrix_invert_43(&self.view_matrix()) {
            let basis = matrix_mul_43(&world, local);
            // Animation/config data must never poison the live camera matrices.
            if basis.iter().flatten().all(|value| value.is_finite()) {
                camera.position = [basis[3][0], basis[3][1], basis[3][2]];
                camera.render_basis = Some(basis);
            }
        }
        camera
    }

    /// Move camera relative to view direction (intent: [x: right, z: forward])
    pub fn move_relative(&mut self, intent: [f32; 2], speed: f32, dt: f32) {
        if !intent.iter().all(|value| value.is_finite())
            || !speed.is_finite()
            || !dt.is_finite()
            || dt <= 0.0
            || !self.yaw.is_finite()
            || !self.position.iter().all(|value| value.is_finite())
            || (intent[0] == 0.0 && intent[1] == 0.0)
        {
            return;
        }

        // Horizontal forward vector (ignoring pitch)
        let forward_horiz = [self.yaw.sin(), 0.0, self.yaw.cos()];
        let right_horiz = self.right();

        let move_x = right_horiz[0] * intent[0] + forward_horiz[0] * intent[1];
        let move_z = right_horiz[2] * intent[0] + forward_horiz[2] * intent[1];

        let dist = speed * dt;
        let next_x = self.position[0] + move_x * dist;
        let next_z = self.position[2] + move_z * dist;
        if !dist.is_finite() || !next_x.is_finite() || !next_z.is_finite() {
            return;
        }
        self.position[0] = next_x;
        self.position[2] = next_z;
    }

    /// Compute view matrix
    pub fn view_matrix(&self) -> XRayMatrix {
        matrix_build_camera_dir(self.position, self.forward(), self.up())
    }

    /// Compute perspective projection matrix
    pub fn projection_matrix(&self) -> XRayMatrix {
        matrix_build_projection(
            self.fov_deg.to_radians(),
            self.aspect,
            self.near_z,
            self.far_z,
        )
    }

    /// Produce renderer-neutral camera data; backend-specific GPU layouts stay in adapters.
    pub fn to_frame(&self) -> CameraFrame {
        let view = self.view_matrix();
        let projection = self.projection_matrix();
        CameraFrame {
            view,
            projection,
            view_projection: matrix_mul_44(&projection, &view),
            position: self.position,
            near_z: self.near_z,
            far_z: self.far_z,
            fov_y_deg: self.fov_deg,
        }
    }
}

#[cfg(test)]
mod finite_input_tests {
    use super::*;

    #[test]
    fn camera_rejects_finite_rotation_inputs_that_overflow_angles() {
        let mut camera = FirstPersonCamera::default();
        camera.rotate(f32::MAX, 0.0, f32::MAX);
        assert_eq!(camera.yaw, 0.0);
        assert_eq!(camera.pitch, 0.0);
    }

    #[test]
    fn camera_rejects_finite_inputs_that_overflow_position() {
        let mut camera = FirstPersonCamera::default();
        let initial = camera.position;
        camera.move_relative([0.0, 1.0], f32::MAX, 2.0);
        assert_eq!(camera.position, initial);
    }

    #[test]
    fn camera_rejects_non_finite_render_animation_basis() {
        let camera = FirstPersonCamera::default();
        let initial_position = camera.position;
        let invalid = [[f32::NAN; 4]; 4];

        let animated = camera.with_render_offset(&invalid);

        assert_eq!(animated.position, initial_position);
        assert!(animated.forward().into_iter().all(f32::is_finite));
        assert!(animated.right().into_iter().all(f32::is_finite));
        assert!(animated.up().into_iter().all(f32::is_finite));
        assert!(
            animated
                .view_matrix()
                .iter()
                .flatten()
                .all(|value| value.is_finite())
        );
    }

    #[test]
    fn camera_ignores_non_finite_rotation_and_movement_inputs() {
        let mut camera = FirstPersonCamera::default();
        let initial = camera.clone();
        camera.rotate(f32::NAN, 1.0, 0.1);
        camera.rotate(1.0, 1.0, f32::INFINITY);
        camera.move_relative([1.0, 0.0], 5.0, f32::NAN);
        camera.move_relative([f32::INFINITY, 0.0], 5.0, 0.1);
        assert_eq!(camera.yaw, initial.yaw);
        assert_eq!(camera.pitch, initial.pitch);
        assert_eq!(camera.position, initial.position);
    }
}

#[cfg(test)]
mod renderer_neutral_tests {
    use super::*;

    #[test]
    fn camera_exports_renderer_neutral_frame_matrices_and_parameters() {
        let camera = FirstPersonCamera::new(1920, 1080);
        let frame = camera.to_frame();
        assert_eq!(frame.view, camera.view_matrix());
        assert_eq!(frame.projection, camera.projection_matrix());
        assert_eq!(
            frame.view_projection,
            matrix_mul_44(&frame.projection, &frame.view)
        );
        assert_eq!(frame.position, camera.position);
        assert_eq!(frame.near_z, camera.near_z);
        assert_eq!(frame.far_z, camera.far_z);
        assert_eq!(frame.fov_y_deg, camera.fov_deg);
    }
}
