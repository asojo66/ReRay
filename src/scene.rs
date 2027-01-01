// The CPU intersection path remains available to unit tests as a reference implementation.
#![cfg_attr(not(test), allow(dead_code))]

use crate::bvh::{self, BvhNode};
use crate::material::Surface;
use crate::math::{PhysicsMode, Ray, Rotation, Vec3, PI};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_SCENE_OBJECTS: usize = 32;

static NEXT_GEOMETRY_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default)]
pub struct MeshTriangle {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    /// Material color, multiplied by the color of the whole mesh.
    pub color: Vec3,
    /// Texture coordinates and smooth normals of each vertex. Zero if the file has none.
    pub uv: [[f64; 2]; 3],
    pub normals: [Vec3; 3],
    /// Index in `MeshObject::surfaces`.
    pub surface: u16,
}

impl MeshTriangle {
    /// Texture coordinates without the whole repetitions that all the vertices share, which
    /// makes them small and positive.
    pub fn local_uv(&self) -> [[f64; 2]; 3] {
        let offset: [f64; 2] = std::array::from_fn(|axis| {
            self.uv
                .iter()
                .map(|uv| uv[axis])
                .fold(f64::INFINITY, f64::min)
                .floor()
        });
        self.uv
            .map(|uv| std::array::from_fn(|axis| uv[axis] - offset[axis]))
    }
}

#[derive(Clone)]
pub struct MeshObject {
    /// File the mesh was imported from.
    pub source: String,
    pub position: Vec3,
    pub speed: Vec3,
    pub omega1: f64,
    pub omega2: f64,
    pub scale: f64,
    pub color: Vec3,
    pub triangles: Vec<MeshTriangle>,
    pub nodes: Vec<BvhNode>,
    /// Materials of the file; there is always one.
    pub surfaces: Vec<Surface>,
    /// Largest texture coordinate once whole repetitions are taken from each triangle, or zero if
    /// the file has none.
    pub uv_extent: f64,
    /// Identifies the immutable geometry so the renderer uploads it only once.
    pub geometry_id: u64,
    local_z: Rotation,
    local_x: Rotation,
}

impl MeshObject {
    pub fn from_triangles(
        source: String,
        position: Vec3,
        triangles: Vec<MeshTriangle>,
        color: Vec3,
    ) -> Result<Self, String> {
        if triangles.is_empty() {
            return Err("The OBJ file contains no triangles".to_owned());
        }
        let mut minimum = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut maximum = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for vertex in triangles
            .iter()
            .flat_map(|triangle| [triangle.a, triangle.b, triangle.c])
        {
            if !vertex.x.is_finite() || !vertex.y.is_finite() || !vertex.z.is_finite() {
                return Err("OBJ contains a non-finite vertex".to_owned());
            }
            minimum.x = minimum.x.min(vertex.x);
            minimum.y = minimum.y.min(vertex.y);
            minimum.z = minimum.z.min(vertex.z);
            maximum.x = maximum.x.max(vertex.x);
            maximum.y = maximum.y.max(vertex.y);
            maximum.z = maximum.z.max(vertex.z);
        }
        let center = (minimum + maximum) * 0.5;
        let extent = (maximum - minimum)
            .x
            .max((maximum - minimum).y)
            .max((maximum - minimum).z);
        if !extent.is_finite() || extent <= f64::EPSILON {
            return Err("OBJ geometry has zero or invalid size".to_owned());
        }
        let normalize = |vertex: Vec3| (vertex - center) * (2.0 / extent);
        let mut triangles: Vec<_> = triangles
            .into_iter()
            .map(|triangle| MeshTriangle {
                a: normalize(triangle.a),
                b: normalize(triangle.b),
                c: normalize(triangle.c),
                ..triangle
            })
            .collect();
        let uv_extent = triangles
            .iter()
            .flat_map(|triangle| triangle.local_uv())
            .flatten()
            .fold(0.0, f64::max);
        let nodes = bvh::build(&mut triangles);
        Ok(Self {
            source,
            position,
            speed: Vec3::default(),
            omega1: 0.0,
            omega2: 0.0,
            scale: 1.0,
            color,
            triangles,
            nodes,
            surfaces: vec![Surface::default()],
            uv_extent,
            geometry_id: NEXT_GEOMETRY_ID.fetch_add(1, Ordering::Relaxed),
            local_z: Rotation::from_axis_angle(Vec3::default()),
            local_x: Rotation::from_axis_angle(Vec3::default()),
        })
    }

    fn refresh(&mut self) {
        self.scale = self.scale.abs().max(0.01);
        self.local_z = Rotation::from_axis_angle(Vec3::new(0.0, 0.0, -self.omega1));
        self.local_x = Rotation::from_axis_angle(Vec3::new(-self.omega2, 0.0, 0.0));
    }
}

impl Hittable for MeshObject {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = ray
            .to_object_frame_about(self.position, self.speed, mode, light_speed)
            .rotate(self.position, self.local_z)
            .rotate(self.position, self.local_x);
        let origin = (transformed.origin.spatial() - self.position) / self.scale;
        let displacement = transformed.displacement_per_parameter() / self.scale;
        self.triangles
            .iter()
            .filter_map(|triangle| {
                let edge1 = triangle.b - triangle.a;
                let edge2 = triangle.c - triangle.a;
                let p = displacement.cross(edge2);
                let determinant = edge1.dot(p);
                if determinant.abs() <= 1.0e-20 {
                    return None;
                }
                let inverse = 1.0 / determinant;
                let from_a = origin - triangle.a;
                let u = from_a.dot(p) * inverse;
                if !(0.0..=1.0).contains(&u) {
                    return None;
                }
                let q = from_a.cross(edge1);
                let v = displacement.dot(q) * inverse;
                if v < 0.0 || u + v > 1.0 {
                    return None;
                }
                let parameter = edge2.dot(q) * inverse;
                if parameter <= 0.0 {
                    return None;
                }
                let normal = edge1.cross(edge2).normalized();
                let projection = normal.dot(transformed.direction);
                let lighting = ((projection * projection + 0.1) / 1.1).sqrt();
                let color = Vec3::new(
                    self.color.x * triangle.color.x,
                    self.color.y * triangle.color.y,
                    self.color.z * triangle.color.z,
                );
                Some(Hit::new(color * lighting, parameter, ray, mode))
            })
            .min_by(|left, right| left.distance.total_cmp(&right.distance))
    }
}

#[derive(Clone, Copy)]
pub struct Hit {
    color: Vec3,
    distance: f64,
}

impl Hit {
    fn new(color: Vec3, parameter: f64, ray: Ray, mode: PhysicsMode) -> Self {
        let distance = parameter
            * if mode.is_instantaneous() {
                1.0
            } else {
                ray.distance_per_parameter()
            };
        Self { color, distance }
    }
}

pub trait Hittable: Sync {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit>;
}

#[derive(Clone)]
#[allow(dead_code)]
pub struct Sphere {
    pub position: Vec3,
    pub radius: f64,
    pub omega1: f64,
    pub omega2: f64,
    pub speed: Vec3,
    pub color: Vec3,
    local_z: Rotation,
    local_x: Rotation,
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
        let mut sphere = Self {
            position,
            radius,
            omega1,
            omega2,
            speed,
            color,
            local_z: Rotation::from_axis_angle(Vec3::default()),
            local_x: Rotation::from_axis_angle(Vec3::default()),
        };
        sphere.refresh();
        sphere
    }

    fn refresh(&mut self) {
        self.radius = self.radius.abs().max(0.01);
        self.local_z = Rotation::from_axis_angle(Vec3::new(0.0, 0.0, -self.omega1));
        self.local_x = Rotation::from_axis_angle(Vec3::new(-self.omega2, 0.0, 0.0));
    }
}

impl Hittable for Sphere {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = ray
            .to_object_frame_about(self.position, self.speed, mode, light_speed)
            .rotate(self.position, self.local_z)
            .rotate(self.position, self.local_x);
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
        let position = transformed.at(parameter);
        let normal = (position - self.position).normalized();
        let theta = normal.z.clamp(-1.0, 1.0).acos();
        let phi = normal.y.atan2(normal.x);
        let projection = normal.dot(direction);
        let lighting = ((projection * projection + 0.1) / 1.1).sqrt();
        let checker = if (6.0 * theta).sin() * (6.0 * phi).cos() > 0.0 {
            1.0
        } else {
            0.6
        };
        let color = self.color * (lighting * checker);

        Some(Hit::new(color, parameter, ray, mode))
    }
}

#[derive(Clone)]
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
    local_z: Rotation,
    local_x: Rotation,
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
            local_z: Rotation::from_axis_angle(Vec3::default()),
            local_x: Rotation::from_axis_angle(Vec3::default()),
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
        self.local_z = Rotation::from_axis_angle(Vec3::new(0.0, 0.0, -self.omega1));
        self.local_x = Rotation::from_axis_angle(Vec3::new(-self.omega2, 0.0, 0.0));
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Ray {
        ray.to_object_frame_about(self.anchor(), self.speed, mode, light_speed)
            .rotate(self.rotation_position, self.local_z)
            .rotate(self.rotation_position, self.local_x)
    }
}

impl Plane {
    /// The point of the plane nearest to the rotation pivot.
    fn anchor(&self) -> Vec3 {
        let distance = self.constant - self.rotation_position.dot(self.normal);
        rotate_about_pivot(
            self.rotation_position + self.normal * distance,
            self.rotation_position,
            self.omega1,
            self.omega2,
        )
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
        let position = transformed.at(parameter);
        let pu = position.dot(self.e2);
        let pv = position.dot(self.e3);
        let pattern = if (2.0 * PI * pu).cos() * (2.0 * PI * pv).sin() > 0.0 {
            0.66
        } else {
            1.0
        };
        let lighting = ((denominator * denominator + 0.1) / 1.1).sqrt();
        let color = self.color * (pattern * lighting);
        Some(Hit::new(color, parameter, ray, mode))
    }
}

#[derive(Clone)]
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
    local_z: Rotation,
    local_x: Rotation,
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
            local_z: Rotation::from_axis_angle(Vec3::default()),
            local_x: Rotation::from_axis_angle(Vec3::default()),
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
        self.local_z = Rotation::from_axis_angle(Vec3::new(0.0, 0.0, -self.omega1));
        self.local_x = Rotation::from_axis_angle(Vec3::new(-self.omega2, 0.0, 0.0));
    }

    fn transform_ray(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Ray {
        ray.to_object_frame_about(self.anchor(), self.speed, mode, light_speed)
            .rotate(self.rotation_position, self.local_z)
            .rotate(self.rotation_position, self.local_x)
    }
}

impl Rectangle {
    /// The center of the rectangle once rotated.
    fn anchor(&self) -> Vec3 {
        rotate_about_pivot(
            self.position,
            self.rotation_position,
            self.omega1,
            self.omega2,
        )
    }
}

impl Hittable for Rectangle {
    fn hit(&self, ray: Ray, mode: PhysicsMode, light_speed: f64) -> Option<Hit> {
        let transformed = self.transform_ray(ray, mode, light_speed);
        self.hit_transformed(transformed, ray, mode)
    }
}

impl Rectangle {
    fn hit_transformed(&self, transformed: Ray, ray: Ray, mode: PhysicsMode) -> Option<Hit> {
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
        let position = transformed.at(parameter);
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
        Some(Hit::new(color, parameter, ray, mode))
    }
}

#[derive(Clone)]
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
        let first_face = self.faces.first()?;
        let transformed = ray
            .to_object_frame_about(self.position, self.speed, mode, light_speed)
            .rotate(self.position, first_face.local_z)
            .rotate(self.position, first_face.local_x);
        nearest_hit(
            self.faces
                .iter()
                .filter_map(|face| face.hit_transformed(transformed, ray, mode)),
        )
    }
}

#[derive(Clone)]
pub enum SceneObject {
    Sphere(Sphere),
    Plane(Plane),
    Rectangle(Rectangle),
    Cube(Cube),
    Mesh(MeshObject),
}

impl SceneObject {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Sphere(_) => "Sphere",
            Self::Plane(_) => "Plane",
            Self::Rectangle(_) => "Rectangle",
            Self::Cube(_) => "Cube",
            Self::Mesh(_) => "Mesh",
        }
    }

    /// Rotation angles in radians: around Z and around X, which is applied first.
    pub fn rotation(&self) -> (f64, f64) {
        match self {
            Self::Sphere(sphere) => (sphere.omega1, sphere.omega2),
            Self::Plane(plane) => (plane.omega1, plane.omega2),
            Self::Rectangle(rectangle) => (rectangle.omega1, rectangle.omega2),
            Self::Cube(cube) => (cube.theta, cube.phi),
            Self::Mesh(mesh) => (mesh.omega1, mesh.omega2),
        }
    }

    pub fn color(&self) -> Vec3 {
        match self {
            Self::Sphere(sphere) => sphere.color,
            Self::Plane(plane) => plane.color,
            Self::Rectangle(rectangle) => rectangle.color,
            Self::Cube(cube) => cube.color,
            Self::Mesh(mesh) => mesh.color,
        }
    }

    pub fn velocity(&self) -> Vec3 {
        match self {
            Self::Sphere(sphere) => sphere.speed,
            Self::Plane(plane) => plane.speed,
            Self::Rectangle(rectangle) => rectangle.speed,
            Self::Cube(cube) => cube.speed,
            Self::Mesh(mesh) => mesh.speed,
        }
    }

    /// Point that is at its configured place at `t = 0` in every mode.
    pub fn anchor(&self) -> Vec3 {
        match self {
            Self::Sphere(sphere) => sphere.position,
            Self::Plane(plane) => plane.anchor(),
            Self::Rectangle(rectangle) => rectangle.anchor(),
            Self::Cube(cube) => cube.position,
            Self::Mesh(mesh) => mesh.position,
        }
    }

    /// Radius of a sphere around the anchor that holds the object at rest. Planes have none.
    pub fn bounding_radius(&self) -> Option<f64> {
        match self {
            Self::Sphere(sphere) => Some(sphere.radius),
            Self::Plane(_) => None,
            Self::Rectangle(rectangle) => Some(rectangle.width.hypot(rectangle.height) / 2.0),
            Self::Cube(cube) => Some(cube.size.norm() / 2.0),
            // The vertices of a mesh go from -1 to 1 on its longest side.
            Self::Mesh(mesh) => Some(mesh.scale * 3.0_f64.sqrt()),
        }
    }

    pub fn center_at_time(&self, mode: PhysicsMode, light_speed: f64, time: f64) -> Option<Vec3> {
        if matches!(self, Self::Plane(_)) || !self.is_valid_for_mode(mode, light_speed) {
            return None;
        }
        Some(self.anchor() + self.velocity() * time)
    }

    pub fn is_valid_for_mode(&self, mode: PhysicsMode, light_speed: f64) -> bool {
        if matches!(
            mode,
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous
        ) {
            let speed = self.velocity().norm();
            return speed.is_finite() && speed < light_speed;
        }
        true
    }

    pub fn refresh(&mut self) {
        match self {
            Self::Sphere(sphere) => sphere.refresh(),
            Self::Plane(plane) => plane.refresh(),
            Self::Rectangle(rectangle) => rectangle.refresh(),
            Self::Cube(cube) => cube.refresh(),
            Self::Mesh(mesh) => mesh.refresh(),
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
            Self::Mesh(mesh) => mesh.hit(ray, mode, light_speed),
        }
    }
}

/// Inverse of the rotations applied to rays: first around X, then around Z.
fn rotate_about_pivot(point: Vec3, pivot: Vec3, omega1: f64, omega2: f64) -> Vec3 {
    (point - pivot)
        .rotate(Vec3::new(omega2, 0.0, 0.0))
        .rotate(Vec3::new(0.0, 0.0, omega1))
        + pivot
}

fn plane_basis(normal: Vec3) -> (Vec3, Vec3) {
    let horizontal = normal.cross(Vec3::new(0.0, 0.0, 1.0));
    let e2 = if horizontal.norm() <= 1.0e-10 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        horizontal.normalized()
    };
    (e2, e2.cross(normal).normalized())
}

fn nearest_hit(hits: impl Iterator<Item = Hit>) -> Option<Hit> {
    hits.min_by(|left, right| left.distance.total_cmp(&right.distance))
}

pub fn default_scene(light_speed: f64) -> Vec<SceneObject> {
    let c = light_speed;
    let velocity_angle = -110.0 * PI / 180.0;
    let superluminal_velocity = Vec3::new(
        2.0 * c * velocity_angle.cos(),
        2.0 * c * velocity_angle.sin(),
        0.0,
    );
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
        SceneObject::Sphere(Sphere::new(
            Vec3::new(0.0, -10.0, 1.0) + superluminal_velocity,
            0.75,
            0.0,
            0.0,
            superluminal_velocity,
            Vec3::new(0.1, 0.8, 1.0),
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
            .filter(|object| object.is_valid_for_mode(mode, light_speed))
            .filter_map(|object| object.hit(ray, mode, light_speed)),
    )
    .map_or([0, 0, 0, 255], |hit| hit.color.clamp_color())
}

#[cfg(test)]
mod tests {
    use super::{
        default_scene, render_pixel, Cube, Hittable, MeshObject, MeshTriangle, Plane, Rectangle,
        SceneObject, Sphere,
    };
    use crate::math::{Camera, PhysicsMode, Ray, Vec3, Vec4, C};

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
    fn mesh_triangle_intersects_forward_ray() {
        let mesh = MeshObject::from_triangles(
            "triangle".to_owned(),
            Vec3::default(),
            vec![MeshTriangle {
                a: Vec3::new(-1.0, -1.0, 0.0),
                b: Vec3::new(1.0, -1.0, 0.0),
                c: Vec3::new(0.0, 1.0, 0.0),
                color: Vec3::new(1.0, 1.0, 1.0),
                ..Default::default()
            }],
            Vec3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        let ray = Ray::new(Vec4::new(0.0, 0.0, 3.0, 0.0), Vec3::new(0.0, 0.0, -1.0), C);

        assert!(mesh.hit(ray, PhysicsMode::Instantaneous, C).is_some());
    }

    #[test]
    fn mesh_object_accepts_more_than_256_triangles() {
        let triangles = (0..300)
            .map(|index| {
                let x = index as f64;
                MeshTriangle {
                    a: Vec3::new(x, 0.0, 0.0),
                    b: Vec3::new(x + 0.5, 0.0, 0.0),
                    c: Vec3::new(x, 0.5, 0.0),
                    color: Vec3::new(1.0, 1.0, 1.0),
                    ..Default::default()
                }
            })
            .collect();
        let mesh = MeshObject::from_triangles(
            "large-mesh".to_owned(),
            Vec3::default(),
            triangles,
            Vec3::new(0.7, 0.8, 0.9),
        )
        .unwrap();

        assert_eq!(mesh.triangles.len(), 300);
    }

    #[test]
    fn galilean_center_tracks_its_observation_time() {
        let sphere = SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 2.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(1.0, -0.5, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ));

        let center = sphere
            .center_at_time(PhysicsMode::Galilean, C, 2.0)
            .unwrap();
        assert!((center - Vec3::new(7.0, 1.0, 0.0)).norm() < 1.0e-10);
    }

    #[test]
    fn lorentz_center_starts_at_the_configured_position() {
        let sphere = SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 2.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ));

        let center = sphere
            .center_at_time(PhysicsMode::Relativistic, C, 2.0)
            .unwrap();
        assert!((center - Vec3::new(11.0, 2.0, 0.0)).norm() < 1.0e-10);
    }

    #[test]
    fn lorentz_objects_contract_around_their_configured_position() {
        let speed = Vec3::new(4.0, 0.0, 0.0);
        let half_length = 0.6; // gamma = 5/3 at 0.8c, for a rest half-length of 1.
        let sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            speed,
            Vec3::new(1.0, 0.0, 0.0),
        );
        let cube = Cube::new(
            Vec3::new(5.0, 0.0, 0.0),
            speed,
            0.0,
            0.0,
            Vec3::new(2.0, 2.0, 2.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        for (origin, direction) in [(0.0, 1.0), (10.0, -1.0)] {
            let ray = Ray::new(
                Vec4::new(origin, 0.1, 0.1, 0.0),
                Vec3::new(direction, 0.0, 0.0),
                C,
            );
            let mode = PhysicsMode::RelativisticInstantaneous;
            let cube_hit = cube.hit(ray, mode, C).unwrap();
            let sphere_hit = sphere.hit(ray, mode, C).unwrap();
            assert!((cube_hit.distance - (5.0 - half_length)).abs() < 1.0e-10);
            let sphere_half = half_length * 0.98_f64.sqrt();
            assert!((sphere_hit.distance - (5.0 - sphere_half)).abs() < 1.0e-10);
        }
    }

    #[test]
    fn pivoted_rectangles_and_planes_keep_their_place_in_lorentz_modes() {
        let pivot = Vec3::new(4.0, 0.0, 0.0);
        let normal = Vec3::new(0.0, 0.0, 1.0);
        let speed = Vec3::new(1.0, 3.0, 2.0);
        let white = Vec3::new(1.0, 1.0, 1.0);
        let rectangle = Rectangle::new(
            Vec3::new(5.0, 2.0, 1.0),
            normal,
            2.0,
            2.0,
            pivot,
            0.7,
            0.6,
            speed,
            white,
        );
        let plane = Plane::new(normal, 1.0, pivot, 0.7, 0.6, speed, white);
        for object in [SceneObject::Rectangle(rectangle), SceneObject::Plane(plane)] {
            let anchor = object.anchor();
            let ray = Ray::new(Vec4::default(), anchor, C);
            for mode in [
                PhysicsMode::Instantaneous,
                PhysicsMode::RelativisticInstantaneous,
            ] {
                let hit = object.hit(ray, mode, C).unwrap();
                assert!((hit.distance - anchor.norm()).abs() < 1.0e-10);
            }
        }
    }

    #[test]
    fn center_follows_a_rotation_around_an_external_pivot() {
        let rectangle = Rectangle::new(
            Vec3::new(5.0, 2.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
            2.0,
            2.0,
            Vec3::new(4.0, 0.0, 0.0),
            0.7,
            0.6,
            Vec3::default(),
            Vec3::new(1.0, 1.0, 1.0),
        );
        let object = SceneObject::Rectangle(rectangle);
        let center = object
            .center_at_time(PhysicsMode::Instantaneous, C, 0.0)
            .unwrap();
        let SceneObject::Rectangle(rectangle) = object else {
            unreachable!()
        };
        let ray = Ray::new(Vec4::default(), center, C);
        let transformed = rectangle.transform_ray(ray, PhysicsMode::Instantaneous, C);

        assert!((transformed.at(center.norm()) - rectangle.position).norm() < 1.0e-10);
    }

    #[test]
    fn center_delay_places_finite_rays_at_the_instantaneous_center() {
        let camera_position = Vec3::new(0.0, 0.0, 0.0);
        let observation_time = 2.0;
        for mode in [PhysicsMode::Galilean, PhysicsMode::Relativistic] {
            let object = SceneObject::Sphere(Sphere::new(
                Vec3::new(5.0, 1.0, 0.0),
                1.0,
                0.0,
                0.0,
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
            ));
            let rest_center = match &object {
                SceneObject::Sphere(sphere) => sphere.position,
                _ => unreachable!(),
            };
            let center = object.center_at_time(mode, C, observation_time).unwrap();
            let to_center = center - camera_position;
            let distance = to_center.norm();
            let ray_speed = C;
            let ray = Ray::new(
                Vec4::new(
                    camera_position.x,
                    camera_position.y,
                    camera_position.z,
                    observation_time + distance / ray_speed,
                ),
                to_center,
                ray_speed,
            );
            let object_ray = ray.to_object_frame_about(object.anchor(), object.velocity(), mode, C);
            let hit_at_center = object_ray.at(distance / ray_speed);

            assert!((hit_at_center - rest_center).norm() < 1.0e-10);
        }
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
    fn superluminal_galilean_motion_produces_two_finite_speed_images() {
        let ray_speed = 5.0;
        let velocity = Vec3::new(10.0, 0.0, 0.0);
        let angle = 20.0_f64.to_radians();
        let direction_for = |angle: f64, branch: f64| {
            let object_direction = Vec3::new(angle.cos(), angle.sin(), 0.0);
            let projected_velocity = velocity.dot(object_direction);
            let discriminant = ray_speed * ray_speed - velocity.norm_squared()
                + projected_velocity * projected_velocity;
            let distance = projected_velocity + branch * discriminant.sqrt();
            Ray::new(
                Vec4::default(),
                (object_direction * distance - velocity) / ray_speed,
                ray_speed,
            )
        };
        let directions = [-1.0, 1.0].map(|branch| direction_for(angle, branch).direction);
        assert!(directions[0].dot(directions[1]) < 0.0);

        let sphere = Sphere::new(
            Vec3::new(angle.cos() * 10.0, angle.sin() * 10.0, 0.0),
            1.0,
            0.0,
            0.0,
            velocity,
            Vec3::new(1.0, 0.0, 0.0),
        );
        let angular_step = 0.01;
        let temporal_slopes = [-1.0, 1.0].map(|branch| {
            let before = sphere
                .hit(
                    direction_for(angle - angular_step, branch),
                    PhysicsMode::Galilean,
                    C,
                )
                .unwrap()
                .distance;
            let after = sphere
                .hit(
                    direction_for(angle + angular_step, branch),
                    PhysicsMode::Galilean,
                    C,
                )
                .unwrap()
                .distance;
            after - before
        });
        assert!(temporal_slopes[0] * temporal_slopes[1] < 0.0);

        let objects = [SceneObject::Sphere(sphere)];
        let finite_images = directions.map(|direction| {
            render_pixel(
                Ray::new(Vec4::default(), direction, ray_speed),
                &objects,
                PhysicsMode::Galilean,
                C,
            )
        });
        let instantaneous_images = directions.map(|direction| {
            render_pixel(
                Ray::new(Vec4::default(), direction, ray_speed),
                &objects,
                PhysicsMode::Instantaneous,
                C,
            )
        });

        assert_ne!(finite_images[0], [0, 0, 0, 255]);
        assert_eq!(finite_images[0], finite_images[1]);
        assert_eq!(instantaneous_images, [[0, 0, 0, 255]; 2]);
    }

    #[test]
    fn default_scene_superluminal_sphere_is_visible_on_both_image_branches() {
        let objects = default_scene(C);
        let sphere = objects
            .iter()
            .find_map(|object| match object {
                SceneObject::Sphere(sphere) if sphere.speed.norm() > C => Some(sphere),
                _ => None,
            })
            .expect("default scene should include a superluminal sphere");
        let camera_position = Vec3::new(0.0, 0.0, 1.0);
        let observation_time = -1.0;
        let velocity = sphere.speed;
        let object_direction =
            (sphere.position - (camera_position - velocity * observation_time)).normalized();
        let projected_velocity = velocity.dot(object_direction);
        let discriminant =
            C * C - velocity.norm_squared() + projected_velocity * projected_velocity;
        let directions = [-1.0, 1.0].map(|branch| {
            let distance = projected_velocity + branch * discriminant.sqrt();
            (object_direction * distance - velocity) / C
        });
        let camera = Camera::new(
            camera_position,
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            120.0,
            240,
            560.0 / 240.0,
        );

        for direction in directions {
            let view = camera.view_coordinates(direction);
            let ray = Ray::new(
                Vec4::new(
                    camera_position.x,
                    camera_position.y,
                    camera_position.z,
                    observation_time,
                ),
                direction,
                C,
            );
            assert!(view.z > 0.0);
            assert!(view.x.abs() < view.z * (120.0_f64.to_radians() / 2.0).tan());
            let sphere_hit = sphere.hit(ray, PhysicsMode::Galilean, C).unwrap();
            assert_eq!(
                render_pixel(ray, &objects, PhysicsMode::Galilean, C),
                sphere_hit.color.clamp_color()
            );
        }
    }

    #[test]
    fn lorentz_reference_render_ignores_superluminal_objects() {
        let sphere = Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(2.0 * C, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let objects = [SceneObject::Sphere(sphere)];
        let ray = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C);

        assert_ne!(
            render_pixel(ray, &objects, PhysicsMode::Galilean, C),
            [0, 0, 0, 255]
        );
        assert_eq!(
            render_pixel(ray, &objects, PhysicsMode::Relativistic, C),
            [0, 0, 0, 255]
        );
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
