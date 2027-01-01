//! Scenes as TOML files: saving, loading, and the built-in examples. See `docs/scene-format.md`.

use crate::camera_path::{direction, PathPoint};
use crate::gpu::SkyboxMode;
use crate::material::{Material, MAX_EMISSION};
use crate::math::{Camera, PhysicsMode, Vec3, C};
use crate::obj::load_obj_mesh;
use crate::scene::{default_scene, Cube, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS};
use crate::spectrum::{DopplerMode, Sun, WHITE_TEMPERATURE};
use crate::textures::BUILT_IN_TEXTURES;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

const FORMAT_VERSION: u32 = 1;

pub const LIGHT_SPEED_RANGE: RangeInclusive<f64> = 1.0..=20.0;
pub const RAY_SPEED_RANGE: RangeInclusive<f64> = 0.1..=20.0;
pub const FOV_RANGE: RangeInclusive<f64> = 20.0..=170.0;
pub const SUN_TEMPERATURE_RANGE: RangeInclusive<f64> = 1000.0..=20000.0;
pub const EXPOSURE_RANGE: RangeInclusive<f64> = -10.0..=10.0;
pub const AMBIENT_RANGE: RangeInclusive<f64> = 0.0..=1.0;
pub const TEXTURE_SIZE_RANGE: RangeInclusive<f64> = 0.01..=1000.0;
pub const PLAYBACK_SPEED_RANGE: RangeInclusive<f64> = 0.05..=4.0;

/// Scenes shipped inside the executable, by topic.
pub const EXAMPLES: [(&str, &[&str]); 3] = [
    (
        "Relativity",
        &[
            include_str!("../scenes/terrell-rotation.toml"),
            include_str!("../scenes/ladder-paradox.toml"),
            include_str!("../scenes/doppler-spheres.toml"),
            include_str!("../scenes/car-race.toml"),
            include_str!("../scenes/relativistic-avenue.toml"),
            include_str!("../scenes/faster-than-light.toml"),
        ],
    ),
    (
        "The camera moves by itself",
        &[
            include_str!("../scenes/avenue-ride.toml"),
            include_str!("../scenes/planet-flyby.toml"),
            include_str!("../scenes/particle-beams.toml"),
            include_str!("../scenes/night-train.toml"),
            include_str!("../scenes/gallery.toml"),
        ],
    ),
    (
        "Light and materials",
        &[
            include_str!("../scenes/materials.toml"),
            include_str!("../scenes/speeding-mirror.toml"),
            include_str!("../scenes/hall-of-mirrors.toml"),
            include_str!("../scenes/passing-lamp.toml"),
        ],
    ),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    pub position: [f64; 3],
    /// Degrees from +X towards +Y.
    pub azimuth: f64,
    /// Degrees above the horizon.
    pub elevation: f64,
    /// Full horizontal field of view in degrees.
    pub fov: f64,
    /// Point that the camera looks at all along the path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look_at: Option<[f64; 3]>,
    /// Points that the camera goes through by itself, in order of time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<PathPoint>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 1.0],
            azimuth: 0.0,
            elevation: 0.0,
            fov: 120.0,
            look_at: None,
            path: Vec::new(),
        }
    }
}

impl View {
    pub fn from_camera(camera: &Camera) -> Self {
        let forward = camera.forward();
        Self {
            position: to_array(camera.position()),
            azimuth: tidy(forward.y.atan2(forward.x).to_degrees()),
            elevation: tidy(forward.z.clamp(-1.0, 1.0).asin().to_degrees()),
            fov: tidy(camera.fov),
            ..Self::default()
        }
    }

    /// Changes the initial view and keeps the path.
    pub fn start_from(&mut self, camera: &Camera) {
        *self = Self {
            look_at: self.look_at,
            path: std::mem::take(&mut self.path),
            ..Self::from_camera(camera)
        };
    }

    /// Makes the path go through a camera at a moment, replacing the point that it may have there.
    pub fn add_point(&mut self, time: f64, camera: &Camera) {
        const SAME_TIME: f64 = 0.005;
        let Self {
            position,
            azimuth,
            elevation,
            fov,
            ..
        } = Self::from_camera(camera);
        self.path
            .retain(|point| (point.time - time).abs() >= SAME_TIME);
        let index = self.path.partition_point(|point| point.time < time);
        let point = PathPoint {
            time: tidy(time),
            position,
            azimuth,
            elevation,
            fov: (fov != self.fov).then_some(fov),
        };
        self.path.insert(index, point);
    }

    pub fn camera(&self, width: usize, height: usize) -> Camera {
        Camera::new(
            to_vector(self.position),
            direction(self.azimuth, self.elevation),
            0.0,
            self.fov,
            height.max(1),
            width.max(1) as f64 / height.max(1) as f64,
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Physics {
    pub mode: PhysicsMode,
    pub light_speed: f64,
    /// Speed of light rays in the Galilean finite-speed mode.
    pub ray_speed: f64,
    pub center_delay: bool,
    pub camera_velocity: bool,
}

impl Default for Physics {
    fn default() -> Self {
        Self {
            mode: PhysicsMode::Instantaneous,
            light_speed: C,
            ray_speed: C,
            center_delay: false,
            camera_velocity: false,
        }
    }
}

impl Physics {
    /// Speed of the rays in the current mode.
    pub fn effective_ray_speed(&self) -> f64 {
        if self.mode == PhysicsMode::Relativistic {
            self.light_speed
        } else {
            self.ray_speed
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeline {
    pub start: f64,
    pub end: f64,
    pub current: f64,
    pub speed: f64,
    /// Start playing when the scene is opened.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub playing: bool,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            start: -1.0,
            end: 3.0,
            current: -1.0,
            speed: 1.0,
            playing: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Light {
    pub doppler: DopplerMode,
    /// Exposure in stops, used with beaming and with sunlight.
    pub exposure: f64,
    /// Light that reaches every surface from all sides, relative to the sun.
    pub ambient: f64,
    pub sun_temperature: f64,
    pub sun_azimuth: f64,
    pub sun_elevation: f64,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            doppler: DopplerMode::Off,
            exposure: 0.0,
            ambient: 0.12,
            sun_temperature: WHITE_TEMPERATURE,
            // Behind the initial camera, so the visible faces are the lit ones.
            sun_azimuth: 180.0,
            sun_elevation: 45.0,
        }
    }
}

impl Light {
    pub fn sun(&self) -> Sun {
        Sun::from_angles(self.sun_azimuth, self.sun_elevation, self.sun_temperature)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sky {
    pub background: SkyboxMode,
    pub color: [f64; 3],
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            background: SkyboxMode::Stars,
            color: [0.01, 0.015, 0.04],
        }
    }
}

/// An object with the name shown in the editor.
#[derive(Clone)]
pub struct NamedObject {
    pub name: String,
    pub object: SceneObject,
    pub material: Material,
}

impl NamedObject {
    pub fn new(name: &str, object: SceneObject) -> Self {
        Self {
            name: name.to_owned(),
            object,
            material: Material::default(),
        }
    }
}

/// Everything stored in a scene file.
#[derive(Clone)]
pub struct Scene {
    pub title: String,
    pub description: String,
    pub camera: View,
    pub physics: Physics,
    pub time: Timeline,
    pub light: Light,
    pub sky: Sky,
    pub objects: Vec<NamedObject>,
}

impl Default for Scene {
    fn default() -> Self {
        let names = ["Red cube", "Yellow cube", "Superluminal sphere", "Ground"];
        Self {
            title: "Two cubes at 0.95 c".to_owned(),
            description: "Two cubes rush towards the camera while a sphere moves at twice the \
                          speed of light, which only the Galilean modes can show."
                .to_owned(),
            camera: View::default(),
            physics: Physics::default(),
            time: Timeline::default(),
            light: Light::default(),
            sky: Sky::default(),
            objects: default_scene(C)
                .into_iter()
                .zip(names)
                .map(|(object, name)| NamedObject::new(name, object))
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Sphere,
    Cube,
    Rectangle,
    Plane,
    Mesh,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    camera: View,
    #[serde(default)]
    physics: Physics,
    #[serde(default)]
    time: Timeline,
    #[serde(default)]
    light: Light,
    #[serde(default)]
    sky: Sky,
    #[serde(default)]
    objects: Vec<ObjectEntry>,
}

/// One `[[objects]]` table. Which optional fields apply depends on the shape.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectEntry {
    shape: Shape,
    #[serde(default)]
    name: String,
    position: [f64; 3],
    /// In units of the speed of light.
    #[serde(default)]
    velocity: [f64; 3],
    #[serde(default)]
    rotation_x: f64,
    #[serde(default)]
    rotation_z: f64,
    #[serde(default = "default_color")]
    color: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pivot: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metallic: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    roughness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    emission: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    texture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    normal_map: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    texture_size: Option<f64>,
}

fn default_color() -> [f64; 3] {
    [0.8; 3]
}

impl Scene {
    /// A scene with nothing in it.
    pub fn empty() -> Self {
        Self {
            title: String::new(),
            description: String::new(),
            objects: Vec::new(),
            ..Self::default()
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        Self::parse(&text, path.parent().unwrap_or(Path::new("")))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let text = self.to_text(path.parent().unwrap_or(Path::new("")))?;
        std::fs::write(path, text).map_err(|error| error.to_string())
    }

    /// Reads a scene whose mesh files are relative to `directory`.
    pub fn parse(text: &str, directory: &Path) -> Result<Self, String> {
        let document: Document = toml::from_str(text).map_err(|error| error.to_string())?;
        if document.version != FORMAT_VERSION {
            return Err(format!(
                "Unsupported scene version {} (expected {FORMAT_VERSION})",
                document.version
            ));
        }
        document.validate()?;
        let light_speed = document.physics.light_speed;
        let mut time = document.time;
        time.current = time.current.clamp(time.start, time.end);
        let objects = document
            .objects
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let label = if entry.name.is_empty() {
                    format!("Object {}", index + 1)
                } else {
                    entry.name.clone()
                };
                let material = entry.material(directory);
                entry
                    .into_object(light_speed, directory)
                    .and_then(|object| {
                        Ok(NamedObject {
                            name: label.clone(),
                            object,
                            material: material?,
                        })
                    })
                    .map_err(|error| format!("{label}: {error}"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            title: document.title,
            description: document.description,
            camera: document.camera,
            physics: document.physics,
            time,
            light: document.light,
            sky: document.sky,
            objects,
        })
    }

    /// Writes the scene with mesh files relative to `directory` where possible.
    pub fn to_text(&self, directory: &Path) -> Result<String, String> {
        let document = Document {
            version: FORMAT_VERSION,
            title: self.title.clone(),
            description: self.description.clone(),
            camera: self.camera.clone(),
            physics: self.physics.clone(),
            time: self.time.clone(),
            light: self.light.clone(),
            sky: self.sky.clone(),
            objects: self
                .objects
                .iter()
                .map(|object| ObjectEntry::new(object, self.physics.light_speed, directory))
                .collect(),
        };
        toml::to_string(&document).map_err(|error| error.to_string())
    }
}

fn within(name: &str, value: f64, range: RangeInclusive<f64>) -> Result<(), String> {
    if range.contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {} and {}",
            range.start(),
            range.end()
        ))
    }
}

impl Document {
    fn validate(&self) -> Result<(), String> {
        within("light_speed", self.physics.light_speed, LIGHT_SPEED_RANGE)?;
        within("ray_speed", self.physics.ray_speed, RAY_SPEED_RANGE)?;
        within("fov", self.camera.fov, FOV_RANGE)?;
        within(
            "sun_temperature",
            self.light.sun_temperature,
            SUN_TEMPERATURE_RANGE,
        )?;
        within("exposure", self.light.exposure, EXPOSURE_RANGE)?;
        within("ambient", self.light.ambient, AMBIENT_RANGE)?;
        within("time speed", self.time.speed, PLAYBACK_SPEED_RANGE)?;
        let numbers = [
            self.time.start,
            self.time.end,
            self.time.current,
            self.light.sun_azimuth,
            self.light.sun_elevation,
            self.camera.azimuth,
            self.camera.elevation,
        ];
        if !numbers
            .iter()
            .chain(&self.camera.position)
            .chain(self.camera.look_at.iter().flatten())
            .chain(&self.sky.color)
            .all(|value| value.is_finite())
        {
            return Err("All numbers must be finite".to_owned());
        }
        for (index, point) in self.camera.path.iter().enumerate() {
            let label = format!("Camera path, point {}", index + 1);
            if let Some(fov) = point.fov {
                within(&format!("{label}: fov"), fov, FOV_RANGE)?;
            }
            let numbers = [point.time, point.azimuth, point.elevation];
            if !numbers
                .iter()
                .chain(&point.position)
                .all(|value| value.is_finite())
            {
                return Err(format!("{label}: all numbers must be finite"));
            }
            if index > 0 && point.time <= self.camera.path[index - 1].time {
                return Err(format!("{label}: it must be later than the previous one"));
            }
        }
        if self.time.end <= self.time.start {
            return Err("The end time must be later than the start time".to_owned());
        }
        if self.objects.len() > MAX_SCENE_OBJECTS {
            return Err(format!(
                "A scene can hold at most {MAX_SCENE_OBJECTS} objects"
            ));
        }
        Ok(())
    }
}

impl ObjectEntry {
    fn material(&self, directory: &Path) -> Result<Material, String> {
        for (name, value, range) in [
            ("metallic", self.metallic, 0.0..=1.0),
            ("roughness", self.roughness, 0.0..=1.0),
            ("emission", self.emission, 0.0..=MAX_EMISSION),
            ("texture_size", self.texture_size, TEXTURE_SIZE_RANGE),
        ] {
            if let Some(value) = value {
                within(name, value, range)?;
            }
        }
        let image = |file: &Option<String>| {
            let Some(file) = file else {
                return Ok(None);
            };
            match file.strip_prefix(crate::obj::BUILT_IN_PREFIX) {
                None => Ok(Some(directory.join(file).to_string_lossy().into_owned())),
                Some(name) if BUILT_IN_TEXTURES.iter().any(|(known, _)| *known == name) => {
                    Ok(Some(file.clone()))
                }
                Some(name) => Err(format!("There is no built-in texture called {name}")),
            }
        };
        Ok(Material {
            metallic: self.metallic,
            roughness: self.roughness,
            emission: self.emission,
            texture: image(&self.texture)?,
            normal_map: image(&self.normal_map)?,
            texture_size: self.texture_size.unwrap_or(1.0),
        })
    }

    fn into_object(self, light_speed: f64, directory: &Path) -> Result<SceneObject, String> {
        self.check_fields()?;
        let position = to_vector(self.position);
        let velocity = to_vector(self.velocity) * light_speed;
        let color = to_vector(self.color);
        let rotation_x = self.rotation_x.to_radians();
        let rotation_z = self.rotation_z.to_radians();
        let normal = self.normal.map_or(Vec3::new(0.0, 0.0, 1.0), to_vector);
        let normal = if normal.norm() > 1.0e-9 {
            normal.normalized()
        } else {
            return Err("`normal` must not be zero".to_owned());
        };
        let pivot = self.pivot.map_or(position, to_vector);
        Ok(match self.shape {
            Shape::Sphere => SceneObject::Sphere(Sphere::new(
                position,
                self.radius.unwrap_or(1.0),
                rotation_z,
                rotation_x,
                velocity,
                color,
            )),
            Shape::Cube => {
                let size = match self.size.as_deref() {
                    None => Vec3::new(1.0, 1.0, 1.0),
                    Some(&[x, y, z]) => Vec3::new(x, y, z),
                    Some(_) => return Err("`size` of a cube needs three values".to_owned()),
                };
                SceneObject::Cube(Cube::new(
                    position, velocity, rotation_z, rotation_x, size, color,
                ))
            }
            Shape::Rectangle => {
                let (width, height) = match self.size.as_deref() {
                    None => (1.0, 1.0),
                    Some(&[width, height]) => (width, height),
                    Some(_) => return Err("`size` of a rectangle needs two values".to_owned()),
                };
                SceneObject::Rectangle(Rectangle::new(
                    position, normal, width, height, pivot, rotation_z, rotation_x, velocity, color,
                ))
            }
            Shape::Plane => SceneObject::Plane(Plane::new(
                normal,
                normal.dot(position),
                pivot,
                rotation_z,
                rotation_x,
                velocity,
                color,
            )),
            Shape::Mesh => {
                let file = self.file.ok_or("a mesh needs a `file`")?;
                let (mut mesh, _) = load_obj_mesh(&file, directory, position)?;
                mesh.speed = velocity;
                mesh.color = color;
                mesh.scale = self.scale.unwrap_or(1.0);
                mesh.omega1 = rotation_z;
                mesh.omega2 = rotation_x;
                let mut object = SceneObject::Mesh(mesh);
                object.refresh();
                object
            }
        })
    }

    /// Rejects fields that the shape would silently ignore, and numbers that cannot be drawn.
    fn check_fields(&self) -> Result<(), String> {
        use Shape::{Cube, Mesh, Plane, Rectangle, Sphere};
        let allowed: [(&str, bool, &[Shape]); 6] = [
            ("radius", self.radius.is_some(), &[Sphere]),
            ("size", self.size.is_some(), &[Cube, Rectangle]),
            ("normal", self.normal.is_some(), &[Rectangle, Plane]),
            ("pivot", self.pivot.is_some(), &[Rectangle, Plane]),
            ("scale", self.scale.is_some(), &[Mesh]),
            ("file", self.file.is_some(), &[Mesh]),
        ];
        for (name, present, shapes) in allowed {
            if present && !shapes.contains(&self.shape) {
                return Err(format!("`{name}` does not apply to this shape"));
            }
        }
        let lengths = self
            .radius
            .iter()
            .chain(&self.scale)
            .chain(self.size.iter().flatten());
        if !lengths
            .clone()
            .all(|value| value.is_finite() && *value > 0.0)
        {
            return Err("sizes must be positive".to_owned());
        }
        let numbers = self
            .position
            .iter()
            .chain(&self.velocity)
            .chain(&self.color)
            .chain(self.normal.iter().flatten())
            .chain(self.pivot.iter().flatten())
            .chain([&self.rotation_x, &self.rotation_z]);
        if !numbers.clone().all(|value| value.is_finite()) {
            return Err("all numbers must be finite".to_owned());
        }
        Ok(())
    }

    fn new(named: &NamedObject, light_speed: f64, directory: &Path) -> Self {
        let object = &named.object;
        let (rotation_z, rotation_x) = object.rotation();
        let mut entry = Self {
            shape: Shape::Sphere,
            name: named.name.clone(),
            position: [0.0; 3],
            velocity: to_array(object.velocity() / light_speed),
            rotation_x: tidy(rotation_x.to_degrees()),
            rotation_z: tidy(rotation_z.to_degrees()),
            color: to_array(object.color()),
            radius: None,
            size: None,
            normal: None,
            pivot: None,
            scale: None,
            file: None,
            metallic: named.material.metallic.map(tidy),
            roughness: named.material.roughness.map(tidy),
            emission: named.material.emission.map(tidy),
            texture: named
                .material
                .texture
                .as_deref()
                .map(|file| relative_file(file, directory)),
            normal_map: named
                .material
                .normal_map
                .as_deref()
                .map(|file| relative_file(file, directory)),
            texture_size: Some(tidy(named.material.texture_size)).filter(|size| *size != 1.0),
        };
        match object {
            SceneObject::Sphere(sphere) => {
                entry.position = to_array(sphere.position);
                entry.radius = Some(tidy(sphere.radius));
            }
            SceneObject::Cube(cube) => {
                entry.shape = Shape::Cube;
                entry.position = to_array(cube.position);
                entry.size = Some(to_array(cube.size).to_vec());
            }
            SceneObject::Rectangle(rectangle) => {
                entry.shape = Shape::Rectangle;
                entry.position = to_array(rectangle.position);
                entry.size = Some(vec![tidy(rectangle.width), tidy(rectangle.height)]);
                entry.normal = Some(to_array(rectangle.normal));
                entry.pivot = Some(to_array(rectangle.rotation_position));
            }
            SceneObject::Plane(plane) => {
                let pivot = plane.rotation_position;
                let distance = plane.constant - pivot.dot(plane.normal);
                entry.shape = Shape::Plane;
                entry.position = to_array(pivot + plane.normal * distance);
                entry.normal = Some(to_array(plane.normal));
                entry.pivot = Some(to_array(pivot));
            }
            SceneObject::Mesh(mesh) => {
                entry.shape = Shape::Mesh;
                entry.position = to_array(mesh.position);
                entry.scale = Some(tidy(mesh.scale));
                entry.file = Some(relative_file(&mesh.source, directory));
            }
        }
        entry
    }
}

/// Path of a mesh or image as written in a scene: relative to it when possible, with forward slashes.
fn relative_file(source: &str, directory: &Path) -> String {
    let absolute = |path: &Path| std::path::absolute(path).unwrap_or(PathBuf::from(path));
    absolute(Path::new(source))
        .strip_prefix(absolute(directory))
        .ok()
        .filter(|_| !source.starts_with(crate::obj::BUILT_IN_PREFIX))
        .map_or_else(
            || source.to_owned(),
            |path| path.to_string_lossy().replace('\\', "/"),
        )
}

/// Drops the noise that unit conversions leave in the last digits.
fn tidy(value: f64) -> f64 {
    let rounded = (value * 1.0e9).round() / 1.0e9;
    if rounded == 0.0 {
        0.0
    } else {
        rounded
    }
}

fn to_array(vector: Vec3) -> [f64; 3] {
    [tidy(vector.x), tidy(vector.y), tidy(vector.z)]
}

pub fn to_vector([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3::new(x, y, z)
}

#[cfg(test)]
mod tests {
    use super::{Scene, View, EXAMPLES};
    use crate::camera_path::top_speed;
    use crate::math::PhysicsMode;
    use crate::scene::SceneObject;
    use std::path::Path;

    fn round_trip(scene: &Scene) -> (String, String) {
        let first = scene.to_text(Path::new("")).unwrap();
        let second = Scene::parse(&first, Path::new(""))
            .unwrap()
            .to_text(Path::new(""))
            .unwrap();
        (first, second)
    }

    #[test]
    fn saved_scenes_load_back_unchanged() {
        let (first, second) = round_trip(&Scene::default());
        assert_eq!(first, second);
        assert!(first.contains("velocity = [-0.95, 0.0, 0.0]"));
    }

    #[test]
    fn examples_are_valid_and_survive_saving() {
        for text in EXAMPLES.iter().flat_map(|(_, texts)| *texts) {
            let scene = Scene::parse(text, Path::new("")).unwrap();
            assert!(!scene.title.is_empty() && !scene.description.is_empty());
            assert!(!scene.objects.is_empty());
            let (first, second) = round_trip(&scene);
            assert_eq!(first, second, "{}", scene.title);
        }
    }

    #[test]
    fn example_paths_are_possible_and_cover_their_timeline() {
        let scenes = EXAMPLES
            .iter()
            .flat_map(|(_, texts)| *texts)
            .map(|text| Scene::parse(text, Path::new("")).unwrap())
            .filter(|scene| !scene.camera.path.is_empty());
        let mut count = 0;
        for scene in scenes {
            let (path, title) = (&scene.camera.path, &scene.title);
            assert!(scene.time.playing, "{title} does not start to play");
            assert_eq!(path[0].time, scene.time.start, "{title}");
            assert!(path[path.len() - 1].time <= scene.time.end, "{title}");
            let speed = top_speed(&scene.camera, &scene.physics);
            assert!(speed < 0.97 * scene.physics.light_speed, "{title}: {speed}");
            count += 1;
        }
        assert!(count >= 5);
    }

    #[test]
    fn camera_paths_survive_saving_and_editing() {
        let text = "version = 1\n[camera]\nlook_at = [1, 2, 3]\n\
                    [[camera.path]]\ntime = 0\nposition = [0, 0, 1]\n\
                    [[camera.path]]\ntime = 2\nposition = [4, 0, 1]\nazimuth = 90\nfov = 60\n\
                    [time]\nplaying = true\n";
        let mut scene = Scene::parse(text, Path::new("")).unwrap();
        let (first, second) = round_trip(&scene);
        assert_eq!(first, second);
        let loaded = Scene::parse(&first, Path::new("")).unwrap();
        assert_eq!(loaded.camera, scene.camera);
        assert!(loaded.time.playing);

        let camera = View {
            position: [1.0, 5.0, 2.0],
            fov: 80.0,
            ..View::default()
        }
        .camera(160, 90);
        scene.camera.start_from(&camera);
        assert_eq!(scene.camera.position, [1.0, 5.0, 2.0]);
        assert_eq!(scene.camera.path, loaded.camera.path);
        // A new point goes in its place, and one at the same time replaces the old one.
        scene.camera.add_point(1.0, &camera);
        scene.camera.add_point(2.0, &camera);
        let times: Vec<f64> = scene.camera.path.iter().map(|point| point.time).collect();
        assert_eq!(times, [0.0, 1.0, 2.0]);
        assert_eq!(scene.camera.path[2].position, [1.0, 5.0, 2.0]);
        assert_eq!(scene.camera.path[2].fov, None);
    }

    #[test]
    fn short_scenes_use_defaults() {
        let scene = Scene::parse(
            "version = 1\n[physics]\nmode = \"lorentz-finite\"\nlight_speed = 2.0\n\
             [[objects]]\nshape = \"sphere\"\nposition = [5, 0, 1]\nvelocity = [0.5, 0, 0]\n",
            Path::new(""),
        )
        .unwrap();
        assert_eq!(scene.physics.mode, PhysicsMode::Relativistic);
        assert_eq!(scene.objects[0].name, "Object 1");
        let SceneObject::Sphere(sphere) = &scene.objects[0].object else {
            panic!("expected a sphere");
        };
        assert_eq!(sphere.radius, 1.0);
        assert!((sphere.speed.x - 1.0).abs() < 1.0e-12);
    }

    #[test]
    fn the_documented_scene_works() {
        let page = include_str!("../docs/scene-format.md").replace('\r', "");
        let text = page
            .split("```toml\n")
            .nth(1)
            .and_then(|rest| rest.split("```").next())
            .unwrap();
        let scene = Scene::parse(text, Path::new("")).unwrap();
        assert_eq!(scene.title, "Fast ball");
        assert_eq!(scene.objects.len(), 2);
    }

    #[test]
    fn the_current_time_stays_inside_the_timeline() {
        let text = "version = 1\n[time]\nstart = 1.0\nend = 2.0\n";
        let scene = Scene::parse(text, Path::new("")).unwrap();
        assert_eq!(scene.time.current, 1.0);
    }

    #[test]
    fn invalid_scenes_are_rejected_with_a_reason() {
        let object = |fields: &str| {
            format!("version = 1\n[[objects]]\nname = \"X\"\nposition = [0, 0, 0]\n{fields}\n")
        };
        for (text, reason) in [
            ("version = 2".to_owned(), "version"),
            ("version = 1\ncolour = 3".to_owned(), "colour"),
            (
                "version = 1\n[time]\nstart = 2\nend = 1".to_owned(),
                "end time",
            ),
            (
                "version = 1\n[physics]\nlight_speed = 0".to_owned(),
                "light_speed",
            ),
            (object("shape = \"cube\"\nradius = 1"), "radius"),
            (object("shape = \"cube\"\nsize = [1, 2]"), "three values"),
            (object("shape = \"sphere\"\nradius = -1"), "positive"),
            (object("shape = \"plane\"\nnormal = [0, 0, 0]"), "normal"),
            (object("shape = \"mesh\""), "file"),
            (object("shape = \"cube\"\nroughness = 2"), "roughness"),
            (object("shape = \"cube\"\nemission = -1"), "emission"),
            (
                object("shape = \"cube\"\ntexture = \"builtin:x\""),
                "texture",
            ),
            ("version = 1\n[light]\nambient = 3".to_owned(), "ambient"),
            (
                "version = 1\n[camera]\npath = [{ time = 1, position = [0, 0, 0] }, \
                 { time = 1, position = [1, 0, 0] }]"
                    .to_owned(),
                "point 2: it must be later",
            ),
        ] {
            let error = Scene::parse(&text, Path::new("")).err().unwrap();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn materials_survive_saving_and_their_images_are_relative_to_the_scene() {
        let directory = std::env::temp_dir().join("reray-materials");
        let scene = Scene::parse(
            "version = 1\n[[objects]]\nshape = \"cube\"\nposition = [0, 0, 0]\nmetallic = 1.0\n\
             roughness = 0.25\nemission = 2.0\ntexture = \"images/wall.png\"\n\
             normal_map = \"builtin:bricks\"\ntexture_size = 0.5\n",
            &directory,
        )
        .unwrap();
        let material = &scene.objects[0].material;
        assert_eq!(material.metallic, Some(1.0));
        assert_eq!(material.texture_size, 0.5);
        assert!(std::path::Path::new(material.texture.as_ref().unwrap()).is_absolute());
        let text = scene.to_text(&directory).unwrap();
        for line in [
            "metallic = 1.0",
            "roughness = 0.25",
            "emission = 2.0",
            "texture = \"images/wall.png\"",
            "normal_map = \"builtin:bricks\"",
            "texture_size = 0.5",
        ] {
            assert!(text.contains(line), "{line} is missing in {text}");
        }
        // Objects without a material do not fill the file with defaults.
        assert!(!Scene::default()
            .to_text(&directory)
            .unwrap()
            .contains("metallic"));
    }

    #[test]
    fn mesh_files_are_stored_relative_to_the_scene() {
        let directory = std::env::temp_dir().join(format!("reray-scene-{}", std::process::id()));
        let models = directory.join("models");
        std::fs::create_dir_all(&models).unwrap();
        let model = models.join("triangle.obj");
        std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        let path = directory.join("scene.toml");
        let mut scene = Scene::parse(
            "version = 1\n[[objects]]\nshape = \"mesh\"\nfile = \"models/triangle.obj\"\n\
             position = [1, 2, 3]\n",
            &directory,
        )
        .unwrap();
        scene.objects[0].name = "Triangle".to_owned();
        scene.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let loaded = Scene::load(&path);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(&model).unwrap();
        std::fs::remove_dir(&models).unwrap();
        std::fs::remove_dir(&directory).unwrap();

        assert!(text.contains("file = \"models/triangle.obj\""), "{text}");
        assert_eq!(loaded.unwrap().objects[0].name, "Triangle");
    }
}
