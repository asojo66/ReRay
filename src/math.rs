// The CPU intersection path remains available to unit tests as a reference implementation.
#![cfg_attr(not(test), allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::ops::{Add, Div, Mul, Neg, Sub};

pub const C: f64 = 5.0;
pub const PI: f64 = std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PhysicsMode {
    #[serde(rename = "lorentz-finite")]
    Relativistic,
    #[serde(rename = "galilean-finite")]
    Galilean,
    #[serde(rename = "galilean-instantaneous")]
    Instantaneous,
    #[serde(rename = "lorentz-instantaneous")]
    RelativisticInstantaneous,
}

impl PhysicsMode {
    pub fn is_instantaneous(self) -> bool {
        matches!(self, Self::Instantaneous | Self::RelativisticInstantaneous)
    }

    pub fn camera_velocity_applies(self) -> bool {
        matches!(
            self,
            Self::Galilean | Self::Relativistic | Self::RelativisticInstantaneous
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Relativistic => "Lorentz, finite light speed",
            Self::Galilean => "Galilean, finite light speed",
            Self::Instantaneous => "Galilean, instantaneous",
            Self::RelativisticInstantaneous => "Lorentz, instantaneous",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn norm_squared(self) -> f64 {
        self.dot(self)
    }

    pub fn norm(self) -> f64 {
        self.norm_squared().sqrt()
    }

    pub fn normalized(self) -> Self {
        let length = self.norm();
        if length <= f64::EPSILON {
            Self::default()
        } else {
            self / length
        }
    }

    pub fn rotate(self, axis_angle: Self) -> Self {
        let angle = axis_angle.norm();
        if angle <= f64::EPSILON {
            return self;
        }

        let axis = axis_angle / angle;
        let cosine = angle.cos();
        let sine = angle.sin();
        self * cosine + axis.cross(self) * sine + axis * (axis.dot(self) * (1.0 - cosine))
    }

    fn rotate_cached(self, rotation: Rotation) -> Self {
        self * rotation.cosine
            + rotation.axis.cross(self) * rotation.sine
            + rotation.axis * (rotation.axis.dot(self) * (1.0 - rotation.cosine))
    }

    pub fn clamp_color(self) -> [u8; 4] {
        [
            (self.x.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.y.clamp(0.0, 1.0) * 255.0).round() as u8,
            (self.z.clamp(0.0, 1.0) * 255.0).round() as u8,
            255,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rotation {
    axis: Vec3,
    cosine: f64,
    sine: f64,
}

impl Rotation {
    pub fn from_axis_angle(axis_angle: Vec3) -> Self {
        let angle = axis_angle.norm();
        if angle <= f64::EPSILON {
            return Self {
                axis: Vec3::default(),
                cosine: 1.0,
                sine: 0.0,
            };
        }
        let (sine, cosine) = angle.sin_cos();
        Self {
            axis: axis_angle / angle,
            cosine,
            sine,
        }
    }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl Neg for Vec3 {
    type Output = Self;

    fn neg(self) -> Self::Output {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;

    fn mul(self, rhs: f64) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl Div<f64> for Vec3 {
    type Output = Self;

    fn div(self, rhs: f64) -> Self::Output {
        Self::new(self.x / rhs, self.y / rhs, self.z / rhs)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Vec4 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub t: f64,
}

impl Vec4 {
    pub const fn new(x: f64, y: f64, z: f64, t: f64) -> Self {
        Self { x, y, z, t }
    }

    pub fn spatial(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    #[cfg(test)]
    fn lorentz(self, velocity: Vec3, light_speed: f64) -> Self {
        LorentzBoost::new(velocity, light_speed).transform_event(self)
    }

    pub fn galilean(self, velocity: Vec3) -> Self {
        let position = self.spatial() - velocity * self.t;
        Self::new(position.x, position.y, position.z, self.t)
    }

    #[cfg(test)]
    fn to_object_frame(self, velocity: Vec3, mode: PhysicsMode, light_speed: f64) -> Self {
        match mode {
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                self.lorentz(velocity, light_speed)
            }
            PhysicsMode::Galilean | PhysicsMode::Instantaneous => self.galilean(velocity),
        }
    }
}

#[derive(Clone, Copy)]
struct LorentzBoost {
    velocity: Vec3,
    axis: Vec3,
    gamma: f64,
    inverse_light_speed_squared: f64,
    valid: bool,
}

impl LorentzBoost {
    fn new(velocity: Vec3, light_speed: f64) -> Self {
        let speed = velocity.norm();
        if speed <= 1.0e-10 || speed >= light_speed {
            return Self {
                velocity,
                axis: Vec3::default(),
                gamma: 1.0,
                inverse_light_speed_squared: 1.0 / (light_speed * light_speed),
                valid: false,
            };
        }
        let beta = speed / light_speed;
        Self {
            velocity,
            axis: velocity / speed,
            gamma: 1.0 / (1.0 - beta * beta).sqrt(),
            inverse_light_speed_squared: 1.0 / (light_speed * light_speed),
            valid: true,
        }
    }

    fn transform_event(self, event: Vec4) -> Vec4 {
        if !self.valid {
            return event;
        }
        let spatial = event.spatial();
        let position = spatial + self.axis * ((self.gamma - 1.0) * spatial.dot(self.axis))
            - self.velocity * (self.gamma * event.t);
        let time =
            self.gamma * (event.t - self.velocity.dot(spatial) * self.inverse_light_speed_squared);
        Vec4::new(position.x, position.y, position.z, time)
    }

    fn transform_ray(self, ray: Ray, origin: Vec4) -> Ray {
        if !self.valid {
            return Ray { origin, ..ray };
        }
        let parallel = self.axis * ray.displacement.dot(self.axis);
        let displacement = ray.displacement
            + parallel * (self.gamma - 1.0)
            + self.velocity * (self.gamma * ray.time_per_parameter);
        let time_per_parameter = self.gamma
            * (ray.time_per_parameter
                + self.velocity.dot(ray.displacement) * self.inverse_light_speed_squared);
        Ray {
            origin,
            direction: displacement.normalized(),
            displacement,
            time_per_parameter,
            distance_per_parameter: ray.distance_per_parameter,
            camera_frame_prepared: ray.camera_frame_prepared,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec4,
    pub direction: Vec3,
    displacement: Vec3,
    time_per_parameter: f64,
    distance_per_parameter: f64,
    camera_frame_prepared: bool,
}

impl Ray {
    pub fn new(origin: Vec4, direction: Vec3, ray_speed: f64) -> Self {
        let direction = direction.normalized();
        Self {
            origin,
            direction,
            displacement: direction * ray_speed,
            time_per_parameter: 1.0,
            distance_per_parameter: ray_speed.abs(),
            camera_frame_prepared: false,
        }
    }

    pub(crate) fn displacement_per_parameter(self) -> Vec3 {
        self.displacement
    }

    pub(crate) fn distance_per_parameter(self) -> f64 {
        self.distance_per_parameter
    }

    /// Observed over emitted frequency for an object-frame ray in Lorentz finite mode. The camera
    /// ray advances one unit of time per parameter and frequency is inverse to that interval.
    pub fn doppler_factor(self) -> f64 {
        1.0 / self.time_per_parameter
    }

    pub fn at(self, parameter: f64) -> Vec3 {
        self.origin.spatial() + self.displacement_per_parameter() * parameter
    }

    pub fn to_object_frame(self, velocity: Vec3, mode: PhysicsMode, light_speed: f64) -> Self {
        let ray = if mode.is_instantaneous() && !self.camera_frame_prepared {
            Self {
                origin: self.origin,
                direction: self.direction,
                displacement: self.direction,
                time_per_parameter: 0.0,
                distance_per_parameter: self.distance_per_parameter,
                camera_frame_prepared: false,
            }
        } else {
            self
        };
        match mode {
            PhysicsMode::Galilean | PhysicsMode::Instantaneous => Self {
                origin: self.origin.galilean(velocity),
                direction: (ray.displacement + velocity * ray.time_per_parameter).normalized(),
                displacement: ray.displacement + velocity * ray.time_per_parameter,
                time_per_parameter: ray.time_per_parameter,
                distance_per_parameter: ray.distance_per_parameter,
                camera_frame_prepared: ray.camera_frame_prepared,
            },
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                let boost = LorentzBoost::new(velocity, light_speed);
                boost.transform_ray(ray, boost.transform_event(self.origin))
            }
        }
    }

    /// Object frame whose coordinates agree with the world at the event `(anchor, t = 0)`, so a
    /// moving object is at `anchor` at that time and contracts around it.
    pub fn to_object_frame_about(
        self,
        anchor: Vec3,
        velocity: Vec3,
        mode: PhysicsMode,
        light_speed: f64,
    ) -> Self {
        self.translated(-anchor)
            .to_object_frame(velocity, mode, light_speed)
            .translated(anchor)
    }

    fn translated(self, offset: Vec3) -> Self {
        let origin = self.origin.spatial() + offset;
        Self {
            origin: Vec4::new(origin.x, origin.y, origin.z, self.origin.t),
            ..self
        }
    }

    pub fn with_camera_velocity(
        self,
        camera_velocity: Vec3,
        mode: PhysicsMode,
        light_speed: f64,
    ) -> Self {
        let ray = if mode.is_instantaneous() {
            Self {
                direction: self.direction,
                displacement: self.direction,
                time_per_parameter: 0.0,
                camera_frame_prepared: true,
                ..self
            }
        } else {
            Self {
                camera_frame_prepared: true,
                ..self
            }
        };
        if camera_velocity.norm() <= 1.0e-10 {
            return ray;
        }
        match mode {
            PhysicsMode::Galilean => {
                let displacement = ray.displacement - camera_velocity * ray.time_per_parameter;
                Self {
                    direction: displacement.normalized(),
                    displacement,
                    ..ray
                }
            }
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                if camera_velocity.norm() >= light_speed {
                    return ray;
                }
                LorentzBoost::new(-camera_velocity, light_speed).transform_ray(ray, ray.origin)
            }
            PhysicsMode::Instantaneous => ray,
        }
    }

    pub fn rotate(self, position: Vec3, rotation: Rotation) -> Self {
        let origin = (self.origin.spatial() - position).rotate_cached(rotation) + position;
        let direction = self.direction.rotate_cached(rotation);
        let displacement = self.displacement.rotate_cached(rotation);
        Self {
            origin: Vec4::new(origin.x, origin.y, origin.z, self.origin.t),
            direction: direction.normalized(),
            displacement,
            time_per_parameter: self.time_per_parameter,
            distance_per_parameter: self.distance_per_parameter,
            camera_frame_prepared: self.camera_frame_prepared,
        }
    }
}

pub struct Camera {
    position: Vec3,
    focal: Vec3,
    pub fov: f64,
    height: usize,
    aspect_ratio: f64,
    u: Vec3,
    v: Vec3,
    ray_plane_origin: Vec3,
    ray_step_x: Vec3,
    ray_step_y: Vec3,
}

impl Camera {
    pub fn new(
        position: Vec3,
        focal: Vec3,
        orientation: f64,
        fov: f64,
        height: usize,
        aspect_ratio: f64,
    ) -> Self {
        let w = focal.normalized();
        let mut u = w.cross(Vec3::new(0.0, 0.0, 1.0)).normalized();
        let mut v = u.cross(w).normalized();
        u = u.rotate(w * orientation);
        v = v.rotate(w * orientation);
        let mut camera = Self {
            position,
            focal,
            fov,
            height,
            aspect_ratio,
            u,
            v,
            ray_plane_origin: Vec3::default(),
            ray_step_x: Vec3::default(),
            ray_step_y: Vec3::default(),
        };
        camera.update_ray_plane();
        camera
    }

    pub fn move_local(&mut self, forward: f64, right: f64, distance: f64) {
        let displacement = self.focal.normalized() * forward + self.u * right;
        self.position = self.position + displacement.normalized() * distance;
    }

    pub fn movement_direction(&self, forward: f64, right: f64, vertical: f64) -> Vec3 {
        (self.focal.normalized() * forward + self.u * right + Vec3::new(0.0, 0.0, vertical))
            .normalized()
    }

    pub fn position(&self) -> Vec3 {
        self.position
    }

    pub fn forward(&self) -> Vec3 {
        self.focal.normalized()
    }

    pub fn set_position(&mut self, position: Vec3) {
        self.position = position;
    }

    pub fn translate(&mut self, displacement: Vec3) {
        self.position = self.position + displacement;
    }

    pub fn set_resolution(&mut self, width: usize, height: usize) {
        self.height = height.max(1);
        self.aspect_ratio = width.max(1) as f64 / self.height as f64;
        self.update_ray_plane();
    }

    pub fn view_coordinates(&self, direction: Vec3) -> Vec3 {
        Vec3::new(
            direction.dot(self.u),
            direction.dot(self.v),
            direction.dot(self.focal.normalized()),
        )
    }

    pub fn move_vertical(&mut self, vertical: f64, distance: f64) {
        self.position.z += vertical * distance;
    }

    pub fn rotate(&mut self, yaw_delta: f64, pitch_delta: f64) {
        let yaw = Vec3::new(0.0, 0.0, yaw_delta);
        self.focal = self.focal.rotate(yaw);
        self.u = self.u.rotate(yaw);
        self.v = self.v.rotate(yaw);

        let max_pitch = PI / 2.0 - 0.01;
        let current_pitch = self.focal.normalized().z.clamp(-1.0, 1.0).asin();
        let target_pitch = (current_pitch + pitch_delta).clamp(-max_pitch, max_pitch);
        let pitch_axis = self.u.normalized();
        let pitch = pitch_axis * (target_pitch - current_pitch);
        self.focal = self.focal.rotate(pitch);
        self.v = self.v.rotate(pitch);
        self.update_ray_plane();
    }

    pub fn ray(&self, x: usize, y: usize, emission_time: f64, ray_speed: f64) -> Ray {
        let direction =
            self.ray_plane_origin + self.ray_step_x * x as f64 + self.ray_step_y * y as f64;
        Ray::new(
            Vec4::new(
                self.position.x,
                self.position.y,
                self.position.z,
                emission_time,
            ),
            direction,
            ray_speed,
        )
    }

    pub fn gpu_ray_parameters(&self) -> (Vec3, Vec3, Vec3, Vec3) {
        (
            self.position,
            self.ray_plane_origin,
            self.ray_step_x,
            self.ray_step_y,
        )
    }

    pub fn update_ray_plane(&mut self) {
        // `fov` is the full horizontal angle, so the image plane spans `lx` from edge to edge.
        let width = self.height as f64 * self.aspect_ratio;
        let lx = 2.0 * self.focal.norm() * (self.fov * PI / 360.0).tan();
        let ly = lx / self.aspect_ratio;
        self.ray_step_x = self.u * (lx / width);
        self.ray_step_y = self.v * (ly / self.height as f64);
        // Rays go through pixel centers, half a step inside the edges.
        self.ray_plane_origin = self.focal
            - self.ray_step_x * ((width - 1.0) / 2.0)
            - self.ray_step_y * ((self.height as f64 - 1.0) / 2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::{PhysicsMode, Ray, Rotation, Vec3, Vec4, C, PI};

    #[test]
    fn image_edges_span_the_configured_field_of_view() {
        let (width, height) = (400, 200);
        let camera = super::Camera::new(
            Vec3::default(),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            120.0,
            height,
            2.0,
        );
        let (_, plane, step_x, step_y) = camera.gpu_ray_parameters();
        let middle_row = step_y * (height as f64 / 2.0 - 0.5);
        let left = (plane + middle_row - step_x * 0.5).normalized();
        let right = (plane + middle_row + step_x * (width as f64 - 0.5)).normalized();
        let center = plane + middle_row + step_x * (width as f64 / 2.0 - 0.5);

        assert!((left.dot(right).acos().to_degrees() - 120.0).abs() < 1.0e-9);
        assert!((center - Vec3::new(1.0, 0.0, 0.0)).norm() < 1.0e-12);
    }

    #[test]
    fn doppler_factor_matches_the_textbook_formula() {
        let velocity = Vec3::new(2.0, -3.0, 1.0);
        let direction = Vec3::new(0.3, 0.9, -0.2).normalized();
        let beta = velocity.norm() / C;
        let gamma = 1.0 / (1.0 - beta * beta).sqrt();
        let expected = 1.0 / (gamma * (1.0 + velocity.dot(direction) / C));
        let ray = Ray::new(Vec4::default(), direction, C);
        let moving_object = ray.to_object_frame(velocity, PhysicsMode::Relativistic, C);
        assert!((moving_object.doppler_factor() - expected).abs() < 1.0e-12);

        // Only relative motion matters: an equal camera velocity cancels the shift.
        let comoving = ray
            .with_camera_velocity(velocity, PhysicsMode::Relativistic, C)
            .to_object_frame(velocity, PhysicsMode::Relativistic, C);
        assert!((comoving.doppler_factor() - 1.0).abs() < 1.0e-12);
        assert!((comoving.direction - direction).norm() < 1.0e-12);
    }

    #[test]
    fn rotation_preserves_length() {
        let vector = Vec3::new(1.0, 2.0, 3.0);
        let rotated = vector.rotate(Vec3::new(0.0, 0.0, PI / 3.0));
        assert!((rotated.norm() - vector.norm()).abs() < 1.0e-10);
    }

    #[test]
    fn inverse_lorentz_boost_restores_event() {
        let event = Vec4::new(1.0, -2.0, 0.5, 0.2);
        let velocity = Vec3::new(2.0, 0.0, 0.0);
        let restored = event.lorentz(velocity, C).lorentz(-velocity, C);
        assert!((restored.x - event.x).abs() < 1.0e-10);
        assert!((restored.y - event.y).abs() < 1.0e-10);
        assert!((restored.z - event.z).abs() < 1.0e-10);
        assert!((restored.t - event.t).abs() < 1.0e-10);
    }

    #[test]
    fn lorentz_transform_uses_configured_light_speed() {
        let event = Vec4::new(1.0, 0.0, 0.0, 0.5);
        let velocity = Vec3::new(2.0, 0.0, 0.0);
        let slower_light = event.lorentz(velocity, 5.0);
        let faster_light = event.lorentz(velocity, 10.0);

        assert!((slower_light.t - faster_light.t).abs() > 1.0e-3);
    }

    #[test]
    fn camera_translation_changes_only_ray_origin() {
        let mut camera = super::Camera::new(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            90.0,
            100,
            1.0,
        );
        let original_ray = camera.ray(50, 50, 0.25, C);

        camera.move_local(1.0, 0.0, 2.0);
        let moved_ray = camera.ray(50, 50, 0.25, C);

        assert!((moved_ray.origin.x - 2.0).abs() < 1.0e-10);
        assert_eq!(moved_ray.origin.t, original_ray.origin.t);
        assert!((moved_ray.direction - original_ray.direction).norm() < 1.0e-10);
    }

    #[test]
    fn camera_vertical_move_changes_only_height() {
        let mut camera = super::Camera::new(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            90.0,
            100,
            1.0,
        );
        let original_ray = camera.ray(50, 50, 0.5, C);

        camera.move_vertical(1.0, 2.0);
        let moved_ray = camera.ray(50, 50, 0.5, C);

        assert_eq!(moved_ray.origin.x, original_ray.origin.x);
        assert_eq!(moved_ray.origin.y, original_ray.origin.y);
        assert_eq!(moved_ray.origin.z, original_ray.origin.z + 2.0);
        assert_eq!(moved_ray.origin.t, original_ray.origin.t);
        assert!((moved_ray.direction - original_ray.direction).norm() < 1.0e-10);
    }

    #[test]
    fn camera_rotation_changes_view_without_moving_camera() {
        let mut camera = super::Camera::new(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            90.0,
            100,
            1.0,
        );
        let original_ray = camera.ray(50, 50, 0.5, C);

        camera.rotate(PI / 4.0, PI / 6.0);
        let rotated_ray = camera.ray(50, 50, 0.5, C);

        assert!((rotated_ray.origin.spatial() - original_ray.origin.spatial()).norm() < 1.0e-10);
        assert_eq!(rotated_ray.origin.t, original_ray.origin.t);
        assert!((rotated_ray.direction - original_ray.direction).norm() > 0.1);
    }

    #[test]
    fn camera_view_coordinates_follow_its_orientation() {
        let camera = super::Camera::new(
            Vec3::default(),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            90.0,
            100,
            1.0,
        );

        let forward = camera.view_coordinates(Vec3::new(1.0, 0.0, 0.0));
        assert!(forward.x.abs() < 1.0e-10);
        assert!(forward.y.abs() < 1.0e-10);
        assert!((forward.z - 1.0).abs() < 1.0e-10);
    }

    #[test]
    fn camera_velocity_is_composed_only_in_finite_speed_modes() {
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);
        let camera_velocity = Vec3::new(1.0, 0.0, 0.0);

        let galilean = ray.with_camera_velocity(camera_velocity, PhysicsMode::Galilean, C);
        let instantaneous =
            ray.with_camera_velocity(camera_velocity, PhysicsMode::Instantaneous, C);
        assert!((galilean.displacement_per_parameter().x - (C - 1.0)).abs() < 1.0e-10);
        assert!((instantaneous.displacement_per_parameter() - ray.direction).norm() < 1.0e-10);
        assert_eq!(instantaneous.time_per_parameter, 0.0);
    }

    #[test]
    fn lorentz_camera_velocity_changes_instantaneous_ray_time_step() {
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);
        let camera_ray = ray.with_camera_velocity(
            Vec3::new(1.0, 0.5, 0.0),
            PhysicsMode::RelativisticInstantaneous,
            C,
        );
        let object_ray =
            camera_ray.to_object_frame(Vec3::default(), PhysicsMode::RelativisticInstantaneous, C);

        assert!(camera_ray.time_per_parameter.abs() > 1.0e-3);
        assert!(object_ray.time_per_parameter.abs() > 1.0e-3);
        assert!(PhysicsMode::RelativisticInstantaneous.camera_velocity_applies());
        assert!(!PhysicsMode::Instantaneous.camera_velocity_applies());
    }

    #[test]
    fn lorentz_camera_velocity_keeps_the_ray_null() {
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);
        let transformed =
            ray.with_camera_velocity(Vec3::new(1.0, 0.5, 0.0), PhysicsMode::Relativistic, C);

        assert!(
            (transformed.displacement_per_parameter().norm() - C * transformed.time_per_parameter)
                .abs()
                < 1.0e-10
        );
    }

    #[test]
    fn cached_rotation_matches_axis_angle_rotation() {
        let vector = Vec3::new(1.0, -2.0, 3.0);
        let angle = Vec3::new(0.0, 0.0, PI / 3.0);
        let cached = vector.rotate_cached(Rotation::from_axis_angle(angle));

        assert!((cached - vector.rotate(angle)).norm() < 1.0e-10);
    }

    #[test]
    fn galilean_frame_changes_position_and_ray_velocity_but_not_time() {
        let event = Vec4::new(4.0, 0.0, 0.0, 2.0);
        let transformed = event.to_object_frame(Vec3::new(1.0, 0.0, 0.0), PhysicsMode::Galilean, C);
        assert_eq!(transformed.x, 2.0);
        assert_eq!(transformed.t, event.t);

        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);
        let transformed = ray.to_object_frame(Vec3::new(1.0, 0.0, 0.0), PhysicsMode::Galilean, C);
        assert!((transformed.displacement_per_parameter().x - (C + 1.0)).abs() < 1.0e-10);
        assert!((transformed.at(1.0).x - (C + 1.0)).abs() < 1.0e-10);
    }

    #[test]
    fn galilean_ray_speed_is_independent_from_light_speed() {
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), 8.0);
        let transformed =
            ray.to_object_frame(Vec3::new(2.0, 0.0, 0.0), PhysicsMode::Galilean, 12.0);

        assert_eq!(ray.displacement_per_parameter().norm(), 8.0);
        assert_eq!(transformed.displacement_per_parameter().x, 10.0);
    }

    #[test]
    fn instantaneous_ray_advances_without_time_passing() {
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C).to_object_frame(
            Vec3::new(2.0, 0.0, 0.0),
            PhysicsMode::Instantaneous,
            C,
        );
        let point = ray.at(3.0);
        assert_eq!(point.x, 3.0);
        assert_eq!(ray.time_per_parameter, 0.0);
    }

    #[test]
    fn lorentz_instantaneous_ray_transforms_back_to_emission_time() {
        let velocity = Vec3::new(1.0, 0.0, 0.0);
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C).to_object_frame(
            velocity,
            PhysicsMode::RelativisticInstantaneous,
            C,
        );
        let parameter = 2.0;
        let position = ray.at(parameter);
        let hit_event = Vec4::new(
            position.x,
            position.y,
            position.z,
            ray.origin.t - parameter * ray.time_per_parameter,
        )
        .lorentz(-velocity, C);

        assert!(ray.time_per_parameter.abs() > 0.0);
        assert!(hit_event.t.abs() < 1.0e-10);
    }
}
