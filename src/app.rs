//! Application state, input handling, and the frame loop.

use crate::advanced::Rendering;
use crate::camera_path::{pose_at, Pose};
use crate::gpu::{mesh_data_dimensions, mesh_texel_count, Appearance, GpuRenderer};
use crate::math::{Camera, PhysicsMode, Vec3};
use crate::obj::load_obj_mesh;
use crate::scene::{MeshObject, SceneObject, MAX_SCENE_OBJECTS};
use crate::scene_file::{to_vector, NamedObject, Scene, View};
use crate::ui;
use macroquad::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

const CAMERA_ACCELERATION: f64 = 24.0;
const CAMERA_BRAKING: f64 = 18.0;
const CAMERA_INITIAL_MAX_SPEED_FRACTION: f64 = 0.5;
const CAMERA_MAX_SPEED_FRACTION: f64 = 0.99;
/// Growth of the top speed per wheel notch, and its smallest change as a fraction of `c`.
const CAMERA_SPEED_WHEEL_FACTOR: f64 = 1.2;
const CAMERA_SPEED_WHEEL_MIN_STEP: f64 = 0.02;
/// Rapidity per wheel notch when the speed of light is the limit.
const CAMERA_RAPIDITY_WHEEL_STEP: f64 = 0.15;
const CAMERA_TURN_SPEED: f64 = 1.5;
const CAMERA_MOUSE_SENSITIVITY: f64 = 0.003;
const MAX_RENDER_PIXELS: usize = 4_000_000;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "tga"];
const NOTICE_SECONDS: f64 = 6.0;
const SPEED_NOTICE_SECONDS: f64 = 1.5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Scene,
    Physics,
    Light,
    View,
    Render,
}

/// Message shown for a few seconds.
pub struct Notice {
    pub text: String,
    pub is_error: bool,
    expires: f64,
}

/// Something that would discard the current scene, so it may need confirmation.
#[derive(Clone)]
pub enum Action {
    Replace(Box<Scene>, Option<PathBuf>),
    Quit,
}

/// What a file dialog is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Open,
    SaveAs,
    /// Images for the selected object.
    Texture,
    NormalMap,
}

pub struct App {
    /// The scene being edited. Its `camera` field is only updated when saving.
    pub scene: Scene,
    pub camera: Camera,
    pub path: Option<PathBuf>,
    pub selected: Option<usize>,
    pub tab: Tab,
    pub menu_open: bool,
    pub help_open: bool,
    pub paused: bool,
    /// Whether the camera goes along the path of the scene, if it has one.
    pub follow_path: bool,
    pub rendering: Rendering,
    /// Percentages of the window resolution, without the optional features and with them.
    pub render_scales: [f32; 2],
    pub render_size: (usize, usize),
    /// Part of the window the panels leave free, where the scene is drawn.
    pub viewport: Rect,
    pub camera_max_speed: f64,
    pub notice: Option<Notice>,
    pub pending: Option<Action>,
    pub dialog_open: bool,
    /// Frames since some optional features were chosen that are not compiled yet.
    pub frames_before_compiling: u32,
    renderer: GpuRenderer,
    dirty: bool,
    quit: bool,
    /// Objects as last loaded or saved, to detect unsaved changes.
    saved_objects: String,
    camera_velocity: Vec3,
    /// Where the path last put the camera.
    pose: Option<Pose>,
    looking: bool,
    skip_mouse_delta: bool,
    picked: (Sender<PickResult>, Receiver<PickResult>),
}

type PickResult = (Pick, Option<PathBuf>);

/// What the interface did with this frame's input.
#[derive(Clone, Copy, Default)]
struct Focus {
    pointer: bool,
    keyboard: bool,
    any_event: bool,
}

impl App {
    pub fn new() -> Self {
        egui_macroquad::cfg(ui::apply_theme);
        prevent_quit();
        let scene = Scene::default();
        let mut app = Self {
            camera: scene.camera.camera(1, 1),
            camera_max_speed: scene.physics.light_speed * CAMERA_INITIAL_MAX_SPEED_FRACTION,
            scene,
            path: None,
            selected: None,
            tab: Tab::Scene,
            menu_open: true,
            help_open: false,
            paused: true,
            follow_path: true,
            rendering: Rendering::default(),
            // The optional features smooth the edges by themselves.
            render_scales: [200.0, 100.0],
            render_size: (1, 1),
            viewport: Rect::new(0.0, 0.0, 1.0, 1.0),
            notice: None,
            pending: None,
            dialog_open: false,
            renderer: GpuRenderer::new(1, 1)
                .expect("Failed to initialize the GPU raytracer shader"),
            frames_before_compiling: 0,
            dirty: true,
            quit: false,
            saved_objects: String::new(),
            camera_velocity: Vec3::default(),
            pose: None,
            looking: false,
            skip_mouse_delta: true,
            picked: channel(),
        };
        app.saved_objects = app.objects_text();
        app
    }

    /// Runs one frame. Returns `false` when the application should close.
    pub fn frame(&mut self) -> bool {
        self.receive_files();
        if is_quit_requested() {
            self.set_menu_open(true);
            self.request(Action::Quit);
        }
        let mut focus = Focus::default();
        egui_macroquad::ui(|context| {
            ui::show(context, self);
            focus = Focus {
                pointer: context.wants_pointer_input(),
                keyboard: context.wants_keyboard_input(),
                any_event: context.input(|input| !input.events.is_empty()),
            };
        });
        // Every edit comes from an input event, so this catches all of them.
        self.dirty |= self.menu_open && focus.any_event;
        self.handle_shortcuts(focus);
        self.move_camera(focus);
        self.advance_time();
        self.follow_camera_path();
        self.render();
        egui_macroquad::draw();
        !self.quit
    }

    pub fn set_menu_open(&mut self, open: bool) {
        self.menu_open = open;
        self.looking = false;
        self.skip_mouse_delta = true;
        set_cursor_grab(!open);
        show_mouse(open);
    }

    pub fn notify(&mut self, text: impl Into<String>, is_error: bool) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error,
            expires: get_time() + NOTICE_SECONDS,
        });
    }

    pub fn is_ignored(&self, object: &SceneObject) -> bool {
        !object.is_valid_for_mode(self.scene.physics.mode, self.scene.physics.light_speed)
    }

    /// Whether the camera is moving by itself.
    pub fn is_following_path(&self) -> bool {
        self.follow_path && !self.scene.camera.path.is_empty()
    }

    pub fn camera_speed(&self) -> f64 {
        self.camera_velocity.norm()
    }

    pub fn camera_speed_limit(&self) -> f64 {
        camera_speed_limit(self.scene.physics.light_speed)
    }

    pub fn render_scale(&mut self) -> &mut f32 {
        &mut self.render_scales[self.rendering.features.any() as usize]
    }

    /// Progress of an image that improves while nothing moves: frames done and needed.
    pub fn refinement(&self) -> (u32, u32) {
        (
            self.renderer.accumulated_frames(),
            self.rendering.final_frames(),
        )
    }

    /// Adds an object and selects it, unless the scene is full.
    pub fn add_object(&mut self, added: NamedObject) {
        if self.scene.objects.len() >= MAX_SCENE_OBJECTS {
            self.notify(
                format!("The scene is full ({MAX_SCENE_OBJECTS} objects)."),
                true,
            );
            return;
        }
        let texels: usize = self
            .scene
            .objects
            .iter()
            .map(|named| &named.object)
            .chain([&added.object])
            .map(|object| match object {
                SceneObject::Mesh(mesh) => mesh_texel_count(mesh),
                _ => 0,
            })
            .sum();
        if let Err(error) = mesh_data_dimensions(texels) {
            self.notify(error, true);
            return;
        }
        self.scene.objects.push(added);
        self.selected = Some(self.scene.objects.len() - 1);
        self.dirty = true;
    }

    /// A point a few units ahead of the camera, where new objects appear.
    pub fn placement(&self) -> Vec3 {
        self.camera.position() + self.camera.forward() * 6.0
    }

    /// Opens a scene (`.toml`) or adds a mesh (`.obj`), depending on the extension.
    pub fn open_path(&mut self, path: &Path) {
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase());
        match extension.as_deref() {
            Some("toml") => match Scene::load(path) {
                Ok(scene) => {
                    self.request(Action::Replace(Box::new(scene), Some(path.to_path_buf())))
                }
                Err(error) => self.notify(format!("Could not open the scene. {error}"), true),
            },
            Some("obj") => {
                let file = path.to_string_lossy();
                match load_obj_mesh(&file, Path::new(""), self.placement()) {
                    Ok((mesh, note)) => {
                        let name = path
                            .file_stem()
                            .map_or("Mesh".into(), |stem| stem.to_string_lossy());
                        let count = mesh.triangles.len();
                        self.notify(format!("{name}: {count} triangles. {note}"), false);
                        self.add_object(NamedObject::new(&name, upright(mesh)));
                    }
                    Err(error) => self.notify(format!("Could not import the mesh. {error}"), true),
                }
            }
            Some(extension) if IMAGE_EXTENSIONS.contains(&extension) => {
                if self.selected.is_some() {
                    self.set_image(Pick::Texture, path);
                    if !self.rendering.features.textures {
                        self.notify(
                            "Turn on Textures in the Render tab to see the image.",
                            false,
                        );
                    }
                } else {
                    self.notify("Select an object to give it that image as a texture.", true);
                }
            }
            _ => self.notify(
                "Only .toml scenes, .obj meshes and images can be opened.",
                true,
            ),
        }
    }

    /// Runs an action, asking first if it would lose edits.
    pub fn request(&mut self, action: Action) {
        if self.has_unsaved_changes() {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }

    pub fn perform(&mut self, action: Action) {
        self.pending = None;
        match action {
            Action::Quit => self.quit = true,
            Action::Replace(scene, path) => {
                let (width, height) = self.render_size;
                self.camera = scene.camera.camera(width, height);
                self.camera_velocity = Vec3::default();
                self.camera_max_speed =
                    scene.physics.light_speed * CAMERA_INITIAL_MAX_SPEED_FRACTION;
                self.scene = *scene;
                self.path = path;
                self.selected = None;
                self.paused = !self.scene.time.playing;
                self.follow_path = true;
                self.pose = None;
                self.saved_objects = self.objects_text();
                self.dirty = true;
            }
        }
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.objects_text() != self.saved_objects
    }

    pub fn save(&mut self) {
        match self.path.clone() {
            Some(path) => self.save_to(&path),
            None => self.pick_file(Pick::SaveAs),
        }
    }

    fn save_to(&mut self, path: &Path) {
        if !self.is_following_path() {
            self.scene.camera.start_from(&self.camera);
        }
        match self.scene.save(path) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.saved_objects = self.objects_text();
                self.notify(format!("Saved {}", path.display()), false);
            }
            Err(error) => self.notify(format!("Could not save the scene. {error}"), true),
        }
    }

    fn objects_text(&self) -> String {
        let scene = Scene {
            objects: self.scene.objects.clone(),
            // The rest of the camera changes all the time.
            camera: View {
                look_at: self.scene.camera.look_at,
                path: self.scene.camera.path.clone(),
                ..View::default()
            },
            ..Scene::empty()
        };
        scene.to_text(Path::new("")).unwrap_or_default()
    }

    /// Shows the system file dialog without blocking the animation.
    pub fn pick_file(&mut self, pick: Pick) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let sender = self.picked.0.clone();
        let current = self.path.clone();
        let show = move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(directory) = current.as_deref().and_then(Path::parent) {
                dialog = dialog.set_directory(directory);
            }
            let path = match pick {
                Pick::SaveAs => {
                    let name = current
                        .as_deref()
                        .and_then(Path::file_name)
                        .map_or("scene.toml".into(), |name| name.to_string_lossy());
                    dialog
                        .add_filter("Scene", &["toml"])
                        .set_file_name(name)
                        .save_file()
                        .map(with_scene_extension)
                }
                Pick::Open => dialog
                    .add_filter("Scenes and meshes", &["toml", "obj"])
                    .pick_file(),
                Pick::Texture | Pick::NormalMap => {
                    dialog.add_filter("Images", &IMAGE_EXTENSIONS).pick_file()
                }
            };
            // The receiver only disappears when the application closes.
            let _ = sender.send((pick, path));
        };
        // macOS only allows dialogs on the main thread.
        if cfg!(target_os = "macos") {
            show();
        } else {
            std::thread::spawn(show);
        }
    }

    fn receive_files(&mut self) {
        while let Ok((pick, path)) = self.picked.1.try_recv() {
            self.dialog_open = false;
            let Some(path) = path else {
                continue;
            };
            match pick {
                Pick::Open => self.open_path(&path),
                Pick::SaveAs => self.save_to(&path),
                Pick::Texture | Pick::NormalMap => self.set_image(pick, &path),
            }
        }
        for file in get_dropped_files() {
            if let Some(path) = file.path {
                self.open_path(&path);
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|notice| notice.expires < get_time())
        {
            self.notice = None;
        }
    }

    /// Gives an image to the selected object.
    fn set_image(&mut self, pick: Pick, path: &Path) {
        let Some(named) = self
            .selected
            .and_then(|index| self.scene.objects.get_mut(index))
        else {
            return;
        };
        let file = Some(path.to_string_lossy().into_owned());
        if pick == Pick::NormalMap {
            named.material.normal_map = file;
        } else {
            named.material.texture = file;
        }
        self.dirty = true;
    }

    fn handle_shortcuts(&mut self, focus: Focus) {
        if focus.keyboard || self.pending.is_some() {
            return;
        }
        if control_down() && self.menu_open {
            if is_key_pressed(KeyCode::S) {
                self.save();
            } else if is_key_pressed(KeyCode::O) {
                self.pick_file(Pick::Open);
            }
            return;
        }
        if is_key_pressed(KeyCode::Escape) && self.help_open {
            self.help_open = false;
        } else if is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::M) {
            self.set_menu_open(!self.menu_open);
        }
        if is_key_pressed(KeyCode::F1) || is_key_pressed(KeyCode::H) {
            self.help_open = !self.help_open;
        }
        if is_key_pressed(KeyCode::Space) {
            self.paused = !self.paused;
        }
        if is_key_pressed(KeyCode::C) {
            if self.scene.camera.path.is_empty() {
                self.notify(
                    "This scene has no camera path. You can make one in the View tab.",
                    false,
                );
            } else {
                self.follow_path = !self.follow_path;
            }
        }
        let physics = &mut self.scene.physics;
        for (key, mode) in [
            (KeyCode::Key1, PhysicsMode::Instantaneous),
            (KeyCode::Key2, PhysicsMode::Galilean),
            (KeyCode::Key3, PhysicsMode::RelativisticInstantaneous),
            (KeyCode::Key4, PhysicsMode::Relativistic),
        ] {
            if is_key_pressed(key) {
                physics.mode = mode;
                self.dirty = true;
            }
        }
        if is_key_pressed(KeyCode::T) {
            physics.center_delay = !physics.center_delay;
            self.dirty = true;
        }
        if is_key_pressed(KeyCode::V) {
            physics.camera_velocity = !physics.camera_velocity;
            self.dirty = true;
        }
        if is_key_pressed(KeyCode::B) {
            self.scene.light.doppler = self.scene.light.doppler.next();
            self.dirty = true;
        }
        let step = key_axis(KeyCode::Period, KeyCode::Comma);
        if step != 0.0 {
            self.paused = true;
            self.step_time(step * get_frame_time() as f64);
        }
    }

    /// With the menu open, holding the right mouse button over the scene looks around.
    fn move_camera(&mut self, focus: Focus) {
        if self.menu_open {
            if is_mouse_button_pressed(MouseButton::Right) && !focus.pointer {
                self.looking = true;
                self.skip_mouse_delta = true;
            }
            self.looking &= is_mouse_button_down(MouseButton::Right);
        } else {
            self.looking = true;
        }
        let steering = self.pending.is_none()
            && !focus.keyboard
            && !(self.menu_open && control_down() && !self.looking);
        let delta = get_frame_time() as f64;
        let mut direction = Vec3::default();
        if steering {
            let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            direction = self.camera.movement_direction(
                key_axis(KeyCode::W, KeyCode::S),
                key_axis(KeyCode::D, KeyCode::A),
                shift as i32 as f64 - control_down() as i32 as f64,
            );
            let turn = CAMERA_TURN_SPEED * delta;
            let is_moving = direction != Vec3::default();
            let mut yaw = key_axis(KeyCode::Left, KeyCode::Right) * turn;
            let mut pitch = key_axis(KeyCode::Up, KeyCode::Down) * turn;
            if self.looking {
                let mouse = mouse_delta_position();
                if !self.skip_mouse_delta {
                    let pixels = 0.5 * CAMERA_MOUSE_SENSITIVITY;
                    yaw += mouse.x as f64 * screen_width() as f64 * pixels;
                    pitch += mouse.y as f64 * screen_height() as f64 * pixels;
                }
                self.skip_mouse_delta = false;
            }
            if self.is_following_path() {
                // In flight, touching the mouse is not enough to leave the path.
                let is_steering = is_moving || (self.menu_open && (yaw != 0.0 || pitch != 0.0));
                if !is_steering {
                    return;
                }
                self.follow_path = false;
                self.notify(
                    "You control the camera now. Press C to return to its path.",
                    false,
                );
            }
            let (_, wheel) = mouse_wheel();
            if wheel != 0.0 && (self.looking || !focus.pointer) {
                self.camera_max_speed = adjust_camera_max_speed(
                    self.camera_max_speed,
                    wheel as f64,
                    self.scene.physics.light_speed,
                    self.scene.physics.camera_velocity,
                );
                let beta = self.camera_max_speed / self.scene.physics.light_speed;
                self.notice = Some(Notice {
                    text: format!("Top speed {beta:.2} c"),
                    is_error: false,
                    expires: get_time() + SPEED_NOTICE_SECONDS,
                });
            }
            if yaw != 0.0 || pitch != 0.0 {
                self.camera.rotate(yaw, pitch);
                self.dirty = true;
            }
        }
        if self.is_following_path() {
            return;
        }
        if self.scene.physics.camera_velocity {
            self.camera_max_speed = self.camera_max_speed.min(self.camera_speed_limit());
        }
        let previous = self.camera_velocity;
        let delta = delta.min(0.1);
        let velocity = update_camera_velocity(previous, direction, delta, self.camera_max_speed);
        let speed = velocity.norm();
        self.camera_velocity = if speed > self.camera_max_speed {
            velocity * (self.camera_max_speed / speed)
        } else {
            velocity
        };
        self.camera.translate(self.camera_velocity * delta);
        self.dirty |= previous.norm() > 0.0 || self.camera_velocity.norm() > 0.0;
    }

    /// Puts the camera where the path of the scene says, with the velocity it has there.
    fn follow_camera_path(&mut self) {
        let Scene {
            camera: view,
            time,
            physics,
            ..
        } = &self.scene;
        if !self.follow_path {
            self.pose = None;
            return;
        }
        let Some(pose) = pose_at(view, time.current, physics) else {
            return;
        };
        if self.pose == Some(pose) {
            return;
        }
        let (width, height) = self.render_size;
        self.camera = Camera::new(
            pose.position,
            pose.forward,
            0.0,
            pose.fov,
            height,
            width as f64 / height as f64,
        );
        self.camera_velocity = pose.velocity;
        self.pose = Some(pose);
        self.dirty = true;
    }

    fn advance_time(&mut self) {
        if !self.paused && self.pending.is_none() {
            self.step_time(get_frame_time() as f64);
        }
    }

    /// Moves the clock by real seconds, wrapping around the ends of the timeline.
    fn step_time(&mut self, seconds: f64) {
        let boost = if is_key_down(KeyCode::F) { 2.0 } else { 1.0 };
        let time = &mut self.scene.time;
        time.current += seconds * time.speed * boost;
        if time.current > time.end {
            time.current = time.start;
        } else if time.current < time.start {
            time.current = time.end;
        }
        self.dirty = true;
    }

    fn render(&mut self) {
        if self.renderer.is_ready(&self.rendering) {
            self.frames_before_compiling = 0;
        } else {
            self.frames_before_compiling += 1;
        }
        // Compiling blocks the window, so the interface gets some frames to say it first.
        let is_waiting = (1..=3).contains(&self.frames_before_compiling);
        let size = render_dimensions(self.viewport.w, self.viewport.h, *self.render_scale());
        if size != self.render_size && !is_waiting {
            self.render_size = size;
            self.camera.set_resolution(size.0, size.1);
            self.renderer.resize(size.0, size.1);
            self.dirty = true;
        }
        if !is_waiting && (self.dirty || self.renderer.is_refining()) {
            let Scene {
                physics,
                time,
                light,
                sky,
                ..
            } = &self.scene;
            let camera_velocity =
                if physics.camera_velocity && physics.mode.camera_velocity_applies() {
                    self.camera_velocity
                } else {
                    Vec3::default()
                };
            self.renderer.render(
                &self.camera,
                self.scene
                    .objects
                    .iter()
                    .map(|named| (&named.object, &named.material)),
                physics.mode,
                physics.light_speed,
                physics.effective_ray_speed(),
                time.current,
                physics.center_delay,
                camera_velocity,
                Appearance {
                    skybox_mode: sky.background,
                    skybox_color: to_vector(sky.color),
                    doppler_mode: light.doppler,
                    sun: light.sun(),
                    exposure: light.exposure.exp2(),
                    ambient: light.ambient,
                    rendering: self.rendering,
                },
            );
            self.dirty = false;
            let messages = self.renderer.take_messages();
            if !messages.is_empty() {
                self.notify(messages.join("\n"), true);
            }
        }
        clear_background(BLACK);
        self.renderer.draw(self.viewport);
        draw_orientation_gizmo(&self.camera, self.viewport);
    }
}

/// OBJ files usually have +Y pointing up, while up is +Z here.
pub fn upright(mut mesh: MeshObject) -> SceneObject {
    mesh.omega2 = std::f64::consts::FRAC_PI_2;
    let mut object = SceneObject::Mesh(mesh);
    object.refresh();
    object
}

fn with_scene_extension(path: PathBuf) -> PathBuf {
    let is_scene = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"));
    if is_scene {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".toml");
        name.into()
    }
}

fn control_down() -> bool {
    is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl)
}

fn render_dimensions(window_width: f32, window_height: f32, scale_percent: f32) -> (usize, usize) {
    let scale = (scale_percent / 100.0).clamp(0.25, 2.0) as f64;
    let mut width = (window_width as f64 * scale).round().max(1.0);
    let mut height = (window_height as f64 * scale).round().max(1.0);
    let pixel_count = width * height;
    if pixel_count > MAX_RENDER_PIXELS as f64 {
        let correction = (MAX_RENDER_PIXELS as f64 / pixel_count).sqrt();
        width = (width * correction).floor().max(1.0);
        height = (height * correction).floor().max(1.0);
    }
    (
        (width as usize).min(u16::MAX as usize),
        (height as usize).min(u16::MAX as usize),
    )
}

fn update_camera_velocity(current: Vec3, movement_input: Vec3, delta: f64, max_speed: f64) -> Vec3 {
    if delta <= 0.0 {
        return current;
    }

    let target = movement_input.normalized() * max_speed;
    if target.norm_squared() <= f64::EPSILON {
        let speed = current.norm();
        if speed <= CAMERA_BRAKING * delta {
            Vec3::default()
        } else {
            current * ((speed - CAMERA_BRAKING * delta) / speed)
        }
    } else {
        let difference = target - current;
        let difference_length = difference.norm();
        let max_change = CAMERA_ACCELERATION * delta;
        if difference_length <= max_change {
            target
        } else {
            current + difference * (max_change / difference_length)
        }
    }
}

fn camera_speed_limit(light_speed: f64) -> f64 {
    light_speed.max(0.0) * CAMERA_MAX_SPEED_FRACTION
}

fn adjust_camera_max_speed(
    current: f64,
    wheel_delta: f64,
    light_speed: f64,
    enforce_physical_limit: bool,
) -> f64 {
    let wheel_steps = if wheel_delta.abs() >= 10.0 {
        wheel_delta / 120.0
    } else {
        wheel_delta
    }
    .clamp(-4.0, 4.0);
    if enforce_physical_limit {
        // Even steps of rapidity get finer and finer near the speed of light.
        let limit = camera_speed_limit(light_speed);
        let rapidity = (current.min(limit) / light_speed).atanh();
        let updated = (rapidity + wheel_steps * CAMERA_RAPIDITY_WHEEL_STEP).max(0.0);
        (updated.tanh() * light_speed).min(limit)
    } else {
        let scaled = current * CAMERA_SPEED_WHEEL_FACTOR.powf(wheel_steps);
        let shifted = current + wheel_steps * CAMERA_SPEED_WHEEL_MIN_STEP * light_speed;
        if wheel_steps > 0.0 {
            scaled.max(shifted)
        } else {
            scaled.min(shifted).max(0.0)
        }
    }
}

fn key_axis(positive: KeyCode, negative: KeyCode) -> f64 {
    (if is_key_down(positive) { 1.0 } else { 0.0 })
        - (if is_key_down(negative) { 1.0 } else { 0.0 })
}

fn draw_orientation_gizmo(camera: &Camera, area: Rect) {
    let center = vec2(
        (area.right() - 64.0).max(52.0),
        (area.bottom() - 58.0).max(52.0),
    );
    draw_circle(center.x, center.y, 48.0, Color::new(0.0, 0.0, 0.0, 0.55));
    draw_circle_lines(
        center.x,
        center.y,
        48.0,
        1.0,
        Color::new(0.8, 0.8, 0.8, 0.45),
    );
    draw_text(
        "WORLD",
        center.x - 14.0,
        center.y - 54.0,
        12.0,
        Color::new(0.85, 0.85, 0.85, 0.8),
    );

    for (axis, label, base_color) in [
        (Vec3::new(1.0, 0.0, 0.0), "X", RED),
        (Vec3::new(0.0, 1.0, 0.0), "Y", GREEN),
        (Vec3::new(0.0, 0.0, 1.0), "Z", BLUE),
    ] {
        let view = camera.view_coordinates(axis);
        let projected = vec2(view.x as f32, -view.y as f32);
        let visibility = if view.z < 0.0 { 0.45 } else { 1.0 };
        let color = Color::new(
            base_color.r * visibility,
            base_color.g * visibility,
            base_color.b * visibility,
            1.0,
        );
        let length = projected.length() * 38.0;

        if length < 12.0 {
            draw_circle(center.x, center.y, 4.0, color);
            draw_text(label, center.x + 7.0, center.y - 5.0, 16.0, color);
            continue;
        }

        let direction = projected.normalize();
        let end = center + projected * 38.0;
        let perpendicular = vec2(-direction.y, direction.x);
        let arrow_base = end - direction * 9.0;
        draw_line(center.x, center.y, end.x, end.y, 3.0, color);
        draw_triangle(
            end,
            arrow_base + perpendicular * 4.0,
            arrow_base - perpendicular * 4.0,
            color,
        );
        let label_position = end + direction * 7.0 + vec2(2.0, -2.0);
        draw_text(label, label_position.x, label_position.y, 16.0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        adjust_camera_max_speed, camera_speed_limit, render_dimensions, update_camera_velocity,
        with_scene_extension, MAX_RENDER_PIXELS,
    };
    use crate::math::Vec3;
    use std::path::PathBuf;

    #[test]
    fn saved_scenes_always_get_the_scene_extension() {
        for (given, expected) in [
            ("a/race", "a/race.toml"),
            ("race.v2", "race.v2.toml"),
            ("race.TOML", "race.TOML"),
        ] {
            assert_eq!(
                with_scene_extension(PathBuf::from(given)),
                PathBuf::from(expected)
            );
        }
    }

    #[test]
    fn camera_accelerates_and_brakes_gradually() {
        let accelerated =
            update_camera_velocity(Vec3::default(), Vec3::new(1.0, 0.0, 0.0), 0.1, 12.0);
        let coasting = update_camera_velocity(accelerated, Vec3::default(), 0.1, 12.0);

        assert!((accelerated.norm() - 2.4).abs() < 1.0e-10);
        assert!((coasting.norm() - 0.6).abs() < 1.0e-10);
    }

    #[test]
    fn mouse_wheel_changes_camera_max_speed_with_limits() {
        assert!(adjust_camera_max_speed(2.5, 1.0, 5.0, false) > 2.5);
        assert!(adjust_camera_max_speed(2.5, -1.0, 5.0, false) < 2.5);
        // A notch counts the same whether the system reports 1 or 120.
        let notch = adjust_camera_max_speed(2.5, 1.0, 5.0, false);
        assert!((notch - 3.0).abs() < 1.0e-10);
        assert_eq!(notch, adjust_camera_max_speed(2.5, 120.0, 5.0, false));
        assert!((adjust_camera_max_speed(notch, -1.0, 5.0, false) - 2.5).abs() < 1.0e-10);
        // It can stop and start again.
        assert_eq!(adjust_camera_max_speed(0.05, -1.0, 5.0, false), 0.0);
        assert!(adjust_camera_max_speed(0.0, 1.0, 5.0, false) > 0.0);

        let mut speed = 2.5;
        let mut notches = 0;
        while speed < camera_speed_limit(5.0) {
            let faster = adjust_camera_max_speed(speed, 1.0, 5.0, true);
            assert!(faster > speed && faster <= 4.95);
            speed = faster;
            notches += 1;
        }
        assert!((10..=20).contains(&notches));
        assert!(adjust_camera_max_speed(speed, -1.0, 5.0, true) < speed);
        assert_eq!(adjust_camera_max_speed(0.1, -1.0, 5.0, true), 0.0);
        assert_eq!(camera_speed_limit(5.0), 4.95);
        assert_eq!(camera_speed_limit(20.0), 19.8);
    }

    #[test]
    fn render_dimensions_follow_window_size_and_scale() {
        assert_eq!(render_dimensions(1120.0, 480.0, 50.0), (560, 240));

        let (width, height) = render_dimensions(3840.0, 2160.0, 200.0);
        assert!(width * height <= MAX_RENDER_PIXELS);
        assert!(((width as f64 / height as f64) - (3840.0 / 2160.0)).abs() < 0.002);

        assert_eq!(
            render_dimensions(1120.0, 480.0, 1000.0),
            render_dimensions(1120.0, 480.0, 200.0)
        );
    }
}
