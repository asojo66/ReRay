use crate::math::{PhysicsMode, Ray, Vec3, Vec4, PI};

#[derive(Clone, Copy)]
pub struct Hit {
    color: Vec3,
    distance: f64,
}

impl Hit {
    fn new(point: Vec4, color: Vec3, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Self {
        let distance = if mode.is_instantaneous() {
            (point.spatial() - ray.origin.spatial()).dot(ray.direction)
        } else if matches!(mode, PhysicsMode::Galilean) {
            (ray.origin.t - point.t) * ray.displacement_per_parameter().norm()
        } else {
            (ray.origin.t - point.t) * light_speed
        };
        Self { color, distance }
    }
}

pub trait Hittable: Sync {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit>;
}

#[allow(dead_code)]
pub struct Sphere {
    pub position: Vec3,
    pub radius: f64,
    pub omega1: f64,
    pub omega2: f64,
    pub speed: Vec3,
    pub color: Vec3,
}

#[allow(dead_code)]
impl Sphere {
    pub fn new(
        position: Vec3,
        radius: f64,
        omega1: f64,
        omega2: f64,
        speed: Vec3,
        color: Vec3,
    ) -> Self {
        Self {
            position,
            radius,
            omega1,
            omega2,
            speed,
            color,
        }
    }
}

impl Hittable for Sphere {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = ray
            .to_object_frame(self.speed, mode, light_speed)
            .rotate(self.position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.position, Vec3::new(-self.omega2, 0.0, 0.0));
        let direction = transformed.direction;
        let delta = transformed.origin.spatial() - self.position;
        let displacement = transformed.displacement_per_parameter();
        let k2 = 2.0 * displacement.dot(delta);
        let k3 = delta.norm_squared() - self.radius * self.radius;
        let k1 = displacement.norm_squared();
        if k1 <= f64::EPSILON {
            return None;
        }
        let discriminant = k2 * k2 - 4.0 * k1 * k3;
        if discriminant < 0.0 {
            return None;
        }

        let root = discriminant.sqrt();
        let t1 = (-k2 - root) / (2.0 * k1);
        let t2 = (-k2 + root) / (2.0 * k1);
        let parameter = [t1, t2]
            .into_iter()
            .filter(|root| *root > 0.0)
            .min_by(f64::total_cmp)?;
        let mut position = transformed.at(parameter);
        let normal = (position - self.position).normalized();
        let coord_xy = (normal - Vec3::new(0.0, 0.0, normal.z)).normalized();
        let theta = normal.dot(Vec3::new(0.0, 0.0, 1.0)).acos();
        let phi = coord_xy.x.acos();
        let projection = normal.dot(direction);
        let lighting = ((projection * projection + 0.1) / 1.1).sqrt();
        let checker = if (6.0 * theta).sin() * (6.0 * phi).cos() > 0.0 {
            1.0
        } else {
            0.6
        };
        let color = self.color * (lighting * checker);

        position = (position - self.position)
            .rotate(Vec3::new(self.omega2, 0.0, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.position;
        let point = Vec4::new(
            position.x,
            position.y,
            position.z,
            transformed.origin.t - parameter * transformed.time_per_parameter(),
        )
        .to_observer_frame(self.speed, mode, light_speed);
        Some(Hit::new(point, color, ray, mode, light_speed))
    }
}

pub struct Plane {
    pub normal: Vec3,
    pub constant: f64,
    pub rotation_position: Vec3,
    pub omega1: f64,
    pub omega2: f64,
    pub speed: Vec3,
    pub color: Vec3,
    e2: Vec3,
    e3: Vec3,
}

impl Plane {
    pub fn new(
        normal: Vec3,
        constant: f64,
        rotation_position: Vec3,
        omega1: f64,
        omega2: f64,
        speed: Vec3,
        color: Vec3,
    ) -> Self {
        let mut plane = Self {
            normal,
            constant,
            rotation_position,
            omega1,
            omega2,
            speed,
            color,
            e2: Vec3::default(),
            e3: Vec3::default(),
        };
        plane.refresh();
        plane
    }

    fn refresh(&mut self) {
        self.normal = self.normal.normalized();
        if self.normal.norm_squared() <= f64::EPSILON {
            self.normal = Vec3::new(0.0, 0.0, 1.0);
        }
        (self.e2, self.e3) = plane_basis(self.normal);
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Ray {
        ray.to_object_frame(self.speed, mode, light_speed)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Plane {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = self.transform_ray(ray, mode, light_speed);
        let displacement = transformed.displacement_per_parameter();
        let denominator = transformed.direction.dot(self.normal);
        let displacement_normal = displacement.dot(self.normal);
        if displacement_normal.abs() <= f64::EPSILON {
            return None;
        }
        let parameter =
            (self.constant - transformed.origin.spatial().dot(self.normal)) / displacement_normal;
        if parameter <= 0.0 {
            return None;
        }
        let mut position = transformed.at(parameter);
        let pu = position.dot(self.e2);
        let pv = position.dot(self.e3);
        let pattern = if (2.0 * PI * pu).cos() * (2.0 * PI * pv).sin() > 0.0 {
            0.66
        } else {
            1.0
        };
        let lighting = ((denominator * denominator + 0.1) / 1.1).sqrt();
        let color = self.color * (pattern * lighting);
        position = (position - self.rotation_position)
            .rotate(Vec3::new(self.omega2, 0.0, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.rotation_position;
        let point = Vec4::new(
            position.x,
            position.y,
            position.z,
            transformed.origin.t - parameter * transformed.time_per_parameter(),
        )
        .to_observer_frame(self.speed, mode, light_speed);
        Some(Hit::new(point, color, ray, mode, light_speed))
    }
}

pub struct Rectangle {
    pub position: Vec3,
    pub normal: Vec3,
    pub width: f64,
    pub height: f64,
    pub rotation_position: Vec3,
    pub omega1: f64,
    pub omega2: f64,
    pub speed: Vec3,
    pub color: Vec3,
    e2: Vec3,
    e3: Vec3,
}

impl Rectangle {
    pub fn new(
        position: Vec3,
        normal: Vec3,
        width: f64,
        height: f64,
        rotation_position: Vec3,
        omega1: f64,
        omega2: f64,
        speed: Vec3,
        color: Vec3,
    ) -> Self {
        let mut rectangle = Self {
            position,
            normal,
            width: width.abs(),
            height: height.abs(),
            rotation_position,
            omega1,
            omega2,
            speed,
            color,
            e2: Vec3::default(),
            e3: Vec3::default(),
        };
        rectangle.refresh();
        rectangle
    }

    fn refresh(&mut self) {
        self.normal = self.normal.normalized();
        if self.normal.norm_squared() <= f64::EPSILON {
            self.normal = Vec3::new(0.0, 0.0, 1.0);
        }
        self.width = self.width.abs().max(0.01);
        self.height = self.height.abs().max(0.01);
        (self.e2, self.e3) = plane_basis(self.normal);
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Ray {
        ray.to_object_frame(self.speed, mode, light_speed)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Rectangle {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = self.transform_ray(ray, mode, light_speed);
        let displacement = transformed.displacement_per_parameter();
        let denominator = transformed.direction.dot(self.normal);
        let displacement_normal = displacement.dot(self.normal);
        if displacement_normal.abs() <= f64::EPSILON {
            return None;
        }
        let parameter = (self.position.dot(self.normal)
            - transformed.origin.spatial().dot(self.normal))
            / displacement_normal;
        if parameter <= 0.0 {
            return None;
        }
        let mut position = transformed.at(parameter);
        let pu = (position - self.position).dot(self.e2);
        let pv = (position - self.position).dot(self.e3);
        if pu.abs() > self.width / 2.0 || pv.abs() > self.height / 2.0 {
            return None;
        }

        let pattern = if (2.0 * PI * 4.0 / self.width * pu).cos()
            * (2.0 * PI * 4.0 / self.width * pv).sin()
            > 0.0
        {
            0.66
        } else {
            1.0
        };
        let lighting = ((denominator * denominator + 0.1) / 1.1).sqrt();
        let color = self.color * (pattern * lighting);
        position = (position - self.rotation_position)
            .rotate(Vec3::new(self.omega2, 0.0, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.rotation_position;
        let point = Vec4::new(
            position.x,
            position.y,
            position.z,
            transformed.origin.t - parameter * transformed.time_per_parameter(),
        )
        .to_observer_frame(self.speed, mode, light_speed);
        Some(Hit::new(point, color, ray, mode, light_speed))
    }
}

pub struct Cube {
    pub position: Vec3,
    pub speed: Vec3,
    pub theta: f64,
    pub phi: f64,
    pub size: Vec3,
    pub color: Vec3,
    faces: Vec<Rectangle>,
}

impl Cube {
    pub fn new(position: Vec3, speed: Vec3, theta: f64, phi: f64, size: Vec3, color: Vec3) -> Self {
        let mut cube = Self {
            position,
            speed,
            theta,
            phi,
            size,
            color,
            faces: Vec::new(),
        };
        cube.refresh();
        cube
    }

    fn refresh(&mut self) {
        let position = self.position;
        let speed = self.speed;
        let theta = self.theta;
        let phi = self.phi;
        let size = self.size;
        let color = self.color;
        let (x, y, z) = (size.x, size.y, size.z);
        self.faces = vec![
            Rectangle::new(
                position + Vec3::new(-x / 2.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                y,
                z,
                position,
                theta,
                phi,
                speed,
                color,
            ),
            Rectangle::new(
                position + Vec3::new(0.0, -y / 2.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                x,
                z,
                position,
                theta,
                phi,
                speed,
                color,
            ),
            Rectangle::new(
                position + Vec3::new(0.0, 0.0, -z / 2.0),
                Vec3::new(0.0, 0.0, 1.0),
                x,
                y,
                position,
                theta,
                phi,
                speed,
                color,
            ),
            Rectangle::new(
                position + Vec3::new(x / 2.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                y,
                z,
                position,
                theta,
                phi,
                speed,
                color,
            ),
            Rectangle::new(
                position + Vec3::new(0.0, y / 2.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                x,
                z,
                position,
                theta,
                phi,
                speed,
                color,
            ),
            Rectangle::new(
                position + Vec3::new(0.0, 0.0, z / 2.0),
                Vec3::new(0.0, 0.0, 1.0),
                x,
                y,
                position,
                theta,
                phi,
                speed,
                color,
            ),
        ];
    }
}

impl Hittable for Cube {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        nearest_hit(
            self.faces
                .iter()
                .filter_map(|face| face.hit(ray, mode, light_speed)),
        )
    }
}

pub enum SceneObject {
    Sphere(Sphere),
    Plane(Plane),
    Rectangle(Rectangle),
    Cube(Cube),
}

impl SceneObject {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Sphere(_) => "Sphere",
            Self::Plane(_) => "Plane",
            Self::Rectangle(_) => "Rectangle",
            Self::Cube(_) => "Cube",
        }
    }

    pub fn velocity(&self) -> Vec3 {
        match self {
            Self::Sphere(sphere) => sphere.speed,
            Self::Plane(plane) => plane.speed,
            Self::Rectangle(rectangle) => rectangle.speed,
            Self::Cube(cube) => cube.speed,
        }
    }

    pub fn refresh(&mut self) {
        match self {
            Self::Sphere(sphere) => sphere.radius = sphere.radius.abs().max(0.01),
            Self::Plane(plane) => plane.refresh(),
            Self::Rectangle(rectangle) => rectangle.refresh(),
            Self::Cube(cube) => cube.refresh(),
        }
    }
}

impl Hittable for SceneObject {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        match self {
            Self::Sphere(sphere) => sphere.hit(ray, mode, light_speed),
            Self::Plane(plane) => plane.hit(ray, mode, light_speed),
            Self::Rectangle(rectangle) => rectangle.hit(ray, mode, light_speed),
            Self::Cube(cube) => cube.hit(ray, mode, light_speed),
        }
    }
}

fn plane_basis(normal: Vec3) -> (Vec3, Vec3) {
    if normal.cross(Vec3::new(0.0, 0.0, 1.0)).norm() <= 1.0e-10 {
        (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0))
    } else {
        let e2 = normal.cross(Vec3::new(0.0, 0.0, 1.0)).normalized();
        (e2, e2.cross(normal).normalized())
    }
}

fn nearest_hit(hits: impl Iterator<Item = Hit>) -> Option<Hit> {
    hits.min_by(|left, right| left.distance.total_cmp(&right.distance))
}

pub fn default_scene(light_speed: f64) -> Vec<SceneObject> {
    let c = light_speed;
    vec![
        SceneObject::Cube(Cube::new(
            Vec3::new(3.0, 4.0, 0.0),
            Vec3::new(-0.95 * c, 0.0, 0.0),
            PI / 4.0,
            -PI / 4.0,
            Vec3::new(3.0, 2.0, 3.0),
            Vec3::new(1.0, 0.0, 0.0),
        )),
        SceneObject::Cube(Cube::new(
            Vec3::new(3.0, -4.0, 0.0),
            Vec3::new(-0.95 * c, 0.0, 0.0),
            0.0,
            0.0,
            Vec3::new(3.0, 2.0, 3.0),
            Vec3::new(1.0, 1.0, 0.0),
        )),
        SceneObject::Plane(Plane::new(
            Vec3::new(0.0, 0.0, 1.0),
            0.0,
            Vec3::new(5.0, 0.0, 0.0),
            0.0,
            0.0,
            Vec3::default(),
            Vec3::new(1.0, 1.0, 1.0),
        )),
    ]
}

pub fn render_pixel(
    ray: Ray,
    objects: &[SceneObject],
    mode: PhysicsMode,
    light_speed: f64,
) -> [u8; 4] {
    nearest_hit(
        objects
            .iter()
            .filter_map(|object| object.hit(ray, mode, light_speed)),
    )
    .map_or([0, 0, 0, 255], |hit| hit.color.clamp_color())
}

#[cfg(test)]
mod tests {
    use super::{render_pixel, Hittable, Rectangle, SceneObject, Sphere};
    use crate::math::{PhysicsMode, Ray, Vec3, Vec4, C};

    #[test]
    fn sphere_intersects_forward_ray() {
        let sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 1.0),
            1.0,
            0.0,
            0.0,
            Vec3::default(),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let ray = Ray::new(Vec4::new(0.0, 0.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), C);
        assert!(sphere.hit(ray, PhysicsMode::Relativistic, C).is_some());
    }

    #[test]
    fn galilean_mode_uses_relative_ray_velocity() {
        let sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let ray = Ray::new(Vec4::new(0.0, 0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), C);

        assert!(sphere.hit(ray, PhysicsMode::Galilean, C).is_some());
        assert!(sphere.hit(ray, PhysicsMode::Relativistic, C).is_some());
        assert!(sphere
            .hit(ray, PhysicsMode::RelativisticInstantaneous, C)
            .is_some());
        let pixel = render_pixel(
            ray,
            &[SceneObject::Sphere(sphere)],
            PhysicsMode::Instantaneous,
            C,
        );
        assert!(pixel[0] > 0 && pixel[1] == 0 && pixel[2] == 0);
    }

    #[test]
    fn galilean_modes_use_the_expected_object_position_at_each_ray_time() {
        let sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let ray = Ray::new(Vec4::new(0.0, 0.0, 0.0, 2.0), Vec3::new(1.0, 0.0, 0.0), C);

        let finite_hit = sphere.hit(ray, PhysicsMode::Galilean, C).unwrap();
        let instantaneous_hit = sphere.hit(ray, PhysicsMode::Instantaneous, C).unwrap();

        // Looking backward from t=2, the sphere was at x=6 when the ray reached x=5.
        assert!((finite_hit.distance - 5.0).abs() < 1.0e-10);
        assert!((instantaneous_hit.distance - 6.0).abs() < 1.0e-10);
    }

    #[test]
    fn rotated_rectangle_hit_stays_on_the_original_ray() {
        let rectangle = Rectangle::new(
            Vec3::default(),
            Vec3::new(0.0, 0.0, 1.0),
            100.0,
            100.0,
            Vec3::default(),
            0.7,
            0.6,
            Vec3::default(),
            Vec3::new(1.0, 1.0, 1.0),
        );
        let ray = Ray::new(Vec4::new(1.0, 1.0, 5.0, 0.0), Vec3::new(0.0, 0.0, -1.0), C);
        let transformed = rectangle.transform_ray(ray, PhysicsMode::Instantaneous, C);
        let displacement = transformed.displacement_per_parameter();
        let expected_distance = (rectangle.position.dot(rectangle.normal)
            - transformed.origin.spatial().dot(rectangle.normal))
            / displacement.dot(rectangle.normal);
        let hit = rectangle.hit(ray, PhysicsMode::Instantaneous, C).unwrap();

        assert!(expected_distance > 0.0);
        assert!((hit.distance - expected_distance).abs() < 1.0e-10);
    }

    #[test]
    fn instantaneous_mode_orders_hits_by_spatial_distance() {
        let far_sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::default(),
            Vec3::new(0.0, 1.0, 0.0),
        );
        let near_sphere = Sphere::new(
            Vec3::new(3.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::default(),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);

        assert_eq!(
            render_pixel(
                ray,
                &[
                    SceneObject::Sphere(far_sphere),
                    SceneObject::Sphere(near_sphere),
                ],
                PhysicsMode::Instantaneous,
                C,
            ),
            [255, 0, 0, 255]
        );
    }
}
