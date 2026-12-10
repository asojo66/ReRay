use crate::math::{Ray, Vec3, Vec4, C, PI};

#[derive(Clone, Copy)]
pub struct Hit {
    point: Vec4,
    color: Vec3,
}

pub trait Hittable: Sync {
    fn hit(&self, ray: Ray) -> Option<Hit>;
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
    fn hit(&self, ray: Ray) -> Option<Hit> {
        let transformed = ray
            .lorentz_boost(self.speed)
            .rotate(self.position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.position, Vec3::new(-self.omega2, 0.0, 0.0));
        let direction = transformed.direction;
        let delta = transformed.origin.spatial() - self.position;
        let k2 = 2.0 * direction.dot(delta);
        let k3 = delta.norm_squared() - self.radius * self.radius;
        let discriminant = k2 * k2 - 4.0 * k3;
        if discriminant < 0.0 {
            return None;
        }

        let root = discriminant.sqrt();
        let t1 = (-k2 + root) / (2.0 * C);
        let t2 = (-k2 - root) / (2.0 * C);
        if t1 < 0.0 {
            return None;
        }
        let parameter = if t2 < 0.0 { t2 } else { t1.min(t2) };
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
            .rotate(Vec3::new(0.0, self.omega2, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.position;
        Some(Hit {
            point: Vec4::new(
                position.x,
                position.y,
                position.z,
                transformed.origin.t - parameter,
            )
            .lorentz(-self.speed),
            color,
        })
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

    fn transform_ray(&self, ray: Ray) -> Ray {
        ray.lorentz_boost(self.speed)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Plane {
    fn hit(&self, ray: Ray) -> Option<Hit> {
        let transformed = self.transform_ray(ray);
        let denominator = transformed.direction.dot(self.normal);
        if denominator.abs() <= f64::EPSILON {
            return None;
        }
        let parameter =
            (self.constant - transformed.origin.spatial().dot(self.normal)) / denominator;
        if parameter <= 0.0 {
            return None;
        }
        let mut position = transformed.at(parameter / C);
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
            .rotate(Vec3::new(0.0, self.omega2, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.rotation_position;
        Some(Hit {
            point: Vec4::new(
                position.x,
                position.y,
                position.z,
                transformed.origin.t - parameter / C,
            )
            .lorentz(-self.speed),
            color,
        })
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

    fn transform_ray(&self, ray: Ray) -> Ray {
        ray.lorentz_boost(self.speed)
            .rotate(self.rotation_position, Vec3::new(0.0, 0.0, -self.omega1))
            .rotate(self.rotation_position, Vec3::new(-self.omega2, 0.0, 0.0))
    }
}

impl Hittable for Rectangle {
    fn hit(&self, ray: Ray) -> Option<Hit> {
        let transformed = self.transform_ray(ray);
        let denominator = transformed.direction.dot(self.normal);
        if denominator.abs() <= f64::EPSILON {
            return None;
        }
        let parameter = (self.position.dot(self.normal)
            - transformed.origin.spatial().dot(self.normal))
            / denominator;
        if parameter <= 0.0 {
            return None;
        }
        let mut position = transformed.at(parameter / C);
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
            .rotate(Vec3::new(0.0, self.omega2, 0.0))
            .rotate(Vec3::new(0.0, 0.0, self.omega1))
            + self.rotation_position;
        Some(Hit {
            point: Vec4::new(
                position.x,
                position.y,
                position.z,
                transformed.origin.t - parameter / C,
            )
            .lorentz(-self.speed),
            color,
        })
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
    fn hit(&self, ray: Ray) -> Option<Hit> {
        nearest_hit(self.faces.iter().filter_map(|face| face.hit(ray)))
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
    hits.min_by(|left, right| (-left.point.t).total_cmp(&(-right.point.t)))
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

pub fn render_pixel(ray: Ray, objects: &[Box<dyn Hittable>]) -> [u8; 4] {
    nearest_hit(objects.iter().filter_map(|object| object.hit(ray)))
        .map_or([0, 0, 0, 255], |hit| hit.color.clamp_color())
}

#[cfg(test)]
mod tests {
    use super::{Hittable, Sphere};
    use crate::math::{Ray, Vec3, Vec4};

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
        assert!(sphere.hit(ray).is_some());
    }
}
