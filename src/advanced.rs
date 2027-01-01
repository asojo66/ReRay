//! Optional rendering: textures, physically based materials, shadows, reflections, and global
//! illumination. While nothing changes, every frame adds samples to the same image.

use crate::gpu::{raw_uniforms, Uniforms, COMMON_GLSL};
use crate::material::{Maps, Material, Surface, MAX_EMISSION};
use crate::scene::{SceneObject, MAX_SCENE_OBJECTS};
use crate::textures::{build_atlas, TextureLibrary, Tile};
use macroquad::miniquad::{
    Bindings, BufferId, BufferLayout, BufferSource, BufferType, BufferUsage, FilterMode as Filter,
    PassAction, Pipeline, PipelineParams, RenderPass, RenderingBackend, ShaderMeta, ShaderSource,
    TextureFormat, TextureId, TextureParams, UniformBlockLayout, UniformDesc, UniformType,
    VertexAttribute, VertexFormat,
};
use macroquad::prelude::{get_internal_gl, FilterMode, Texture2D, Vec4};
use std::collections::HashMap;
use std::ops::RangeInclusive;

pub const SAMPLES_RANGE: RangeInclusive<u32> = 1..=16;
pub const BOUNCES_RANGE: RangeInclusive<u32> = 1..=8;

const VERTEX_GLSL: &str = "#version 100
attribute vec3 position;
void main() {
    gl_Position = vec4(position, 1.0);
}";
const ADVANCED_GLSL: &str = include_str!("shaders/advanced.glsl");
const DENOISE_GLSL: &str = include_str!("shaders/denoise.glsl");
/// Samples per pixel after which the image is finished, with and without random light paths.
const FINAL_SAMPLES: u32 = 1024;
const FINAL_EDGE_SAMPLES: u32 = 32;
/// Lamps that receive their own share of the light paths.
const MAX_LAMPS: usize = 4;
/// Previous frames that the noise filter uses while the camera moves, and while objects do, which
/// changes the light.
const REUSED_FRAMES: f32 = 32.0;
const REUSED_FRAMES_WITH_MOTION: f32 = 8.0;
/// Separation between the pixels that each step of the noise filter averages.
const FILTER_STEPS: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
/// Images that `advanced.glsl` writes for the filter.
const LAYERS: usize = 6;
/// Order of the random numbers after which they start again.
const RANDOM_FRAMES: u32 = 4096;
const TEXELS_PER_MATERIAL: usize = 4;
const MATERIALS_WIDTH: usize = 1024;

/// Which optional features are on. They belong to the program and not to the scenes, so opening
/// a file never turns them on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features {
    pub textures: bool,
    pub pbr: bool,
    pub shadows: bool,
    pub reflections: bool,
    pub global_illumination: bool,
}

impl Features {
    pub fn any(self) -> bool {
        self != Self::default()
    }

    /// Surfaces are lit from the sun, instead of by the angle they are seen at.
    pub fn is_sunlit(self) -> bool {
        self.pbr || self.shadows || self.global_illumination
    }

    /// Rays continue after the first surface.
    pub fn has_bounces(self) -> bool {
        self.reflections || self.global_illumination
    }

    fn defines(self) -> String {
        [
            ("TEXTURES", self.textures),
            ("PBR", self.pbr),
            ("SHADOWS", self.shadows),
            ("REFLECTIONS", self.reflections),
            ("GLOBAL_ILLUMINATION", self.global_illumination),
        ]
        .map(|(name, enabled)| format!("#define {name} {}\n", enabled as u8))
        .concat()
    }
}

/// What a compiled shader can do: the features, and whether it separates the light with noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Variant {
    features: Features,
    denoise: bool,
}

impl Variant {
    fn fragment_shader(self) -> String {
        format!(
            "{COMMON_GLSL}{}#define DENOISE {}\n{ADVANCED_GLSL}",
            self.features.defines(),
            self.denoise as u8
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rendering {
    pub features: Features,
    /// Light paths per pixel in each frame.
    pub samples: u32,
    /// Surfaces a light path can visit after the first one.
    pub bounces: u32,
    /// Filter the noise of the light that bounces.
    pub denoise: bool,
}

impl Default for Rendering {
    fn default() -> Self {
        Self {
            features: Features::default(),
            samples: 1,
            bounces: 3,
            denoise: false,
        }
    }
}

impl Rendering {
    fn variant(&self) -> Variant {
        Variant {
            features: self.features,
            // Without bounces there is nothing to filter.
            denoise: self.denoise && self.features.has_bounces(),
        }
    }

    /// Frames until the image is finished.
    pub fn final_frames(&self) -> u32 {
        let samples = if self.features.has_bounces() || self.features.shadows {
            FINAL_SAMPLES
        } else {
            FINAL_EDGE_SAMPLES
        };
        samples.div_ceil(self.samples.max(1))
    }
}

/// Images to draw on, in linear light.
struct Target {
    pass: RenderPass,
    textures: Vec<TextureId>,
}

/// The image being accumulated. Each frame reads one target and writes the other.
struct History {
    frames: [Target; 2],
    filter: Option<FilterTargets>,
    size: (usize, usize),
}

struct FilterTargets {
    steps: [Target; 2],
    image: Target,
}

/// What the previous frame showed, to find its points in the next one.
struct Past {
    /// Everything that changes the light, apart from the time.
    light: Vec<[f32; 4]>,
    camera: [Vec4; 5],
    delays: Vec<Vec4>,
}

pub struct AdvancedRenderer {
    /// Compiled on demand. `None` if the driver rejected the shader.
    pipelines: HashMap<Variant, Option<Pipeline>>,
    /// Passes of the noise filter: prepare, average, and put together.
    filter: Option<[Pipeline; 3]>,
    vertices: BufferId,
    indices: BufferId,
    history: Option<History>,
    frames: u32,
    /// Frames drawn since the program started, for the random numbers.
    drawn_frames: u32,
    past: Option<Past>,
    /// Everything that determines the image, to know when it changes.
    last_inputs: (Rendering, Vec<[f32; 4]>),
    library: TextureLibrary,
    atlas: Texture2D,
    atlas_maps: Vec<Maps>,
    atlas_tiles: Vec<[Tile; 2]>,
    materials: Texture2D,
    material_bytes: Vec<u8>,
    messages: Vec<String>,
}

impl AdvancedRenderer {
    pub fn new() -> Self {
        let context = unsafe { get_internal_gl() }.quad_context;
        let corners: [[f32; 3]; 4] = [
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
        ];
        let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        Self {
            pipelines: HashMap::new(),
            filter: None,
            vertices: context.new_buffer(
                BufferType::VertexBuffer,
                BufferUsage::Immutable,
                BufferSource::slice(&corners),
            ),
            indices: context.new_buffer(
                BufferType::IndexBuffer,
                BufferUsage::Immutable,
                BufferSource::slice(&indices),
            ),
            history: None,
            frames: 0,
            drawn_frames: 0,
            past: None,
            last_inputs: (Rendering::default(), Vec::new()),
            library: TextureLibrary::default(),
            atlas: nearest_texture(1, 1, &[255; 4]),
            atlas_maps: Vec::new(),
            atlas_tiles: Vec::new(),
            materials: nearest_texture(1, 1, &[0; 4]),
            material_bytes: Vec::new(),
            messages: Vec::new(),
        }
    }

    /// Frames added to the current image.
    pub fn frames(&self) -> u32 {
        self.frames
    }

    pub fn take_messages(&mut self) -> Vec<String> {
        let mut messages = std::mem::take(&mut self.messages);
        messages.extend(self.library.take_errors());
        messages
    }

    /// Whether the shader for this is ready. Compiling it takes a few seconds.
    pub fn is_compiled(&self, rendering: &Rendering) -> bool {
        self.pipelines.contains_key(&rendering.variant())
    }

    /// Whether this can be used on this computer. Compiles the shader the first time. The noise
    /// filter is turned off in `rendering` if it is the only thing that does not work.
    pub fn is_supported(&mut self, rendering: &mut Rendering) -> bool {
        if self.pipeline(rendering.variant()).is_some() {
            return true;
        }
        rendering.denoise && {
            rendering.denoise = false;
            self.pipeline(rendering.variant()).is_some()
        }
    }

    fn pipeline(&mut self, variant: Variant) -> Option<Pipeline> {
        if let Some(pipeline) = self.pipelines.get(&variant) {
            return *pipeline;
        }
        let compiled = compile(variant).and_then(|pipeline| {
            if variant.denoise && self.filter.is_none() {
                self.filter = Some(compile_filter()?);
            }
            Ok(pipeline)
        });
        let pipeline = compiled
            .map_err(|error| {
                // The details are long and only useful to fix the shader.
                eprintln!("{error}");
                self.messages.push(
                    if variant.denoise {
                        "This graphics card does not support the noise filter."
                    } else {
                        "This graphics card does not support these rendering options, so the \
                         basic image is shown."
                    }
                    .to_owned(),
                );
            })
            .ok();
        self.pipelines.insert(variant, pipeline);
        pipeline
    }

    /// Prepares the materials of the objects, in order, and returns the uniforms that locate the
    /// atlas and the table.
    pub fn prepare_materials(
        &mut self,
        objects: &[(&SceneObject, &Material)],
        textures: bool,
    ) -> Vec4 {
        let default = Surface::default();
        let sources: Vec<(&Material, &Surface)> = objects
            .iter()
            .flat_map(|(object, material)| {
                let surfaces = match object {
                    SceneObject::Mesh(mesh) => mesh.surfaces.as_slice(),
                    _ => std::slice::from_ref(&default),
                };
                surfaces.iter().map(move |surface| (*material, surface))
            })
            .collect();
        let mut bytes = Vec::with_capacity(sources.len() * TEXELS_PER_MATERIAL * 4);
        if textures {
            let surfaces: Vec<Surface> = sources
                .iter()
                .map(|(material, surface)| material.apply(surface))
                .collect();
            let mut maps: Vec<Maps> = Vec::new();
            for surface in &surfaces {
                if !surface.maps.is_empty() && !maps.contains(&surface.maps) {
                    maps.push(surface.maps.clone());
                }
            }
            if maps != self.atlas_maps {
                self.update_atlas(maps);
            }
            for (surface, (material, file)) in surfaces.iter().zip(&sources) {
                let tiles = self
                    .atlas_maps
                    .iter()
                    .position(|maps| *maps == surface.maps)
                    .map(|index| self.atlas_tiles[index])
                    .filter(|tiles| tiles.iter().any(|tile| tile.size > 0));
                bytes.extend(match tiles {
                    Some(tiles) => encode_material(surface, tiles),
                    None => encode_material(&material.apply_without_maps(file), Default::default()),
                });
            }
        } else {
            for (material, file) in &sources {
                bytes.extend(encode_material(
                    &material.apply_without_maps(file),
                    Default::default(),
                ));
            }
        }
        let height = (bytes.len() / 4).div_ceil(MATERIALS_WIDTH).max(1);
        bytes.resize(MATERIALS_WIDTH * height * 4, 0);
        if bytes != self.material_bytes {
            self.materials = nearest_texture(MATERIALS_WIDTH as u16, height as u16, &bytes);
            self.material_bytes = bytes;
            self.restart();
        }
        Vec4::new(
            self.atlas.width(),
            self.atlas.height(),
            MATERIALS_WIDTH as f32,
            height as f32,
        )
    }

    fn update_atlas(&mut self, maps: Vec<Maps>) {
        let found: Vec<_> = maps.iter().map(|maps| self.library.get(maps)).collect();
        let atlas = build_atlas(&found.iter().flatten().cloned().collect::<Vec<_>>());
        let mut tiles = atlas.tiles.iter();
        self.atlas_tiles = found
            .iter()
            .map(|set| match set {
                Some(_) => *tiles.next().expect("the atlas has every set"),
                None => [Tile::default(); 2],
            })
            .collect();
        self.atlas = Texture2D::from_rgba8(atlas.width, atlas.height, &atlas.bytes);
        self.atlas.set_filter(FilterMode::Linear);
        self.atlas_maps = maps;
        self.restart();
    }

    /// Forgets the previous frames.
    fn restart(&mut self) {
        self.frames = 0;
        self.past = None;
    }

    /// Adds a frame to the image, or starts a new one if the uniforms have changed, and returns
    /// it in linear light. `is_same` tells whether the meshes are the ones of the last frame.
    pub fn render(
        &mut self,
        rendering: &Rendering,
        uniforms: &mut Uniforms,
        mesh_data: &Texture2D,
        spectrum: &Texture2D,
        size: (usize, usize),
        is_same: bool,
    ) -> Texture2D {
        let variant = rendering.variant();
        let Some(Some(pipeline)) = self.pipelines.get(&variant).copied() else {
            unreachable!("the caller checks that the rendering is supported");
        };
        let mut internal = unsafe { get_internal_gl() };
        // What macroquad has pending must be drawn before changing the render pass.
        internal.flush();
        let context = internal.quad_context;
        if self.history.as_ref().is_none_or(|history| {
            history.size != size || history.filter.is_some() != variant.denoise
        }) {
            if let Some(old) = self.history.take() {
                old.delete(context);
            }
            self.history = Some(History::new(context, size, variant.denoise));
            self.restart();
        }
        let inputs = (*rendering, raw_uniforms(uniforms));
        let has_changed = inputs != self.last_inputs || !is_same;
        if has_changed {
            if inputs.0 != self.last_inputs.0 || !is_same {
                self.past = None;
            }
            self.last_inputs = inputs;
            self.frames = 0;
        }
        let past = Past::new(uniforms);
        uniforms.extend(past_uniforms(
            self.past.as_ref(),
            &past,
            self.drawn_frames % RANDOM_FRAMES,
        ));
        add_frame_uniforms(uniforms, self.frames);

        let history = self.history.as_ref().expect("created above");
        let target = self.frames_target();
        let previous = &history.frames[1 - target];
        let mut images = vec![
            mesh_data.raw_miniquad_id(),
            spectrum.raw_miniquad_id(),
            self.materials.raw_miniquad_id(),
            self.atlas.raw_miniquad_id(),
        ];
        images.extend(&previous.textures);
        let target = &history.frames[target];
        self.draw(
            context,
            &pipeline,
            target.pass,
            images,
            &raw_uniforms(uniforms),
        );
        let mut image = target.textures[0];
        if let (Some(filter), Some(targets)) = (&self.filter, &history.filter) {
            let size = |step: f32| [[size.0 as f32, size.1 as f32, step, 0.0]];
            let [direct, diffuse, mirror, guide, diffuse_tint, mirror_tint] = target.textures[..]
            else {
                unreachable!("the filter needs every layer");
            };
            let images = |light: &[TextureId]| {
                vec![direct, light[0], light[1], guide, diffuse_tint, mirror_tint]
            };
            let [first, second] = &targets.steps;
            let (mut source, mut destination) = (second, first);
            self.draw(
                context,
                &filter[0],
                destination.pass,
                images(&[diffuse, mirror]),
                &size(0.0),
            );
            for step in FILTER_STEPS {
                (source, destination) = (destination, source);
                self.draw(
                    context,
                    &filter[1],
                    destination.pass,
                    images(&source.textures),
                    &size(step),
                );
            }
            self.draw(
                context,
                &filter[2],
                targets.image.pass,
                images(&destination.textures),
                &size(0.0),
            );
            image = targets.image.textures[0];
        }
        self.frames += 1;
        self.drawn_frames = self.drawn_frames.wrapping_add(1);
        self.past = Some(past);
        Texture2D::from_miniquad_texture(image)
    }

    /// The target that the next frame writes.
    fn frames_target(&self) -> usize {
        self.drawn_frames as usize % 2
    }

    fn draw(
        &self,
        context: &mut dyn RenderingBackend,
        pipeline: &Pipeline,
        pass: RenderPass,
        images: Vec<TextureId>,
        uniforms: &[[f32; 4]],
    ) {
        context.begin_pass(Some(pass), PassAction::Nothing);
        context.apply_pipeline(pipeline);
        context.apply_bindings(&Bindings {
            vertex_buffers: vec![self.vertices],
            index_buffer: self.indices,
            images,
        });
        context
            .apply_uniforms_from_bytes(uniforms.as_ptr().cast(), std::mem::size_of_val(uniforms));
        context.draw(0, 6, 1);
        context.end_render_pass();
    }
}

impl Target {
    fn new(context: &mut dyn RenderingBackend, size: (usize, usize), layers: usize) -> Self {
        let textures: Vec<TextureId> = (0..layers)
            .map(|_| {
                context.new_render_texture(TextureParams {
                    width: size.0 as u32,
                    height: size.1 as u32,
                    format: TextureFormat::RGBA16F,
                    min_filter: Filter::Nearest,
                    mag_filter: Filter::Nearest,
                    ..Default::default()
                })
            })
            .collect();
        Self {
            pass: context.new_render_pass_mrt(&textures, None, None),
            textures,
        }
    }
}

impl History {
    fn new(context: &mut dyn RenderingBackend, size: (usize, usize), denoise: bool) -> Self {
        let layers = if denoise { LAYERS } else { 1 };
        Self {
            frames: [(); 2].map(|()| Target::new(context, size, layers)),
            filter: denoise.then(|| FilterTargets {
                steps: [(); 2].map(|()| Target::new(context, size, 2)),
                image: Target::new(context, size, 1),
            }),
            size,
        }
    }

    fn delete(self, context: &mut dyn RenderingBackend) {
        let filter = self
            .filter
            .into_iter()
            .flat_map(|filter| filter.steps.into_iter().chain([filter.image]));
        for target in self.frames.into_iter().chain(filter) {
            // This deletes the textures too.
            context.delete_render_pass(target.pass);
        }
    }
}

const CAMERA_UNIFORMS: [&str; 5] = [
    "u_camera",
    "u_camera_velocity",
    "u_ray_plane",
    "u_step_x",
    "u_step_y",
];

impl Past {
    fn new(uniforms: &Uniforms) -> Self {
        let mut light = Vec::new();
        let mut delays = vec![Vec4::ZERO; MAX_SCENE_OBJECTS / 4];
        for (name, values) in uniforms {
            if CAMERA_UNIFORMS.contains(name) {
                continue;
            }
            // The delay that hides the travel time of the light depends on the camera.
            let is_delayed = *name == "u_f";
            for (index, value) in values.iter().enumerate() {
                let mut value = *value;
                if is_delayed {
                    delays[index / 4][index % 4] = value.z;
                    value.z = 0.0;
                }
                light.push(value.to_array());
            }
        }
        Self {
            light,
            camera: CAMERA_UNIFORMS.map(|name| uniform(uniforms, name)),
            delays,
        }
    }
}

fn uniform(uniforms: &Uniforms, name: &str) -> Vec4 {
    uniforms
        .iter()
        .find(|(other, _)| *other == name)
        .expect("the renderer sets every uniform")
        .1[0]
}

/// What the shader needs to find in the previous frame the points it sees now.
fn past_uniforms(
    past: Option<&Past>,
    present: &Past,
    frame: u32,
) -> [(&'static str, Vec<Vec4>); 7] {
    let past = past.filter(|past| past.light == present.light);
    let reused_frames = past.map_or(0.0, |past| {
        if past.camera[0].w == present.camera[0].w {
            REUSED_FRAMES
        } else {
            REUSED_FRAMES_WITH_MOTION
        }
    });
    let past = past.unwrap_or(present);
    let [camera, velocity, plane, step_x, step_y] = past.camera.map(|value| vec![value]);
    [
        ("u_past_camera", camera),
        ("u_past_velocity", velocity),
        ("u_past_plane", plane),
        ("u_past_step_x", step_x),
        ("u_past_step_y", step_y),
        ("u_past_delays", past.delays.clone()),
        (
            "u_denoise",
            vec![Vec4::new(frame as f32, reused_frames, 0.0, 0.0)],
        ),
    ]
}

fn nearest_texture(width: u16, height: u16, bytes: &[u8]) -> Texture2D {
    let texture = Texture2D::from_rgba8(width, height, bytes);
    texture.set_filter(FilterMode::Nearest);
    texture
}

fn compile(variant: Variant) -> Result<Pipeline, String> {
    let mut images = vec![
        "u_mesh_data",
        "u_spectrum",
        "u_materials",
        "u_atlas",
        "u_previous",
    ];
    if variant.denoise {
        images.extend([
            "u_previous_diffuse",
            "u_previous_mirror",
            "u_previous_guide",
            "u_previous_diffuse_tint",
            "u_previous_mirror_tint",
        ]);
    }
    compile_shader(&variant.fragment_shader(), &images, uniform_layout())
}

fn compile_filter() -> Result<[Pipeline; 3], String> {
    let compile = |pass: usize| {
        compile_shader(
            &format!("#version 100\n#define PASS {pass}\n{DENOISE_GLSL}"),
            &[
                "u_direct",
                "u_diffuse",
                "u_mirror",
                "u_guide",
                "u_diffuse_tint",
                "u_mirror_tint",
            ],
            vec![UniformDesc::new("u_filter", UniformType::Float4)],
        )
    };
    Ok([compile(0)?, compile(1)?, compile(2)?])
}

fn compile_shader(
    fragment: &str,
    images: &[&str],
    uniforms: Vec<UniformDesc>,
) -> Result<Pipeline, String> {
    let context = unsafe { get_internal_gl() }.quad_context;
    let shader = context
        .new_shader(
            ShaderSource::Glsl {
                vertex: VERTEX_GLSL,
                fragment,
            },
            ShaderMeta {
                images: images.iter().map(|&name| name.to_owned()).collect(),
                uniforms: UniformBlockLayout { uniforms },
            },
        )
        .map_err(|error| error.to_string())?;
    Ok(context.new_pipeline(
        &[BufferLayout::default()],
        &[VertexAttribute::new("position", VertexFormat::Float3)],
        shader,
        PipelineParams::default(),
    ))
}

/// The uniforms of the basic shader and the ones only used here.
fn uniform_layout() -> Vec<UniformDesc> {
    let mut layout = crate::gpu::uniform_layout();
    layout.extend([
        UniformDesc::new("u_g", UniformType::Float4).array(MAX_SCENE_OBJECTS),
        UniformDesc::new("u_atlas_info", UniformType::Float4),
        UniformDesc::new("u_quality", UniformType::Float4),
        UniformDesc::new("u_lamps", UniformType::Float4).array(2 * MAX_LAMPS),
        UniformDesc::new("u_past_camera", UniformType::Float4),
        UniformDesc::new("u_past_velocity", UniformType::Float4),
        UniformDesc::new("u_past_plane", UniformType::Float4),
        UniformDesc::new("u_past_step_x", UniformType::Float4),
        UniformDesc::new("u_past_step_y", UniformType::Float4),
        UniformDesc::new("u_past_delays", UniformType::Float4).array(MAX_SCENE_OBJECTS / 4),
        UniformDesc::new("u_denoise", UniformType::Float4),
    ]);
    layout
}

/// Moves the rays inside their pixels, which smooths the edges, and numbers the frame.
fn add_frame_uniforms(uniforms: &mut Uniforms, frame: u32) {
    let value = |name: &str| {
        uniforms
            .iter()
            .position(|(other, _)| *other == name)
            .expect("the renderer sets every uniform")
    };
    let [plane, step_x, step_y, quality] =
        ["u_ray_plane", "u_step_x", "u_step_y", "u_quality"].map(value);
    // Evenly spread offsets (M. Roberts). The first one is the center of the pixel.
    let offset = |step: f64| ((0.5 + frame as f64 * step).fract() - 0.5) as f32;
    let shift = uniforms[step_x].1[0] * offset(0.754_877_666_246_692_8)
        + uniforms[step_y].1[0] * offset(0.569_840_290_998_053_2);
    uniforms[plane].1[0] += shift;
    uniforms[quality].1[0].x = frame as f32;
}

/// Where the main lamps are, so that light paths look for them: center at t = 0 and radius, then
/// velocity and probability of each one.
pub fn lamps(objects: &[(&SceneObject, &Material)]) -> Vec<Vec4> {
    let mut lamps: Vec<(f64, &SceneObject, f64)> = objects
        .iter()
        .filter_map(|(object, material)| {
            let emission = match object {
                SceneObject::Mesh(mesh) => mesh
                    .surfaces
                    .iter()
                    .map(|surface| material.apply(surface).emission)
                    .fold(0.0, f64::max),
                _ => material.apply(&Surface::default()).emission,
            };
            let radius = object.bounding_radius()?;
            let color = object.color();
            let power = emission * radius * radius * (color.x + color.y + color.z);
            (power > 0.0).then_some((power, *object, radius))
        })
        .collect();
    lamps.sort_by(|a, b| b.0.total_cmp(&a.0));
    lamps.truncate(MAX_LAMPS);
    let total: f64 = lamps.iter().map(|(power, ..)| power).sum();
    let mut uniforms: Vec<Vec4> = lamps
        .iter()
        .flat_map(|(power, object, radius)| {
            let (center, velocity) = (object.anchor(), object.velocity());
            [(center, *radius), (velocity, power / total)].map(|(vector, w)| {
                Vec4::new(vector.x as f32, vector.y as f32, vector.z as f32, w as f32)
            })
        })
        .collect();
    uniforms.resize(2 * MAX_LAMPS, Vec4::ZERO);
    uniforms
}

fn encode_material(surface: &Surface, [color, maps]: [Tile; 2]) -> [u8; 4 * TEXELS_PER_MATERIAL] {
    let byte = |value: f64| (value * 255.0).round() as u8;
    // Dim lights need more precision than a byte has.
    let [emission_high, emission_low] =
        ((surface.emission / MAX_EMISSION * 65535.0).round() as u16).to_be_bytes();
    let corner = |tile: Tile| {
        let ([x_high, x_low], [y_high, y_low]) = (tile.x.to_be_bytes(), tile.y.to_be_bytes());
        [x_high, x_low, y_high, y_low]
    };
    let size = |tile: Tile| tile.size.checked_ilog2().map_or(0, |log| log as u8 + 1);
    let texels: [[u8; 4]; TEXELS_PER_MATERIAL] = [
        [
            byte(surface.metallic),
            byte(surface.roughness),
            emission_high,
            emission_low,
        ],
        corner(color),
        corner(maps),
        [size(color), size(maps), 0, 0],
    ];
    std::array::from_fn(|index| texels[index / 4][index % 4])
}

#[cfg(test)]
mod tests {
    use super::{
        add_frame_uniforms, encode_material, lamps, uniform_layout, Features, Rendering,
        ADVANCED_GLSL,
    };
    use crate::gpu::COMMON_GLSL;
    use crate::material::{Material, Surface};
    use crate::math::Vec3;
    use crate::scene::{SceneObject, Sphere};
    use crate::textures::Tile;
    use macroquad::prelude::vec4;

    #[test]
    fn every_feature_is_off_by_default() {
        assert!(!Rendering::default().features.any());
    }

    #[test]
    fn uploaded_uniforms_match_the_ones_the_shader_declares() {
        let source = format!("{COMMON_GLSL}{ADVANCED_GLSL}");
        let mut declared: Vec<_> = source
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
    fn each_feature_changes_only_its_own_switch() {
        let features = Features {
            reflections: true,
            ..Features::default()
        };
        assert_eq!(features.defines().matches(" 1\n").count(), 1);
        assert!(features.defines().contains("#define REFLECTIONS 1\n"));
        assert!(features.has_bounces() && !features.is_sunlit());
    }

    #[test]
    fn rays_stay_inside_their_pixel_and_start_at_its_center() {
        let mut average = vec4(0.0, 0.0, 0.0, 0.0);
        for frame in 0..64 {
            let mut uniforms = vec![
                ("u_ray_plane", vec![vec4(5.0, 5.0, 0.0, 0.0)]),
                ("u_step_x", vec![vec4(1.0, 0.0, 0.0, 0.0)]),
                ("u_step_y", vec![vec4(0.0, 1.0, 0.0, 0.0)]),
                ("u_quality", vec![vec4(0.0, 1.0, 2.0, 0.1)]),
            ];
            add_frame_uniforms(&mut uniforms, frame);
            let offset = uniforms[0].1[0] - vec4(5.0, 5.0, 0.0, 0.0);
            assert!(offset.x.abs() <= 0.5 && offset.y.abs() <= 0.5);
            assert!(frame != 0 || offset.length() == 0.0);
            assert_eq!(uniforms[3].1[0].x, frame as f32);
            average += offset / 64.0;
        }
        assert!(average.length() < 0.03);
    }

    #[test]
    fn the_brightest_lamps_share_the_light_paths() {
        let sphere = |x: f64, radius: f64| {
            SceneObject::Sphere(Sphere::new(
                Vec3::new(x, 0.0, 0.0),
                radius,
                0.0,
                0.0,
                Vec3::default(),
                Vec3::new(1.0, 1.0, 1.0),
            ))
        };
        let (small, large) = (sphere(1.0, 1.0), sphere(2.0, 2.0));
        let lit = Material {
            emission: Some(1.0),
            ..Material::default()
        };
        let uniforms = lamps(&[
            (&small, &lit),
            (&small, &Material::default()),
            (&large, &lit),
        ]);
        assert_eq!(uniforms[0], vec4(2.0, 0.0, 0.0, 2.0));
        assert!((uniforms[1].w - 0.8).abs() < 1.0e-6 && (uniforms[3].w - 0.2).abs() < 1.0e-6);
        assert_eq!(uniforms[4..], [vec4(0.0, 0.0, 0.0, 0.0); 4]);
    }

    #[test]
    fn materials_are_encoded_in_bytes() {
        let surface = Surface {
            metallic: 1.0,
            roughness: 0.2,
            emission: 50.0,
            ..Surface::default()
        };
        let tile = Tile {
            x: 513,
            y: 2,
            size: 512,
        };
        assert_eq!(
            encode_material(&surface, [tile, Tile::default()]),
            [255, 51, 128, 0, 2, 1, 0, 2, 0, 0, 0, 0, 10, 0, 0, 0]
        );
    }
}
