use std::ops::{Add, Div, Mul, Neg, Sub};

pub const C: f64 = 5.0;
pub const PI: f64 = std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsMode {
    Relativistic,
    Galilean,
    Instantaneous,
    RelativisticInstantaneous,
}

impl PhysicsMode {
    pub fn is_instantaneous(self) -> bool {
        matches!(self, Self::Instantaneous | Self::RelativisticInstantaneous)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Relativistic => "LORENTZ",
            Self::Galilean => "GALILEAN",
            Self::Instantaneous => "GALILEAN INSTANTANEOUS",
            Self::RelativisticInstantaneous => "LORENTZ INSTANTANEOUS",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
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

    pub fn clamp_color(self) -> [u8; 4] {
        [
            (self.x.clamp(0.0, 1.0) * 255.0) as u8,
            (self.y.clamp(0.0, 1.0) * 255.0) as u8,
            (self.z.clamp(0.0, 1.0) * 255.0) as u8,
            255,
        ]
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

    pub fn lorentz(self, velocity: Vec3, light_speed: f64) -> Self {
        let speed = velocity.norm();
        if speed <= 1.0e-10 {
            return self;
        }
        if speed >= light_speed {
            return self;
        }

        let direction = velocity / speed;
        let beta = speed / light_speed;
        let gamma = 1.0 / (1.0 - beta * beta).sqrt();
        let position = self.spatial() + direction * ((gamma - 1.0) * self.spatial().dot(direction))
            - velocity * (gamma * self.t);
        let time = gamma * (self.t - beta * self.spatial().dot(direction) / light_speed);
        Self::new(position.x, position.y, position.z, time)
    }

    pub fn galilean(self, velocity: Vec3) -> Self {
        let position = self.spatial() - velocity * self.t;
        Self::new(position.x, position.y, position.z, self.t)
    }

    pub fn to_object_frame(self, velocity: Vec3, mode: PhysicsMode, light_speed: f64) -> Self {
        match mode {
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                self.lorentz(velocity, light_speed)
            }
            PhysicsMode::Galilean | PhysicsMode::Instantaneous => self.galilean(velocity),
        }
    }

    pub fn to_observer_frame(self, velocity: Vec3, mode: PhysicsMode, light_speed: f64) -> Self {
        match mode {
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                self.lorentz(-velocity, light_speed)
            }
            PhysicsMode::Galilean | PhysicsMode::Instantaneous => self.galilean(-velocity),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec4,
    pub direction: Vec3,
    displacement: Vec3,
    time_per_parameter: f64,
}

impl Ray {
    pub fn new(origin: Vec4, direction: Vec3, ray_speed: f64) -> Self {
        let direction = direction.normalized();
        Self {
            origin,
            direction,
            displacement: direction * ray_speed,
            time_per_parameter: 1.0,
        }
    }

    pub(crate) fn displacement_per_parameter(self) -> Vec3 {
        self.displacement
    }

    pub fn time_per_parameter(self) -> f64 {
        self.time_per_parameter
    }

    pub fn at(self, parameter: f64) -> Vec3 {
        self.origin.spatial() + self.displacement_per_parameter() * parameter
    }

    pub fn to_object_frame(self, velocity: Vec3, mode: PhysicsMode, light_speed: f64) -> Self {
        let origin = self.origin.to_object_frame(velocity, mode, light_speed);
        let ray = if mode.is_instantaneous() {
            Self {
                origin: self.origin,
                direction: self.direction,
                displacement: self.direction,
                time_per_parameter: 0.0,
            }
        } else {
            self
        };
        match mode {
            PhysicsMode::Galilean | PhysicsMode::Instantaneous => Self {
                origin,
                direction: (ray.displacement + velocity * ray.time_per_parameter).normalized(),
                displacement: ray.displacement + velocity * ray.time_per_parameter,
                time_per_parameter: ray.time_per_parameter,
            },
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous => {
                ray.lorentz_transform(origin, velocity, light_speed)
            }
        }
    }

    fn lorentz_transform(self, origin: Vec4, velocity: Vec3, light_speed: f64) -> Self {
        let velocity_norm = velocity.norm();
        if velocity_norm <= 1.0e-10 || velocity_norm >= light_speed {
            return Self { origin, ..self };
        }

        let axis = velocity / velocity_norm;
        let beta = velocity_norm / light_speed;
        let gamma = 1.0 / (1.0 - beta * beta).sqrt();
        let parallel = axis * self.displacement.dot(axis);
        let displacement = self.displacement
            + parallel * (gamma - 1.0)
            + velocity * (gamma * self.time_per_parameter);
        let time_per_parameter = gamma
            * (self.time_per_parameter
                + velocity.dot(self.displacement) / (light_speed * light_speed));
        Self {
            origin,
            direction: displacement.normalized(),
            displacement,
            time_per_parameter,
        }
    }

    pub fn rotate(self, position: Vec3, axis_angle: Vec3) -> Self {
        let origin = (self.origin.spatial() - position).rotate(axis_angle) + position;
        let direction = self.direction.rotate(axis_angle);
        Self {
            origin: Vec4::new(origin.x, origin.y, origin.z, self.origin.t),
            direction: direction.normalized(),
            displacement: self.displacement.rotate(axis_angle),
            time_per_parameter: self.time_per_parameter,
        }
    }
}

pub struct Camera {
    position: Vec3,
    focal: Vec3,
    fov: f64,
    height: usize,
    aspect_ratio: f64,
    u: Vec3,
    v: Vec3,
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
        Self {
            position,
            focal,
            fov,
            height,
            aspect_ratio,
            u,
            v,
        }
    }

    pub fn move_local(&mut self, forward: f64, right: f64, distance: f64) {
        let displacement = self.focal.normalized() * forward + self.u * right;
        self.position = self.position + displacement.normalized() * distance;
    }

    pub fn set_resolution(&mut self, width: usize, height: usize) {
        self.height = height.max(1);
        self.aspect_ratio = width.max(1) as f64 / self.height as f64;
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
    }

    pub fn ray(&self, x: usize, y: usize, emission_time: f64, ray_speed: f64) -> Ray {
        let width = self.height as f64 * self.aspect_ratio;
        let lx = 2.0 * self.focal.norm() * (self.fov * PI / 360.0).tan();
        let ly = lx / self.aspect_ratio;
        let delta_u = lx / 2.0 / self.height as f64 / self.aspect_ratio;
        let delta_v = ly / 2.0 / self.height as f64;
        let direction = self.focal
            + self.u * (x as f64 - width / 2.0) * delta_u
            + self.v * (y as f64 - self.height as f64 / 2.0) * delta_v;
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
}

#[cfg(test)]
mod tests {
    use super::{PhysicsMode, Ray, Vec3, Vec4, C, PI};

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
        assert_eq!(ray.time_per_parameter(), 0.0);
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
            ray.origin.t - parameter * ray.time_per_parameter(),
        )
        .to_observer_frame(velocity, PhysicsMode::RelativisticInstantaneous, C);

        assert!(ray.time_per_parameter().abs() > 0.0);
        assert!(hit_event.t.abs() < 1.0e-10);
    }
}
