use crate::math::{PhysicsMode, Ray, Vec3, Vec4, C, PI};

#[derive(Clone, Copy)]
pub struct Hit {
    color: Vec3,
    distance: f64,
}

impl Hit {
    fn new(point: Vec4, color: Vec3, ray: Ray, mode: PhysicsMode) -> Self {
        let distance = if mode.is_instantaneous() {
            (point.spatial() - ray.origin.spatial()).dot(ray.direction)
        } else {
            (ray.origin.t - point.t) * C
        };
        Self { color, distance }
    }
}

pub trait Hittable: Sync {
    fn hit(&self, ray: Ray, mode: PhysicsMode) -> Option<Hit>;
}

#[allow(dead_code)]
pub struct Sphere {
    position: Vec3,
    radius: f64,
    omega1: f64,
    omega2: f64,
    speed: Vec3,
    color: Vec3,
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
    fn hit(&self, ray: Ray, mode: PhysicsMode) -> Option<Hit> {
        let transformed = ray
            .to_object_frame(self.speed, mode)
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
        .to_observer_frame(self.speed, mode);
        Some(Hit::new(point, color, ray, mode))
    }
}

pub struct Plane {
    normal: Vec3,
    constant: f64,
    rotation_position: Vec3,
    omega1: f64,
    omega2: f64,
    speed: Vec3,
    color: Vec3,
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
        let normal = normal.normalized();
        let (e2, e3) = plane_basis(normal);
        Self {
            normal,
            constant,
            rotation_position,
            omega1,
            omega2,
            speed,
            color,
            e2,
            e3,
        }
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode) -> Ray {
        ray.to_object_frame(self.speed, mode)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Plane {
    fn hit(&self, ray: Ray, mode: PhysicsMode) -> Option<Hit> {
        let transformed = self.transform_ray(ray, mode);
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
        .to_observer_frame(self.speed, mode);
        Some(Hit::new(point, color, ray, mode))
    }
}

pub struct Rectangle {
    position: Vec3,
    normal: Vec3,
    width: f64,
    height: f64,
    rotation_position: Vec3,
    omega1: f64,
    omega2: f64,
    speed: Vec3,
    color: Vec3,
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
        let normal = normal.normalized();
        let (e2, e3) = plane_basis(normal);
        Self {
            position,
            normal,
            width: width.abs(),
            height: height.abs(),
            rotation_position,
            omega1,
            omega2,
            speed,
            color,
            e2,
            e3,
        }
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode) -> Ray {
        ray.to_object_frame(self.speed, mode)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Rectangle {
    fn hit(&self, ray: Ray, mode: PhysicsMode) -> Option<Hit> {
        let transformed = self.transform_ray(ray, mode);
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
        .to_observer_frame(self.speed, mode);
        Some(Hit::new(point, color, ray, mode))
    }
}

pub struct Cube {
    faces: Vec<Rectangle>,
}

impl Cube {
    pub fn new(position: Vec3, speed: Vec3, theta: f64, phi: f64, size: Vec3, color: Vec3) -> Self {
        let (x, y, z) = (size.x, size.y, size.z);
        let faces = vec![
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
        Self { faces }
    }
}

impl Hittable for Cube {
    fn hit(&self, ray: Ray, mode: PhysicsMode) -> Option<Hit> {
        nearest_hit(self.faces.iter().filter_map(|face| face.hit(ray, mode)))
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

pub fn default_scene() -> Vec<Box<dyn Hittable>> {
    let c = C;
    vec![
        Box::new(Cube::new(
            Vec3::new(3.0, 4.0, 0.0),
            Vec3::new(-0.95 * c, 0.0, 0.0),
            PI / 4.0,
            -PI / 4.0,
            Vec3::new(3.0, 2.0, 3.0),
            Vec3::new(1.0, 0.0, 0.0),
        )),
        Box::new(Cube::new(
            Vec3::new(3.0, -4.0, 0.0),
            Vec3::new(-0.95 * c, 0.0, 0.0),
            0.0,
            0.0,
            Vec3::new(3.0, 2.0, 3.0),
            Vec3::new(1.0, 1.0, 0.0),
        )),
        Box::new(Plane::new(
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

pub fn render_pixel(ray: Ray, objects: &[Box<dyn Hittable>], mode: PhysicsMode) -> [u8; 4] {
    nearest_hit(objects.iter().filter_map(|object| object.hit(ray, mode)))
        .map_or([0, 0, 0, 255], |hit| hit.color.clamp_color())
}

#[cfg(test)]
mod tests {
    use super::{render_pixel, Hittable, Rectangle, Sphere};
    use crate::math::{PhysicsMode, Ray, Vec3, Vec4};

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
        let ray = Ray::new(Vec4::new(0.0, 0.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert!(sphere.hit(ray, PhysicsMode::Relativistic).is_some());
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
        let ray = Ray::new(Vec4::new(0.0, 0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));

        assert!(sphere.hit(ray, PhysicsMode::Galilean).is_some());
        assert!(sphere.hit(ray, PhysicsMode::Relativistic).is_some());
        assert!(sphere
            .hit(ray, PhysicsMode::RelativisticInstantaneous)
            .is_some());
        let pixel = render_pixel(ray, &[Box::new(sphere)], PhysicsMode::Instantaneous);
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
        let ray = Ray::new(Vec4::new(0.0, 0.0, 0.0, 2.0), Vec3::new(1.0, 0.0, 0.0));

        let finite_hit = sphere.hit(ray, PhysicsMode::Galilean).unwrap();
        let instantaneous_hit = sphere.hit(ray, PhysicsMode::Instantaneous).unwrap();

        // The moving sphere's center is at x=6 at t=1 and x=7 at emission time t=2.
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
        let ray = Ray::new(Vec4::new(1.0, 1.0, 5.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
        let transformed = rectangle.transform_ray(ray, PhysicsMode::Instantaneous);
        let displacement = transformed.displacement_per_parameter();
        let expected_distance = (rectangle.position.dot(rectangle.normal)
            - transformed.origin.spatial().dot(rectangle.normal))
            / displacement.dot(rectangle.normal);
        let hit = rectangle.hit(ray, PhysicsMode::Instantaneous).unwrap();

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
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0));

        assert_eq!(
            render_pixel(
                ray,
                &[Box::new(far_sphere), Box::new(near_sphere)],
                PhysicsMode::Instantaneous,
            ),
            [255, 0, 0, 255]
        );
    }
}
