use crate::advanced::{lamps, AdvancedRenderer, Rendering};
use crate::bvh::quantize;
use crate::material::Material as ObjectMaterial;
use crate::math::{Camera, PhysicsMode, Vec3};
use crate::scene::{MeshObject, SceneObject, MAX_SCENE_OBJECTS};
use crate::spectrum::{
    DopplerMode, SpectrumTable, Sun, TEXTURE_HEIGHT, TEXTURE_WIDTH, WHITE_TEMPERATURE,
};
use macroquad::prelude::*;
use macroquad::window::miniquad::{ShaderSource, UniformDesc, UniformType};
use serde::{Deserialize, Serialize};

const _: [(); MAX_SCENE_OBJECTS] = [(); 32];
const MESH_DATA_WIDTH: usize = 1024;
const MAX_MESH_DATA_BYTES: usize = 64 * 1024 * 1024;
const TEXELS_PER_NODE: usize = 5;
const TEXELS_PER_TRIANGLE: usize = 6;
/// Texture coordinates, smooth normals, and material, which only the optional features use.
const TEXELS_PER_ATTRIBUTES: usize = 5;

const VERTEX_GLSL: &str = r#"#version 100
attribute vec3 position;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
}"#;

/// What every variant of the raytracer shares: rays, intersections, spectra and sky.
pub const COMMON_GLSL: &str = include_str!("shaders/common.glsl");
const BASIC_GLSL: &str = include_str!("shaders/basic.glsl");
const RESOLVE_GLSL: &str = include_str!("shaders/resolve.glsl");

/// Values of the uniforms, in the order of their layout.
pub type Uniforms = Vec<(&'static str, Vec<Vec4>)>;

/// Uniforms uploaded to the shader. macroquad sets its own matrices.
pub fn uniform_layout() -> Vec<UniformDesc> {
    let scalar = |name: &str| UniformDesc::new(name, UniformType::Float4);
    let array = |name: &str| UniformDesc::array(scalar(name), MAX_SCENE_OBJECTS);
    vec![
        scalar("u_camera"),
        scalar("u_camera_velocity"),
        scalar("u_sky_color"),
        scalar("u_ray_plane"),
        scalar("u_step_x"),
        scalar("u_step_y"),
        scalar("u_render"),
        scalar("u_ray"),
        array("u_a"),
        array("u_b"),
        array("u_c"),
        array("u_d"),
        array("u_e"),
        array("u_f"),
        scalar("u_mesh_info"),
        scalar("u_sun"),
    ]
}

pub struct GpuRenderer {
    material: Material,
    mesh_data: Texture2D,
    /// The material only keeps the id of its textures, so dropping this would free the table.
    spectrum: Texture2D,
    /// Turns the linear image of the optional features into the final one.
    resolve: Material,
    advanced: AdvancedRenderer,
    /// Frames that the current image still needs to be finished.
    frames_left: u32,
    mesh_data_width: u16,
    mesh_data_height: u16,
    /// Geometry currently stored in `mesh_data`, in packing order.
    uploaded_meshes: Vec<u64>,
    target: RenderTarget,
    width: usize,
    height: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkyboxMode {
    Stars,
    Solid,
}

/// Display options that do not change the ray geometry.
#[derive(Clone, Copy)]
pub struct Appearance {
    pub skybox_mode: SkyboxMode,
    pub skybox_color: Vec3,
    pub doppler_mode: DopplerMode,
    /// Light that surfaces reflect; it only matters while the Doppler shift is enabled.
    pub sun: Sun,
    /// Linear gain applied when beaming or sunlight is enabled.
    pub exposure: f64,
    /// Light that comes from every side, relative to the sun. Only for optional features.
    pub ambient: f64,
    pub rendering: Rendering,
}

fn doppler_code(mode: DopplerMode) -> f32 {
    match mode {
        DopplerMode::Off => 0.0,
        DopplerMode::Color => 1.0,
        DopplerMode::ColorAndBeaming => 2.0,
    }
}

impl SkyboxMode {
    fn code(self) -> f32 {
        match self {
            Self::Stars => 1.0,
            Self::Solid => 2.0,
        }
    }
}

impl GpuRenderer {
    pub fn new(width: usize, height: usize) -> Result<Self, macroquad::Error> {
        let mesh_data = Texture2D::from_rgba8(1, 1, &[0; 4]);
        mesh_data.set_filter(FilterMode::Nearest);
        let load = |main: &str, textures: &[&str]| {
            load_material(
                ShaderSource::Glsl {
                    vertex: VERTEX_GLSL,
                    fragment: &format!("{COMMON_GLSL}{main}"),
                },
                MaterialParams {
                    uniforms: uniform_layout(),
                    textures: textures.iter().map(|name| (*name).to_owned()).collect(),
                    ..Default::default()
                },
            )
        };
        let material = load(BASIC_GLSL, &["u_mesh_data", "u_spectrum"])?;
        let resolve = load(RESOLVE_GLSL, &["u_image"])?;
        material.set_texture("u_mesh_data", mesh_data.clone());
        let spectrum = Texture2D::from_rgba8(
            TEXTURE_WIDTH,
            TEXTURE_HEIGHT,
            &SpectrumTable::new().encode(),
        );
        spectrum.set_filter(FilterMode::Nearest);
        material.set_texture("u_spectrum", spectrum.clone());
        let target = render_target(width as u32, height as u32);
        target.texture.set_filter(FilterMode::Nearest);
        Ok(Self {
            material,
            mesh_data,
            spectrum,
            resolve,
            advanced: AdvancedRenderer::new(),
            frames_left: 0,
            mesh_data_width: 1,
            mesh_data_height: 1,
            uploaded_meshes: Vec::new(),
            target,
            width,
            height,
        })
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.target = render_target(width as u32, height as u32);
        self.target.texture.set_filter(FilterMode::Nearest);
    }

    /// Whether rendering again would improve the image even if nothing changes.
    pub fn is_refining(&self) -> bool {
        self.frames_left > 0
    }

    /// Frames in the current image, when it is built from several.
    pub fn accumulated_frames(&self) -> u32 {
        self.advanced.frames()
    }

    /// Whether rendering like this can start right away.
    pub fn is_ready(&self, rendering: &Rendering) -> bool {
        !rendering.features.any() || self.advanced.is_compiled(rendering)
    }

    /// Problems with textures or shaders since the last call.
    pub fn take_messages(&mut self) -> Vec<String> {
        self.advanced.take_messages()
    }

    pub fn render<'a>(
        &mut self,
        camera: &Camera,
        objects: impl IntoIterator<Item = (&'a SceneObject, &'a ObjectMaterial)>,
        mode: PhysicsMode,
        light_speed: f64,
        ray_speed: f64,
        time: f64,
        compensate_center_delay: bool,
        camera_velocity: Vec3,
        appearance: Appearance,
    ) {
        let (position, ray_plane, step_x, step_y) = camera.gpu_ray_parameters();
        let packed = pack_scene(
            objects,
            mode,
            light_speed,
            position,
            time,
            ray_speed,
            compensate_center_delay,
        );
        let mesh_ids: Vec<u64> = packed.meshes.iter().map(|mesh| mesh.geometry_id).collect();
        let has_new_meshes = !mesh_ids.is_empty() && mesh_ids != self.uploaded_meshes;
        if has_new_meshes {
            self.upload_meshes(&packed.meshes);
            self.uploaded_meshes = mesh_ids;
        }
        let vector = |value: Vec3, w: f64| gpu_vec4(value.x, value.y, value.z, w);
        let one = |value: Vec4| vec![value];
        let sun = appearance.sun;
        let mut uniforms: Uniforms = vec![
            ("u_camera", one(vector(position, time))),
            (
                "u_camera_velocity",
                one(vector(camera_velocity, appearance.exposure)),
            ),
            ("u_sky_color", one(vector(appearance.skybox_color, 1.0))),
            ("u_ray_plane", one(vector(ray_plane, 0.0))),
            ("u_step_x", one(vector(step_x, 0.0))),
            ("u_step_y", one(vector(step_y, 0.0))),
            (
                "u_render",
                one(vec4(
                    self.width as f32,
                    self.height as f32,
                    mode_code(mode),
                    light_speed as f32,
                )),
            ),
            (
                "u_ray",
                one(vec4(
                    ray_speed as f32,
                    packed.objects.len() as f32,
                    appearance.skybox_mode.code(),
                    doppler_code(appearance.doppler_mode),
                )),
            ),
            ("u_a", packed.a),
            ("u_b", packed.b),
            ("u_c", packed.c),
            ("u_d", packed.d),
            ("u_e", packed.e),
            ("u_f", packed.f),
            (
                "u_mesh_info",
                one(vec4(
                    self.mesh_data_width as f32,
                    self.mesh_data_height as f32,
                    0.0,
                    0.0,
                )),
            ),
            (
                "u_sun",
                one(vector(sun.direction, sun.temperature / WHITE_TEMPERATURE)),
            ),
        ];

        let mut rendering = appearance.rendering;
        let features = rendering.features;
        if !features.any() || !self.advanced.is_supported(&mut rendering) {
            self.frames_left = 0;
            set_uniforms(&self.material, &uniforms);
            self.draw_to_target(&self.material);
            return;
        }

        // The exposure is applied to the whole image, and not by the sky.
        let is_exposed =
            features.is_sunlit() || appearance.doppler_mode == DopplerMode::ColorAndBeaming;
        let exposure = if is_exposed { appearance.exposure } else { 1.0 };
        for (name, value) in [("u_camera_velocity", 1.0), ("u_sky_color", exposure)] {
            for (_, values) in uniforms.iter_mut().filter(|(other, _)| *other == name) {
                values[0].w = value as f32;
            }
        }
        let atlas_info = self
            .advanced
            .prepare_materials(&packed.objects, features.textures);
        uniforms.extend([
            ("u_g", packed.g),
            ("u_atlas_info", one(atlas_info)),
            (
                "u_quality",
                one(vec4(
                    0.0,
                    rendering.samples as f32,
                    if features.has_bounces() {
                        rendering.bounces as f32
                    } else {
                        0.0
                    },
                    appearance.ambient as f32,
                )),
            ),
            ("u_lamps", lamps(&packed.objects)),
        ]);
        let image = self.advanced.render(
            &rendering,
            &mut uniforms,
            &self.mesh_data,
            &self.spectrum,
            (self.width, self.height),
            !has_new_meshes,
        );
        self.frames_left = rendering
            .final_frames()
            .saturating_sub(self.advanced.frames());
        set_uniforms(&self.resolve, &uniforms[..uniform_layout().len()]);
        self.resolve.set_texture("u_image", image);
        self.draw_to_target(&self.resolve);
    }

    /// Runs a shader over the whole image.
    fn draw_to_target(&self, material: &Material) {
        let (width, height) = (self.width as f32, self.height as f32);
        let mut target_camera = Camera2D::from_display_rect(Rect::new(0.0, 0.0, width, height));
        target_camera.render_target = Some(self.target.clone());
        target_camera.viewport = Some((0, 0, self.width as i32, self.height as i32));
        set_camera(&target_camera);
        clear_background(BLACK);
        gl_use_material(material);
        draw_rectangle(0.0, 0.0, width, height, WHITE);
        gl_use_default_material();
        set_default_camera();
    }

    fn upload_meshes(&mut self, meshes: &[&MeshObject]) {
        let texel_count = meshes.iter().map(|mesh| mesh_texel_count(mesh)).sum();
        let (width, height) = mesh_data_dimensions(texel_count)
            .expect("OBJ scene exceeds the GPU mesh texture capacity");
        let bytes = encode_mesh_data(meshes, width, height);
        if width == self.mesh_data_width && height == self.mesh_data_height {
            self.mesh_data
                .update_from_bytes(width as u32, height as u32, &bytes);
            return;
        }
        self.mesh_data = Texture2D::from_rgba8(width, height, &bytes);
        self.mesh_data.set_filter(FilterMode::Nearest);
        self.material
            .set_texture("u_mesh_data", self.mesh_data.clone());
        self.mesh_data_width = width;
        self.mesh_data_height = height;
    }

    /// Draws the last image over an area of the window.
    pub fn draw(&self, area: Rect) {
        // Averaging texels antialiases a supersampled image; upscaled pixels stay sharp.
        self.target
            .texture
            .set_filter(if self.width as f32 > area.w {
                FilterMode::Linear
            } else {
                FilterMode::Nearest
            });
        draw_texture_ex(
            &self.target.texture,
            area.x,
            area.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(area.size()),
                // OpenGL stores render targets from bottom to top.
                flip_y: true,
                ..Default::default()
            },
        );
    }
}

fn mode_code(mode: PhysicsMode) -> f32 {
    match mode {
        PhysicsMode::Instantaneous => 0.0,
        PhysicsMode::Galilean => 1.0,
        PhysicsMode::RelativisticInstantaneous => 2.0,
        PhysicsMode::Relativistic => 3.0,
    }
}

fn gpu_vec4(x: f64, y: f64, z: f64, w: f64) -> Vec4 {
    vec4(x as f32, y as f32, z as f32, w as f32)
}

fn set_uniforms(material: &Material, uniforms: &[(&'static str, Vec<Vec4>)]) {
    for (name, values) in uniforms {
        match values.as_slice() {
            [value] => material.set_uniform(name, *value),
            values => material.set_uniform_array(name, values),
        }
    }
}

/// The uniforms as they are laid out in memory.
pub fn raw_uniforms(uniforms: &[(&'static str, Vec<Vec4>)]) -> Vec<[f32; 4]> {
    uniforms
        .iter()
        .flat_map(|(_, values)| values.iter().map(|value| value.to_array()))
        .collect()
}

/// The objects that can be drawn in the current mode, as the shader reads them.
struct PackedScene<'a> {
    a: Vec<Vec4>,
    b: Vec<Vec4>,
    c: Vec<Vec4>,
    d: Vec<Vec4>,
    e: Vec<Vec4>,
    f: Vec<Vec4>,
    g: Vec<Vec4>,
    objects: Vec<(&'a SceneObject, &'a ObjectMaterial)>,
    meshes: Vec<&'a MeshObject>,
}

fn pack_scene<'a>(
    objects: impl IntoIterator<Item = (&'a SceneObject, &'a ObjectMaterial)>,
    mode: PhysicsMode,
    light_speed: f64,
    camera_position: Vec3,
    time: f64,
    ray_speed: f64,
    compensate_center_delay: bool,
) -> PackedScene<'a> {
    let empty = || vec![Vec4::ZERO; MAX_SCENE_OBJECTS];
    let mut packed = PackedScene {
        a: empty(),
        b: empty(),
        c: empty(),
        d: empty(),
        e: empty(),
        f: empty(),
        g: empty(),
        objects: Vec::new(),
        meshes: Vec::new(),
    };
    let mut mesh_texels = 0;
    let mut first_material = 0;
    for (object, material) in objects
        .into_iter()
        .filter(|(object, _)| object.is_valid_for_mode(mode, light_speed))
    {
        let index = packed.objects.len();
        assert!(
            index < MAX_SCENE_OBJECTS,
            "GPU scene supports at most {MAX_SCENE_OBJECTS} objects"
        );
        packed.objects.push((object, material));
        let mut attributes = vec4(
            first_material as f32,
            material.texture_size as f32,
            0.0,
            0.0,
        );
        first_material += match object {
            SceneObject::Mesh(mesh) => mesh.surfaces.len(),
            _ => 1,
        };
        let (shape, second, pivot, velocity, color, omega1, omega2, kind) = match object {
            SceneObject::Sphere(sphere) => (
                gpu_vec4(
                    sphere.position.x,
                    sphere.position.y,
                    sphere.position.z,
                    sphere.radius,
                ),
                vec4(0.0, 0.0, 0.0, 0.0),
                sphere.position,
                sphere.speed,
                sphere.color,
                sphere.omega1,
                sphere.omega2,
                1.0,
            ),
            SceneObject::Plane(plane) => (
                gpu_vec4(
                    plane.normal.x,
                    plane.normal.y,
                    plane.normal.z,
                    plane.constant,
                ),
                vec4(0.0, 0.0, 0.0, 0.0),
                plane.rotation_position,
                plane.speed,
                plane.color,
                plane.omega1,
                plane.omega2,
                2.0,
            ),
            SceneObject::Rectangle(rectangle) => (
                gpu_vec4(
                    rectangle.position.x,
                    rectangle.position.y,
                    rectangle.position.z,
                    rectangle.width,
                ),
                gpu_vec4(
                    rectangle.normal.x,
                    rectangle.normal.y,
                    rectangle.normal.z,
                    rectangle.height,
                ),
                rectangle.rotation_position,
                rectangle.speed,
                rectangle.color,
                rectangle.omega1,
                rectangle.omega2,
                3.0,
            ),
            SceneObject::Cube(cube) => (
                gpu_vec4(cube.position.x, cube.position.y, cube.position.z, 0.0),
                gpu_vec4(cube.size.x, cube.size.y, cube.size.z, 0.0),
                cube.position,
                cube.speed,
                cube.color,
                cube.theta,
                cube.phi,
                4.0,
            ),
            SceneObject::Mesh(mesh) => {
                let first_node = mesh_texels;
                let first_triangle = first_node + mesh.nodes.len() * TEXELS_PER_NODE;
                mesh_texels += mesh_texel_count(mesh);
                packed.meshes.push(mesh);
                attributes.z = (first_triangle + mesh.triangles.len() * TEXELS_PER_TRIANGLE) as f32;
                attributes.w = mesh.uv_extent as f32;
                (
                    gpu_vec4(
                        mesh.position.x,
                        mesh.position.y,
                        mesh.position.z,
                        mesh.scale,
                    ),
                    vec4(
                        first_node as f32,
                        mesh.nodes.len() as f32,
                        first_triangle as f32,
                        0.0,
                    ),
                    mesh.position,
                    mesh.speed,
                    mesh.color,
                    mesh.omega1,
                    mesh.omega2,
                    5.0,
                )
            }
        };
        packed.a[index] = shape;
        packed.b[index] = second;
        packed.c[index] = gpu_vec4(pivot.x, pivot.y, pivot.z, (-omega1).cos());
        packed.d[index] = gpu_vec4(velocity.x, velocity.y, velocity.z, (-omega1).sin());
        packed.e[index] = gpu_vec4(color.x, color.y, color.z, (-omega2).cos());
        let center_delay = if compensate_center_delay && !mode.is_instantaneous() {
            object
                .center_at_time(mode, light_speed, time)
                .map(|center| (center - camera_position).norm() / ray_speed.abs().max(1.0e-10))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        packed.f[index] = vec4(
            (-omega2).sin() as f32,
            kind as f32,
            center_delay as f32,
            object.anchor().dot(velocity.normalized()) as f32,
        );
        packed.g[index] = attributes;
    }
    packed
}

/// Texels a mesh occupies in the shared data texture: its hierarchy, its triangles, and their
/// attributes.
pub fn mesh_texel_count(mesh: &MeshObject) -> usize {
    mesh.nodes.len() * TEXELS_PER_NODE
        + mesh.triangles.len() * (TEXELS_PER_TRIANGLE + TEXELS_PER_ATTRIBUTES)
}

pub fn mesh_data_dimensions(texel_count: usize) -> Result<(u16, u16), String> {
    if texel_count == 0 {
        return Ok((1, 1));
    }
    let height = texel_count.div_ceil(MESH_DATA_WIDTH);
    let byte_count = MESH_DATA_WIDTH
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "OBJ mesh data size overflow".to_owned())?;
    if height > u16::MAX as usize || byte_count > MAX_MESH_DATA_BYTES {
        return Err(format!(
            "OBJ mesh data exceeds GPU storage capacity ({} MiB)",
            MAX_MESH_DATA_BYTES / (1024 * 1024)
        ));
    }
    Ok((MESH_DATA_WIDTH as u16, height as u16))
}

fn encode_mesh_data(meshes: &[&MeshObject], width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
    for mesh in meshes {
        for node in &mesh.nodes {
            for bound in node.minimum.iter().chain(&node.maximum) {
                bytes.extend(bound.to_be_bytes());
            }
            // Indices use the low 24 bits; the mesh storage limit keeps them well below that.
            bytes.extend(&node.skip.to_be_bytes()[1..]);
            bytes.push(0);
            bytes.extend(&node.first_triangle.to_be_bytes()[1..]);
            bytes.push(node.triangle_count);
        }
        for triangle in &mesh.triangles {
            // Each vertex leaves two bytes free, which hold the material color.
            let [red, green, blue, _] = triangle.color.clamp_color();
            for (vertex, material) in [
                (triangle.a, [red, green]),
                (triangle.b, [blue, 0]),
                (triangle.c, [0, 0]),
            ] {
                for component in [vertex.x, vertex.y, vertex.z] {
                    bytes.extend(quantize(component).to_be_bytes());
                }
                bytes.extend(material);
            }
        }
        for triangle in &mesh.triangles {
            for uv in triangle.local_uv() {
                for coordinate in uv {
                    let relative = coordinate / mesh.uv_extent.max(1.0e-9);
                    bytes.extend(((relative * 65535.0).round() as u16).to_be_bytes());
                }
            }
            let face = (triangle.b - triangle.a).cross(triangle.c - triangle.a);
            for normal in triangle.normals {
                let is_missing = normal.norm_squared() == 0.0;
                bytes.extend(encode_direction(if is_missing { face } else { normal }));
            }
            bytes.extend(triangle.surface.to_be_bytes());
        }
    }
    bytes.resize(width as usize * height as usize * 4, 0);
    bytes
}

/// Octahedral map of a direction: two bytes, with zero at 127.
fn encode_direction(direction: Vec3) -> [u8; 2] {
    let size = direction.x.abs() + direction.y.abs() + direction.z.abs();
    let direction = direction / size.max(1.0e-30);
    let (mut x, mut y) = (direction.x, direction.y);
    if direction.z < 0.0 {
        (x, y) = ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y));
    }
    [x, y].map(|value| (value * 127.0 + 127.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::{
        encode_mesh_data, mesh_data_dimensions, mesh_texel_count, mode_code, pack_scene,
        uniform_layout, PackedScene, SkyboxMode, COMMON_GLSL,
    };
    use crate::material::Material;
    use crate::math::{Camera, PhysicsMode, Vec3, C};
    use crate::scene::{
        Cube, MeshObject, MeshTriangle, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS,
    };
    use macroquad::prelude::{vec3, vec4};

    fn plain(objects: &[SceneObject]) -> impl Iterator<Item = (&SceneObject, &Material)> {
        static MATERIAL: std::sync::OnceLock<Material> = std::sync::OnceLock::new();
        objects
            .iter()
            .map(|object| (object, MATERIAL.get_or_init(Material::default)))
    }

    #[test]
    fn uploaded_uniforms_match_the_ones_the_shader_declares() {
        let mut declared: Vec<_> = COMMON_GLSL
            .lines()
            .filter_map(|line| line.strip_prefix("uniform vec4 "))
            .map(|rest| rest.split([';', '[']).next().unwrap())
            .collect();
        let layout = uniform_layout();
        let mut uploaded: Vec<_> = layout.iter().map(|uniform| uniform.name.as_str()).collect();
        declared.sort_unstable();
        uploaded.sort_unstable();
        assert_eq!(declared, uploaded);
    }

    #[test]
    fn physics_modes_have_stable_shader_codes() {
        assert_eq!(mode_code(PhysicsMode::Instantaneous), 0.0);
        assert_eq!(mode_code(PhysicsMode::Galilean), 1.0);
        assert_eq!(mode_code(PhysicsMode::RelativisticInstantaneous), 2.0);
        assert_eq!(mode_code(PhysicsMode::Relativistic), 3.0);
    }

    #[test]
    fn skybox_modes_have_distinct_shader_codes() {
        assert_eq!(SkyboxMode::Stars.code(), 1.0);
        assert_eq!(SkyboxMode::Solid.code(), 2.0);
    }

    #[test]
    fn mesh_texture_storage_accepts_more_than_256_triangles() {
        let (width, height) = mesh_data_dimensions(257 * 6).unwrap();
        assert_eq!(width, 1024);
        assert!(height > 1);
        assert!(mesh_data_dimensions(10_000 * 6).is_ok());
        assert!(mesh_data_dimensions(usize::MAX).is_err());
    }

    #[test]
    fn procedural_star_grid_cells_have_uniform_solid_angle() {
        let solid_angle_for_row = |row: usize| {
            let z_min = -1.0 + 2.0 * row as f64 / 128.0;
            let z_max = -1.0 + 2.0 * (row + 1) as f64 / 128.0;
            (2.0 * std::f64::consts::PI / 256.0) * (z_max - z_min)
        };
        let expected = 4.0 * std::f64::consts::PI / (256.0 * 128.0);

        for row in [0, 1, 31, 63, 95, 126, 127] {
            assert!((solid_angle_for_row(row) - expected).abs() < 1.0e-14);
        }
    }

    #[test]
    fn camera_uniforms_reconstruct_the_cpu_ray_for_fragment_coordinates() {
        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            120.0,
            240,
            560.0 / 240.0,
        );
        let (position, plane, step_x, step_y) = camera.gpu_ray_parameters();
        for (x, y) in [(0, 0), (279, 119), (559, 239)] {
            let direction = (plane + step_x * x as f64 + step_y * y as f64).normalized();
            let cpu_ray = camera.ray(x, y, -1.0, C);
            assert!((position - cpu_ray.origin.spatial()).norm() < 1.0e-10);
            assert!((direction - cpu_ray.direction).norm() < 1.0e-10);
        }
    }

    #[test]
    fn scene_packing_preserves_each_supported_geometry_and_type() {
        let objects = vec![
            SceneObject::Sphere(Sphere::new(
                Vec3::new(1.0, 2.0, 3.0),
                4.0,
                0.25,
                -0.5,
                Vec3::new(0.1, 0.2, 0.3),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Plane(Plane::new(
                Vec3::new(0.0, 0.0, 1.0),
                -2.0,
                Vec3::new(3.0, 2.0, 1.0),
                0.25,
                -0.5,
                Vec3::new(0.1, 0.2, 0.3),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Rectangle(Rectangle::new(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.0, 0.0, 1.0),
                4.0,
                5.0,
                Vec3::default(),
                0.25,
                -0.5,
                Vec3::default(),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Cube(Cube::new(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.1, 0.2, 0.3),
                0.25,
                -0.5,
                Vec3::new(4.0, 5.0, 6.0),
                Vec3::new(0.4, 0.5, 0.6),
            )),
        ];
        let PackedScene {
            a,
            b,
            c,
            d,
            e,
            f,
            objects: included,
            ..
        } = pack_scene(
            plain(&objects),
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        );

        assert_eq!(a[0], vec4(1.0, 2.0, 3.0, 4.0));
        assert_eq!(a[1], vec4(0.0, 0.0, 1.0, -2.0));
        assert_eq!(a[2].w, 4.0);
        assert_eq!(b[2].w, 5.0);
        assert_eq!(b[3], vec4(4.0, 5.0, 6.0, 0.0));
        assert_eq!(c[0].truncate(), vec3(1.0, 2.0, 3.0));
        assert_eq!(d[0].truncate(), vec3(0.1, 0.2, 0.3));
        assert_eq!(e[0].truncate(), vec3(0.4, 0.5, 0.6));
        assert_eq!(
            f.iter().take(4).map(|item| item.y).collect::<Vec<_>>(),
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(a.len(), MAX_SCENE_OBJECTS);
        assert_eq!(included.len(), objects.len());
    }

    #[test]
    fn obj_mesh_triangle_is_stored_in_gpu_arrays() {
        let mesh = MeshObject::from_triangles(
            "single-triangle".to_owned(),
            Vec3::new(4.0, 0.0, 1.0),
            vec![MeshTriangle {
                a: Vec3::new(-1.0, -1.0, 0.0),
                b: Vec3::new(1.0, -1.0, 0.0),
                c: Vec3::new(0.0, 1.0, 0.0),
                color: Vec3::new(1.0, 0.2, 0.6),
                ..Default::default()
            }],
            Vec3::new(0.7, 0.8, 0.9),
        )
        .unwrap();
        let objects = [SceneObject::Mesh(mesh)];
        let packed = pack_scene(
            plain(&objects),
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        );

        assert_eq!(packed.a[0].w, 1.0);
        assert_eq!(packed.b[0], vec4(0.0, 1.0, 5.0, 0.0));
        assert!((packed.meshes[0].triangles[0].a - Vec3::new(-1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.meshes[0].triangles[0].b - Vec3::new(1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.meshes[0].triangles[0].c - Vec3::new(0.0, 1.0, 0.0)).norm() < 1.0e-10);
    }

    #[test]
    fn mesh_texture_stores_nodes_before_triangles() {
        let mesh = MeshObject::from_triangles(
            "single-triangle".to_owned(),
            Vec3::default(),
            vec![MeshTriangle {
                a: Vec3::new(-1.0, -1.0, 0.0),
                b: Vec3::new(1.0, -1.0, 0.0),
                c: Vec3::new(0.0, 1.0, 0.0),
                color: Vec3::new(1.0, 0.2, 0.6),
                ..Default::default()
            }],
            Vec3::default(),
        )
        .unwrap();
        assert_eq!(mesh_texel_count(&mesh), 16);
        let bytes = encode_mesh_data(&[&mesh], 1024, 1);

        assert_eq!(bytes.len(), 4096);
        assert_eq!(bytes[..4], [0, 0, 0, 0]);
        assert_eq!(bytes[12..20], [0, 0, 1, 0, 0, 0, 0, 1]);
        // Second vertex: x = 1, y = -1.
        assert_eq!(bytes[28..32], [255, 255, 0, 0]);
        assert_eq!(bytes[26..28], [255, 51]);
        assert_eq!(bytes[34..36], [153, 0]);
        // After the coordinates, every normal is the one of the face, +Z.
        assert_eq!(bytes[56..64], [127, 127, 127, 127, 127, 127, 0, 0]);
    }

    #[test]
    fn superluminal_objects_are_omitted_from_lorentz_scene_packing() {
        let objects = [SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(2.0 * C, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ))];

        let galilean_count = pack_scene(
            plain(&objects),
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        )
        .objects
        .len();
        let lorentz_count = pack_scene(
            plain(&objects),
            PhysicsMode::Relativistic,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        )
        .objects
        .len();

        assert_eq!(galilean_count, 1);
        assert_eq!(lorentz_count, 0);
    }

    #[test]
    fn finite_mode_packs_center_delay_only_when_enabled() {
        let objects = [SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ))];
        let enabled = pack_scene(
            plain(&objects),
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            2.0,
            5.0,
            true,
        );
        let disabled = pack_scene(
            plain(&objects),
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            2.0,
            5.0,
            false,
        );
        let instantaneous = pack_scene(
            plain(&objects),
            PhysicsMode::Instantaneous,
            C,
            Vec3::default(),
            2.0,
            5.0,
            true,
        );
        let lorentz = pack_scene(
            plain(&objects),
            PhysicsMode::Relativistic,
            C,
            Vec3::default(),
            2.0,
            C,
            true,
        );

        assert!((enabled.f[0].z - 1.4).abs() < 1.0e-6);
        assert_eq!(disabled.f[0].z, 0.0);
        assert_eq!(instantaneous.f[0].z, 0.0);
        assert!((lorentz.f[0].z - 1.4).abs() < 1.0e-6);
        assert_eq!(lorentz.f[0].w, 5.0);
    }
}
