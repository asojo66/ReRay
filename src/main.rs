mod gpu;
mod math;
mod scene;

use gpu::{mesh_data_dimensions, GpuRenderer, SkyboxMode};
use macroquad::prelude::*;
use macroquad::ui::{hash, root_ui, Ui};
use math::{Camera, PhysicsMode, Vec3, C};
use scene::{
    default_scene, Cube, MeshObject, MeshTriangle, Plane, Rectangle, SceneObject, Sphere,
    MAX_SCENE_OBJECTS,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

const WIDTH: usize = 560;
const HEIGHT: usize = 240;
const START_TIME: f64 = -1.0;
const END_TIME: f64 = 3.0;
const CAMERA_ACCELERATION: f64 = 24.0;
const CAMERA_BRAKING: f64 = 18.0;
const CAMERA_INITIAL_MAX_SPEED_FRACTION: f64 = 0.5;
const CAMERA_MAX_SPEED_FRACTION: f64 = 0.99;
const CAMERA_SPEED_WHEEL_STEP: f64 = 0.05;
const CAMERA_TURN_SPEED: f64 = 1.5;
const CAMERA_MOUSE_SENSITIVITY: f64 = 0.003;
const MAX_RENDER_PIXELS: usize = 4_000_000;
const MENU_X: f32 = 10.0;
const MENU_Y: f32 = 34.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTab {
    Display,
    Physics,
    Objects,
}

fn window_conf() -> Conf {
    Conf {
        window_title: "Relativistic Raytracer".to_owned(),
        window_width: (WIDTH * 2) as i32,
        window_height: (HEIGHT * 2) as i32,
        window_resizable: true,
        platform: macroquad::window::miniquad::conf::Platform {
            apple_gfx_api: macroquad::window::miniquad::conf::AppleGfxApi::Metal,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut camera = Camera::new(
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.0),
        0.0,
        120.0,
        HEIGHT,
        WIDTH as f64 / HEIGHT as f64,
    );
    let mut light_speed = C as f32;
    let mut camera_max_speed = light_speed as f64 * CAMERA_INITIAL_MAX_SPEED_FRACTION;
    let mut ray_speed = C as f32;
    let mut start_time = START_TIME;
    let mut end_time = END_TIME;
    let mut start_time_text = START_TIME.to_string();
    let mut end_time_text = END_TIME.to_string();
    let mut render_scale = 200.0_f32;
    let mut objects = default_scene(light_speed as f64);
    let mut object_ids = (0..objects.len() as u64).collect::<Vec<_>>();
    let mut next_object_id = object_ids.len() as u64;
    let mut editor_tab = EditorTab::Display;
    let mut menu_open = false;
    let mut menu_width = 420.0_f32;
    let mut resizing_menu = false;
    let mut render_width = 1;
    let mut render_height = 1;
    let mut gpu_renderer = GpuRenderer::new(render_width, render_height)
        .expect("Failed to initialize the GPU raytracer shader");
    let mut render_dirty = true;
    let mut time = start_time;
    let mut paused = true;
    let mut mode = PhysicsMode::Instantaneous;
    let mut center_delay_compensation = false;
    let mut camera_velocity_enabled = false;
    let mut skybox_mode = SkyboxMode::Stars;
    let mut skybox_color = Vec3::new(0.01, 0.015, 0.04);
    let mut obj_path = String::new();
    let mut obj_status = String::new();
    let mut last_camera_velocity = Vec3::default();
    let mut camera_motion_velocity = Vec3::default();
    let mut suppress_mouse_delta = true;
    let mut numeric_inputs = HashMap::new();
    set_cursor_grab(true);
    show_mouse(false);

    loop {
        if is_key_pressed(KeyCode::Escape) {
            set_cursor_grab(false);
            show_mouse(true);
            break;
        }
        let frame_delta = get_frame_time() as f64;
        let movement_delta = frame_delta.clamp(0.0, 0.1);
        let mut camera_movement_input = Vec3::default();
        let time_delta = scaled_time_delta(frame_delta, is_key_down(KeyCode::F));
        let mut frame_time_changed = false;
        let menu_toggled = is_key_pressed(KeyCode::M);
        if menu_toggled {
            menu_open = !menu_open;
            set_cursor_grab(!menu_open);
            show_mouse(menu_open);
            if !menu_open {
                suppress_mouse_delta = true;
            }
        }
        let menu_height = (screen_height() - MENU_Y - 10.0).max(120.0);
        let resize_handle = Rect::new(
            MENU_X + menu_width + 3.0,
            MENU_Y + menu_height - 34.0,
            12.0,
            24.0,
        );
        if menu_open {
            let (mouse_x, mouse_y) = mouse_position();
            if is_mouse_button_pressed(MouseButton::Left)
                && resize_handle.contains(vec2(mouse_x, mouse_y))
            {
                resizing_menu = true;
            }
            if resizing_menu && is_mouse_button_down(MouseButton::Left) {
                menu_width =
                    (mouse_x - MENU_X - 4.0).clamp(300.0, (screen_width() - 40.0).max(300.0));
            }
            if is_mouse_button_released(MouseButton::Left) {
                resizing_menu = false;
            }
        } else {
            resizing_menu = false;
        }

        if !menu_open {
            let forward = key_axis(KeyCode::W, KeyCode::S);
            let right = key_axis(KeyCode::D, KeyCode::A);
            let rising = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
            let falling = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
            let yaw_axis = key_axis(KeyCode::Left, KeyCode::Right);
            let pitch_axis = key_axis(KeyCode::Up, KeyCode::Down);
            let (_, wheel_y) = mouse_wheel();
            if wheel_y.abs() > f32::EPSILON {
                camera_max_speed = adjust_camera_max_speed(
                    camera_max_speed,
                    wheel_y as f64,
                    light_speed as f64,
                    camera_velocity_enabled,
                );
            }
            let mouse_delta = if suppress_mouse_delta {
                vec2(0.0, 0.0)
            } else {
                mouse_delta_position()
            };
            suppress_mouse_delta = false;
            let mouse_yaw =
                mouse_delta.x as f64 * screen_width() as f64 * 0.5 * CAMERA_MOUSE_SENSITIVITY;
            let mouse_pitch =
                mouse_delta.y as f64 * screen_height() as f64 * 0.5 * CAMERA_MOUSE_SENSITIVITY;
            if forward != 0.0
                || right != 0.0
                || rising != falling
                || yaw_axis != 0.0
                || pitch_axis != 0.0
                || mouse_yaw != 0.0
                || mouse_pitch != 0.0
            {
                render_dirty = true;
            }
            let vertical = match (rising, falling) {
                (true, false) => 1.0,
                (false, true) => -1.0,
                _ => 0.0,
            };
            camera_movement_input = camera.movement_direction(forward, right, vertical);
            let yaw = yaw_axis * CAMERA_TURN_SPEED * frame_delta + mouse_yaw;
            let pitch = pitch_axis * CAMERA_TURN_SPEED * frame_delta + mouse_pitch;
            camera.rotate(yaw, pitch);

            if is_key_pressed(KeyCode::Space) {
                paused = !paused;
            }
            if is_key_pressed(KeyCode::Key1) {
                mode = PhysicsMode::Instantaneous;
                render_dirty = true;
            } else if is_key_pressed(KeyCode::Key2) {
                mode = PhysicsMode::Galilean;
                render_dirty = true;
            } else if is_key_pressed(KeyCode::Key3) {
                mode = PhysicsMode::RelativisticInstantaneous;
                render_dirty = true;
            } else if is_key_pressed(KeyCode::Key4) {
                mode = PhysicsMode::Relativistic;
                render_dirty = true;
            }
            if is_key_pressed(KeyCode::T) {
                center_delay_compensation = !center_delay_compensation;
                render_dirty = true;
            }
            if is_key_pressed(KeyCode::V) {
                camera_velocity_enabled = !camera_velocity_enabled;
                render_dirty = true;
            }
            if is_key_down(KeyCode::Comma) {
                time -= time_delta;
                frame_time_changed = true;
            }
            if is_key_down(KeyCode::Period) {
                time += time_delta;
                frame_time_changed = true;
            }
            if !paused && !is_key_down(KeyCode::Comma) && !is_key_down(KeyCode::Period) {
                time += time_delta;
                frame_time_changed = true;
            }
        } else if !paused {
            time += time_delta;
            frame_time_changed = true;
        }
        if camera_velocity_enabled {
            camera_max_speed = camera_max_speed.min(camera_speed_limit(light_speed as f64));
        }
        camera_motion_velocity = update_camera_velocity(
            camera_motion_velocity,
            camera_movement_input,
            movement_delta,
            camera_max_speed,
        );
        let camera_motion_speed = camera_motion_velocity.norm();
        if camera_motion_speed > camera_max_speed {
            camera_motion_velocity = camera_motion_velocity.normalized() * camera_max_speed;
        }
        let camera_displacement = camera_motion_velocity * movement_delta;
        camera.translate(camera_displacement);
        if camera_displacement.norm() > 1.0e-8 {
            render_dirty = true;
        }
        render_dirty |= frame_time_changed;
        let mut camera_velocity = if camera_velocity_enabled && mode.camera_velocity_applies() {
            camera_motion_velocity
        } else {
            Vec3::default()
        };
        if matches!(
            mode,
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous
        ) {
            let max_observer_speed = light_speed as f64 * 0.99;
            let observer_speed = camera_velocity.norm();
            if observer_speed > max_observer_speed {
                camera_velocity = camera_velocity.normalized() * max_observer_speed;
            }
        }
        if (camera_velocity - last_camera_velocity).norm() > 1.0e-5 {
            render_dirty = true;
        }
        last_camera_velocity = camera_velocity;
        if time > end_time {
            time = start_time;
            render_dirty = true;
        } else if time < start_time {
            time = end_time;
            render_dirty = true;
        }

        let (target_width, target_height) =
            render_dimensions(screen_width(), screen_height(), render_scale);
        if target_width != render_width || target_height != render_height {
            render_width = target_width;
            render_height = target_height;
            camera.set_resolution(render_width, render_height);
            gpu_renderer.resize(render_width, render_height);
            render_dirty = true;
        }

        let effective_ray_speed = if mode == PhysicsMode::Relativistic {
            light_speed as f64
        } else {
            ray_speed as f64
        };
        let ignored_objects = objects
            .iter()
            .filter(|object| !object.is_valid_for_mode(mode, light_speed as f64))
            .count();
        if render_dirty {
            gpu_renderer.render(
                &camera,
                &objects,
                mode,
                light_speed as f64,
                effective_ray_speed,
                time,
                center_delay_compensation,
                camera_velocity,
                skybox_mode,
                skybox_color,
            );
            render_dirty = false;
        }

        clear_background(BLACK);
        gpu_renderer.draw(screen_width(), screen_height());
        if menu_open {
            draw_text(
                &format!(
                    "t={time:.2} {} | {} | render {}x{} @ {:.0}%",
                    if paused { "PAUSED" } else { "LIVE" },
                    mode.label(),
                    render_width,
                    render_height,
                    render_scale
                ),
                12.0,
                24.0,
                18.0,
                WHITE,
            );
        } else {
            draw_hidden_menu_hud(
                time,
                paused,
                mode,
                render_width,
                render_height,
                render_scale,
                ignored_objects,
                center_delay_compensation,
                camera_velocity_enabled,
                camera_max_speed,
                light_speed as f64,
            );
        }
        let fps_text = format!("FPS: {}", get_fps());
        let fps_width = measure_text(&fps_text, None, 18, 1.0).width;
        draw_text(
            &fps_text,
            (screen_width() - fps_width - 12.0).max(0.0),
            24.0,
            18.0,
            WHITE,
        );
        draw_orientation_gizmo(&camera, menu_open);

        let mut object_to_add = None;
        let mut object_to_remove = None;
        let mut obj_load_requested = false;
        if menu_open {
            root_ui().window(
                hash!("scene_editor"),
                vec2(MENU_X, MENU_Y),
                vec2(menu_width, menu_height),
                |ui| {
                    ui.label(None, "SCENE EDITOR  |  drag the handle on the right to resize");
                    if ui.button(
                        None,
                        if editor_tab == EditorTab::Display {
                            "[Display]"
                        } else {
                            "Display"
                        },
                    ) {
                        editor_tab = EditorTab::Display;
                    }
                    ui.same_line(0.0);
                    if ui.button(
                        None,
                        if editor_tab == EditorTab::Physics {
                            "[Physics]"
                        } else {
                            "Physics"
                        },
                    ) {
                        editor_tab = EditorTab::Physics;
                    }
                    ui.same_line(0.0);
                    if ui.button(
                        None,
                        if editor_tab == EditorTab::Objects {
                            "[Objects]"
                        } else {
                            "Objects"
                        },
                    ) {
                        editor_tab = EditorTab::Objects;
                    }
                    ui.separator();

                    match editor_tab {
                        EditorTab::Display => {
                            ui.label(None, "Rendering");
                            render_dirty |= slider(
                                ui,
                                hash!("render_scale"),
                                "Render scale (%)",
                                25.0..200.0,
                                &mut render_scale,
                                &mut numeric_inputs,
                            );
                            ui.label(None, "Background");
                            if ui.button(
                                None,
                                if skybox_mode == SkyboxMode::Stars {
                                    "[Procedural stars]"
                                } else {
                                    "Procedural stars"
                                },
                            ) {
                                skybox_mode = SkyboxMode::Stars;
                                render_dirty = true;
                            }
                            ui.same_line(0.0);
                            if ui.button(
                                None,
                                if skybox_mode == SkyboxMode::Solid {
                                    "[Solid color]"
                                } else {
                                    "Solid color"
                                },
                            ) {
                                skybox_mode = SkyboxMode::Solid;
                                render_dirty = true;
                            }
                            if skybox_mode == SkyboxMode::Solid {
                                render_dirty |= edit_vec3(
                                    ui,
                                    hash!("skybox_color"),
                                    "Sky color",
                                    &mut skybox_color,
                                    0.0,
                                    1.0,
                                    &mut numeric_inputs,
                                );
                            }
                            ui.label(
                                None,
                                &format!("Internal resolution: {render_width} x {render_height}"),
                            );
                            let camera_speed_status = if camera_velocity_enabled {
                                format!(
                                    "Camera max speed: {camera_max_speed:.3} / {:.3} (0.99c)",
                                    camera_speed_limit(light_speed as f64)
                                )
                            } else {
                                format!("Camera max speed: {camera_max_speed:.3} (uncapped)")
                            };
                            ui.label(None, &camera_speed_status);
                            ui.label(None, "FOV");
                            let mut fov_f32 = camera.fov as f32;
                            let changed = slider(
                                ui,
                                hash!("camera_fov"),
                                "Camera FOV (degrees)",
                                50.0..179.0,
                                &mut fov_f32,
                                &mut numeric_inputs,
                            );

                            if changed {
                                camera.fov = fov_f32 as f64;
                                camera.update_ray_plane();
                                render_dirty = true;
                            }
                        }
                        EditorTab::Physics => {
                            ui.label(None, "Propagation mode");
                            if ui.button(None, "1: Galilean instantaneous") {
                                mode = PhysicsMode::Instantaneous;
                                render_dirty = true;
                            }
                            if ui.button(None, "2: Galilean finite") {
                                mode = PhysicsMode::Galilean;
                                render_dirty = true;
                            }
                            if ui.button(None, "3: Lorentz instantaneous") {
                                mode = PhysicsMode::RelativisticInstantaneous;
                                render_dirty = true;
                            }
                            if ui.button(None, "4: Lorentz finite") {
                                mode = PhysicsMode::Relativistic;
                                render_dirty = true;
                            }
                            ui.separator();
                            if ui.button(
                                None,
                                if center_delay_compensation {
                                    "T: Center delay compensation [ON]"
                                } else {
                                    "T: Center delay compensation [OFF]"
                                },
                            ) {
                                center_delay_compensation = !center_delay_compensation;
                                render_dirty = true;
                            }
                            ui.label(None, "Finite-speed modes only; keeps object centers aligned.");
                            if ui.button(
                                None,
                                if camera_velocity_enabled {
                                    "V: Camera velocity [ON]"
                                } else {
                                    "V: Camera velocity [OFF]"
                                },
                            ) {
                                camera_velocity_enabled = !camera_velocity_enabled;
                                render_dirty = true;
                            }
                            ui.label(
                                None,
                                "Galilean finite and Lorentz modes; composes observer and ray velocities.",
                            );
                            if matches!(mode, PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous) {
                                ui.label(None, "Observer speed is capped at 0.99c in Lorentz modes.");
                            }
                            ui.separator();
                            render_dirty |= slider(
                                ui,
                                hash!("light_speed"),
                                "Light speed c",
                                1.0..20.0,
                                &mut light_speed,
                                &mut numeric_inputs,
                            );
                            if camera_velocity_enabled {
                                ui.label(
                                    None,
                                    &format!(
                                        "Camera max speed range: 0 to {:.3} (0.99c)",
                                        camera_speed_limit(light_speed as f64)
                                    ),
                                );
                            } else {
                                ui.label(None, "Camera max speed has no physical upper limit while V is OFF.");
                            }
                            render_dirty |= slider(
                                ui,
                                hash!("ray_speed"),
                                "Galilean ray speed",
                                0.1..20.0,
                                &mut ray_speed,
                                &mut numeric_inputs,
                            );
                            ui.input_text(
                                hash!("initial_time_input"),
                                "Initial time",
                                &mut start_time_text,
                            );
                            ui.input_text(
                                hash!("final_time_input"),
                                "Final time",
                                &mut end_time_text,
                            );
                            match parse_time_bounds(&start_time_text, &end_time_text) {
                                Ok((new_start, new_end)) => {
                                    if new_start != start_time || new_end != end_time {
                                        render_dirty = true;
                                    }
                                    start_time = new_start;
                                    end_time = new_end;
                                }
                                Err(message) => {
                                    ui.label(None, message);
                                }
                            }
                            ui.label(
                                None,
                                match mode {
                                    PhysicsMode::Galilean => {
                                        "Galilean: c unused; configured ray speed active."
                                    }
                                    PhysicsMode::Instantaneous => {
                                        "Galilean instantaneous: c and ray speed unused."
                                    }
                                    PhysicsMode::RelativisticInstantaneous => {
                                        "Lorentz instantaneous: c active; ray speed unused."
                                    }
                                    PhysicsMode::Relativistic => {
                                        "Lorentz finite: c active; ray speed tied to c."
                                    }
                                },
                            );
                            ui.label(None, "Hold F to run the simulation at 2x speed.");
                            if ignored_objects > 0 {
                                ui.label(
                                    None,
                                    &format!(
                                        "Warning: {ignored_objects} object(s) ignored in Lorentz modes; speed must be below c."
                                    ),
                                );
                            }
                            if ui.button(
                                None,
                                if paused {
                                    "Resume animation"
                                } else {
                                    "Pause animation"
                                },
                            ) {
                                paused = !paused;
                            }
                        }
                        EditorTab::Objects => {
                            ui.tree_node(hash!("obj_import"), "Import Wavefront .obj", |ui| {
                                ui.input_text(hash!("obj_path"), "File path", &mut obj_path);
                                if ui.button(None, "Load OBJ") {
                                    obj_load_requested = true;
                                }
                                ui.label(
                                    None,
                                        "Triangulated geometry; storage grows with the mesh (GPU memory permitting).",
                                );
                                if !obj_status.is_empty() {
                                    ui.label(None, &obj_status);
                                }
                            });
                            ui.label(None, "Add object");
                            if objects.len() >= MAX_SCENE_OBJECTS {
                                ui.label(None, "GPU scene limit reached (32 objects).");
                            } else {
                                if ui.button(None, "Add sphere") {
                                    object_to_add = Some(SceneObject::Sphere(Sphere::new(
                                        Vec3::new(7.0 + objects.len() as f64, 0.0, 1.0),
                                        1.0,
                                        0.0,
                                        0.0,
                                        Vec3::default(),
                                        Vec3::new(0.2, 0.7, 1.0),
                                    )));
                                }
                                if ui.button(None, "Add plane") {
                                    object_to_add = Some(SceneObject::Plane(Plane::new(
                                        Vec3::new(0.0, 0.0, 1.0),
                                        -1.0,
                                        Vec3::default(),
                                        0.0,
                                        0.0,
                                        Vec3::default(),
                                        Vec3::new(0.8, 0.8, 0.8),
                                    )));
                                }
                                if ui.button(None, "Add rectangle") {
                                    object_to_add = Some(SceneObject::Rectangle(Rectangle::new(
                                        Vec3::new(7.0 + objects.len() as f64, 0.0, 1.0),
                                        Vec3::new(0.0, 0.0, 1.0),
                                        2.0,
                                        2.0,
                                        Vec3::default(),
                                        0.0,
                                        0.0,
                                        Vec3::default(),
                                        Vec3::new(1.0, 0.7, 0.2),
                                    )));
                                }
                                if ui.button(None, "Add cube") {
                                    object_to_add = Some(SceneObject::Cube(Cube::new(
                                        Vec3::new(7.0 + objects.len() as f64, 0.0, 1.0),
                                        Vec3::default(),
                                        0.0,
                                        0.0,
                                        Vec3::new(2.0, 2.0, 2.0),
                                        Vec3::new(0.2, 0.9, 0.3),
                                    )));
                                }
                            }

                            ui.separator();
                            ui.label(None, "Scene objects (expand to edit)");
                            if objects.is_empty() {
                                ui.label(None, "No objects in the scene.");
                            }
                            for (index, object) in objects.iter_mut().enumerate() {
                                let ignored =
                                    !object.is_valid_for_mode(mode, light_speed as f64);
                                let title = if ignored {
                                    format!("{}: {} [IGNORED: v >= c]", index + 1, object.kind())
                                } else {
                                    format!("{}: {}", index + 1, object.kind())
                                };
                                ui.tree_node(
                                    hash!(object_ids[index], "object_expander"),
                                    &title,
                                    |ui| {
                                    if ignored {
                                        ui.label(
                                            None,
                                            "Ignored in Lorentz modes: speed must be below c.",
                                        );
                                    }
                                    if ui.button(None, "Remove this object") {
                                        object_to_remove = Some(index);
                                    }
                                    if edit_object(
                                        ui,
                                        object_ids[index],
                                        object,
                                        light_speed,
                                        &mut numeric_inputs,
                                    ) {
                                        object.refresh();
                                        render_dirty = true;
                                    }
                                    },
                                );
                                ui.separator();
                            }
                            if let Some(index) = object_to_remove {
                                if index < objects.len() {
                                    objects.remove(index);
                                    object_ids.remove(index);
                                    render_dirty = true;
                                }
                            }
                        }
                    }
                },
            );
            draw_resize_handle(resize_handle, resizing_menu);
        }
        if obj_load_requested {
            if objects.len() >= MAX_SCENE_OBJECTS {
                obj_status = format!("GPU scene limit reached ({MAX_SCENE_OBJECTS} objects).");
            } else {
                match load_obj_mesh(&obj_path, Vec3::new(6.0 + objects.len() as f64, 0.0, 1.0)) {
                    Ok(mesh) => {
                        let existing_triangle_count: usize =
                            objects.iter().map(SceneObject::mesh_triangle_count).sum();
                        match mesh_data_dimensions(existing_triangle_count + mesh.triangles.len()) {
                            Ok(_) => {
                                obj_status = format!(
                                    "Loaded {} ({} triangles). OBJ materials are not imported.",
                                    mesh.name,
                                    mesh.triangles.len()
                                );
                                object_to_add = Some(SceneObject::Mesh(mesh));
                            }
                            Err(error) => obj_status = error,
                        }
                    }
                    Err(error) => obj_status = format!("OBJ import failed: {error}"),
                }
            }
        }
        if let Some(object) = object_to_add {
            objects.push(object);
            object_ids.push(next_object_id);
            next_object_id += 1;
            render_dirty = true;
        }
        next_frame().await;
    }
}

fn load_obj_mesh(path: &str, position: Vec3) -> Result<MeshObject, String> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };
    let (models, _materials) = tobj::load_obj(path, &options).map_err(|error| error.to_string())?;
    let mut triangles = Vec::new();
    for model in models {
        let mesh = model.mesh;
        for indices in mesh.indices.chunks_exact(3) {
            let vertex = |index: u32| {
                let offset = index as usize * 3;
                Vec3::new(
                    mesh.positions[offset] as f64,
                    mesh.positions[offset + 1] as f64,
                    mesh.positions[offset + 2] as f64,
                )
            };
            triangles.push(MeshTriangle {
                a: vertex(indices[0]),
                b: vertex(indices[1]),
                c: vertex(indices[2]),
            });
        }
    }
    let name = Path::new(path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("OBJ mesh")
        .to_owned();
    MeshObject::from_triangles(name, position, triangles, Vec3::new(0.78, 0.82, 0.9))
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

fn draw_resize_handle(rect: Rect, active: bool) {
    let color = if active {
        Color::new(0.7, 0.8, 1.0, 0.95)
    } else {
        Color::new(0.45, 0.5, 0.6, 0.85)
    };
    draw_rectangle(rect.x, rect.y, rect.w, rect.h, color);
    for offset in [0.0, 4.0, 8.0] {
        draw_line(
            rect.x + 2.0 + offset,
            rect.y + 5.0,
            rect.x + 2.0 + offset,
            rect.y + rect.h - 5.0,
            1.0,
            BLACK,
        );
    }
}

fn draw_orientation_gizmo(camera: &Camera, menu_open: bool) {
    let center = vec2(
        (screen_width() - 64.0).max(52.0),
        if menu_open {
            (screen_height() - 58.0).max(52.0)
        } else {
            (screen_height() - 140.0).max(52.0)
        },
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
        center.x - 22.0,
        center.y - 34.0,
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

fn draw_hidden_menu_hud(
    time: f64,
    paused: bool,
    mode: PhysicsMode,
    render_width: usize,
    render_height: usize,
    render_scale: f32,
    ignored_objects: usize,
    center_delay_compensation: bool,
    camera_velocity_enabled: bool,
    camera_max_speed: f64,
    light_speed: f64,
) {
    let mut lines = vec![
        format!(
            "t={time:.2} {} | {} | Render: {render_width}x{render_height} ({render_scale:.0}%)",
            if paused { "PAUSED" } else { "LIVE" },
            mode.label()
        ),
        "Space: pause | ,/.: time | F: 2x | 1-4: physics | M: editor".to_owned(),
        "WASD: move | Shift/Ctrl: up/down | Arrows: look".to_owned(),
        format!(
            "T: center delay compensation {} (finite modes)",
            if center_delay_compensation {
                "ON"
            } else {
                "OFF"
            }
        ),
        format!(
            "V: camera velocity {} (Galilean finite / Lorentz)",
            if camera_velocity_enabled { "ON" } else { "OFF" }
        ),
        format!(
            "Wheel: camera max {camera_max_speed:.3}/{:.3} (0.99c)",
            camera_speed_limit(light_speed)
        ),
    ];
    if ignored_objects > 0 {
        lines.push(format!(
            "WARNING: {ignored_objects} object(s) ignored in Lorentz modes (speed must be below c)."
        ));
    }
    let available_width = (screen_width() - 24.0).max(1.0);
    let font_size = lines
        .iter()
        .map(|line| measure_text(line, None, 18, 1.0).width)
        .fold(0.0_f32, f32::max);
    let scale = (available_width / font_size.max(1.0)).min(1.0);
    let font_size = (18.0 * scale).max(10.0);
    let line_height = font_size + 4.0;
    let padding = 10.0;
    let panel_height = line_height * lines.len() as f32 + padding * 2.0;
    let top = screen_height() - panel_height;
    draw_rectangle(
        0.0,
        top,
        screen_width(),
        panel_height,
        Color::new(0.0, 0.0, 0.0, 0.72),
    );
    for (index, line) in lines.iter().enumerate() {
        draw_text(
            line,
            12.0,
            top + padding + font_size + index as f32 * line_height,
            font_size,
            WHITE,
        );
    }
}

fn slider(
    ui: &mut Ui,
    id: u64,
    label: &str,
    range: Range<f32>,
    value: &mut f32,
    numeric_inputs: &mut HashMap<u64, String>,
) -> bool {
    let min = range.start;
    let max = range.end;
    let slider_start = value.clamp(min, max);
    let mut slider_value = slider_start;
    ui.slider(id, label, range, &mut slider_value);

    let input_id = numeric_input_id(id);
    let mut changed = slider_value != slider_start;
    if changed {
        *value = slider_value;
        numeric_inputs.insert(input_id, value.to_string());
    }
    let input = numeric_inputs
        .entry(input_id)
        .or_insert_with(|| value.to_string());
    ui.input_text(input_id, "Value", input);
    match input.trim().parse::<f32>() {
        Ok(edited) => match validate_numeric_value(edited, label, min, max) {
            Ok(()) => {
                if edited != *value {
                    *value = edited;
                    changed = true;
                }
            }
            Err(message) => ui.label(None, message),
        },
        Err(_) => ui.label(None, "Enter a valid finite number."),
    }
    changed
}

fn validate_numeric_value(value: f32, label: &str, min: f32, max: f32) -> Result<(), &'static str> {
    if !value.is_finite() {
        return Err("Enter a valid finite number.");
    }
    if value < min || value > max {
        return Err("Value must be within the slider's range.");
    }
    if label == "Camera FOV (degrees)" && !(0.0 < value && value < 180.0) {
        return Err("FOV must be greater than 0 and less than 180 degrees.");
    }
    if matches!(label, "Radius" | "Width" | "Height") && value < 0.01 {
        return Err("Dimensions must be at least 0.01.");
    }
    if label.starts_with("Size ") && value < 0.01 {
        return Err("Dimensions must be at least 0.01.");
    }
    if min >= 0.0 && max <= 1.0 && !(0.0..=1.0).contains(&value) {
        return Err("Color components must be between 0 and 1.");
    }
    if min > 0.0 && value <= 0.0 {
        return Err("Value must be greater than zero.");
    }
    Ok(())
}

fn numeric_input_id(id: u64) -> u64 {
    hash!(id, "numeric_input")
}

fn parse_time_bounds(start: &str, end: &str) -> Result<(f64, f64), &'static str> {
    let start = start
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a valid numeric initial time.")?;
    let end = end
        .trim()
        .parse::<f64>()
        .map_err(|_| "Enter a valid numeric final time.")?;
    if !start.is_finite() || !end.is_finite() {
        return Err("Time values must be finite numbers.");
    }
    if end <= start {
        return Err("Final time must be greater than initial time.");
    }
    if start.abs() > f32::MAX as f64 || end.abs() > f32::MAX as f64 {
        return Err("Time values must fit the renderer's numeric range.");
    }
    Ok((start, end))
}

fn edit_scalar(
    ui: &mut Ui,
    id: u64,
    label: &str,
    value: &mut f64,
    min: f32,
    max: f32,
    numeric_inputs: &mut HashMap<u64, String>,
) -> bool {
    let mut edited = *value as f32;
    let changed = slider(ui, id, label, min..max, &mut edited, numeric_inputs);
    if changed {
        *value = edited as f64;
    }
    changed
}

fn edit_vec3(
    ui: &mut Ui,
    id: u64,
    label: &str,
    value: &mut Vec3,
    min: f32,
    max: f32,
    numeric_inputs: &mut HashMap<u64, String>,
) -> bool {
    let original = *value;
    ui.label(None, label);
    let mut changed = false;
    let x_label = format!("{label} x");
    let y_label = format!("{label} y");
    let z_label = format!("{label} z");
    changed |= edit_scalar(
        ui,
        hash!(id, "x"),
        &x_label,
        &mut value.x,
        min,
        max,
        numeric_inputs,
    );
    changed |= edit_scalar(
        ui,
        hash!(id, "y"),
        &y_label,
        &mut value.y,
        min,
        max,
        numeric_inputs,
    );
    changed |= edit_scalar(
        ui,
        hash!(id, "z"),
        &z_label,
        &mut value.z,
        min,
        max,
        numeric_inputs,
    );
    if label == "Normal" {
        if value.norm_squared() <= f64::EPSILON {
            *value = original;
            numeric_inputs.insert(numeric_input_id(hash!(id, "x")), original.x.to_string());
            numeric_inputs.insert(numeric_input_id(hash!(id, "y")), original.y.to_string());
            numeric_inputs.insert(numeric_input_id(hash!(id, "z")), original.z.to_string());
            ui.label(None, "Normal must have nonzero length.");
            return false;
        }
        if changed {
            *value = value.normalized();
            numeric_inputs.insert(numeric_input_id(hash!(id, "x")), value.x.to_string());
            numeric_inputs.insert(numeric_input_id(hash!(id, "y")), value.y.to_string());
            numeric_inputs.insert(numeric_input_id(hash!(id, "z")), value.z.to_string());
        }
    }
    changed
}

fn edit_object(
    ui: &mut Ui,
    object_id: u64,
    object: &mut SceneObject,
    light_speed: f32,
    numeric_inputs: &mut HashMap<u64, String>,
) -> bool {
    let id = hash!(object_id, "object");
    let mut changed = false;
    match object {
        SceneObject::Sphere(sphere) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "position"),
                "Position",
                &mut sphere.position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "radius"),
                "Radius",
                &mut sphere.radius,
                0.05,
                20.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut sphere.speed,
                -light_speed,
                light_speed,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut sphere.omega1,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut sphere.omega2,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut sphere.color,
                0.0,
                1.0,
                numeric_inputs,
            );
        }
        SceneObject::Plane(plane) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "normal"),
                "Normal",
                &mut plane.normal,
                -1.0,
                1.0,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "constant"),
                "Plane offset",
                &mut plane.constant,
                -20.0,
                20.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "pivot"),
                "Rotation pivot",
                &mut plane.rotation_position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut plane.speed,
                -light_speed,
                light_speed,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut plane.omega1,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut plane.omega2,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut plane.color,
                0.0,
                1.0,
                numeric_inputs,
            );
        }
        SceneObject::Rectangle(rectangle) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "position"),
                "Position",
                &mut rectangle.position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "normal"),
                "Normal",
                &mut rectangle.normal,
                -1.0,
                1.0,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "width"),
                "Width",
                &mut rectangle.width,
                0.05,
                30.0,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "height"),
                "Height",
                &mut rectangle.height,
                0.05,
                30.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "pivot"),
                "Rotation pivot",
                &mut rectangle.rotation_position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut rectangle.speed,
                -light_speed,
                light_speed,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut rectangle.omega1,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut rectangle.omega2,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut rectangle.color,
                0.0,
                1.0,
                numeric_inputs,
            );
        }
        SceneObject::Cube(cube) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "position"),
                "Position",
                &mut cube.position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "size"),
                "Size",
                &mut cube.size,
                0.05,
                20.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut cube.speed,
                -light_speed,
                light_speed,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut cube.theta,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut cube.phi,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut cube.color,
                0.0,
                1.0,
                numeric_inputs,
            );
        }
        SceneObject::Mesh(mesh) => {
            ui.label(None, &format!("Source: {}", mesh.name));
            changed |= edit_vec3(
                ui,
                hash!(id, "position"),
                "Position",
                &mut mesh.position,
                -30.0,
                30.0,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "scale"),
                "Scale",
                &mut mesh.scale,
                0.05,
                20.0,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut mesh.speed,
                -light_speed,
                light_speed,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut mesh.omega1,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut mesh.omega2,
                -3.14,
                3.14,
                numeric_inputs,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut mesh.color,
                0.0,
                1.0,
                numeric_inputs,
            );
        }
    }
    changed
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
    let updated = (current + wheel_steps * CAMERA_SPEED_WHEEL_STEP).max(0.0);
    if enforce_physical_limit {
        updated.min(camera_speed_limit(light_speed))
    } else {
        updated
    }
}

fn key_axis(positive: KeyCode, negative: KeyCode) -> f64 {
    (if is_key_down(positive) { 1.0 } else { 0.0 })
        - (if is_key_down(negative) { 1.0 } else { 0.0 })
}

fn scaled_time_delta(frame_delta: f64, double_speed: bool) -> f64 {
    frame_delta * if double_speed { 2.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::{
        adjust_camera_max_speed, camera_speed_limit, load_obj_mesh, parse_time_bounds,
        render_dimensions, scaled_time_delta, update_camera_velocity, validate_numeric_value,
        MAX_RENDER_PIXELS,
    };
    use crate::math::Vec3;

    #[test]
    fn fast_simulation_doubles_the_time_delta() {
        assert_eq!(scaled_time_delta(0.25, false), 0.25);
        assert_eq!(scaled_time_delta(0.25, true), 0.5);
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
        assert!((adjust_camera_max_speed(2.5, 120.0, 5.0, false) - 2.55).abs() < 1.0e-10);
        assert!((adjust_camera_max_speed(2.5, 60.0, 5.0, false) - 2.525).abs() < 1.0e-10);
        assert!((adjust_camera_max_speed(2.5, 0.5, 5.0, false) - 2.525).abs() < 1.0e-10);
        assert_eq!(adjust_camera_max_speed(100.0, 120.0, 5.0, false), 100.05);
        assert_eq!(adjust_camera_max_speed(0.01, -120.0, 5.0, false), 0.0);
        assert_eq!(adjust_camera_max_speed(4.94, 120.0, 5.0, true), 4.95);
        assert_eq!(adjust_camera_max_speed(19.79, 120.0, 20.0, true), 19.8);
        assert_eq!(camera_speed_limit(5.0), 4.95);
        assert_eq!(camera_speed_limit(20.0), 19.8);
    }

    #[test]
    fn obj_loader_triangulates_and_normalizes_a_quad() {
        let path = std::env::temp_dir().join(format!("reray-obj-test-{}.obj", std::process::id()));
        std::fs::write(&path, "v 10 0 0\nv 14 0 0\nv 14 2 0\nv 10 2 0\nf 1 2 3 4\n").unwrap();
        let imported = load_obj_mesh(path.to_str().unwrap(), Vec3::default()).unwrap();
        let _ = std::fs::remove_file(path);

        assert_eq!(imported.triangles.len(), 2);
        let max_abs_coordinate = imported
            .triangles
            .iter()
            .flat_map(|triangle| [triangle.a, triangle.b, triangle.c])
            .map(|vertex| vertex.x.abs().max(vertex.y.abs()).max(vertex.z.abs()))
            .fold(0.0, f64::max);
        assert!((max_abs_coordinate - 1.0).abs() < 1.0e-10);
    }

    #[test]
    fn time_bounds_accept_values_outside_the_old_slider_range() {
        assert_eq!(
            parse_time_bounds("-1000000", "1000000"),
            Ok((-1_000_000.0, 1_000_000.0))
        );
    }

    #[test]
    fn time_bounds_require_a_strictly_later_finite_end() {
        assert!(parse_time_bounds("4", "4").is_err());
        assert!(parse_time_bounds("5", "4").is_err());
        assert!(parse_time_bounds("NaN", "10").is_err());
        assert!(parse_time_bounds("0", "inf").is_err());
        assert!(parse_time_bounds("0", "1e100").is_err());
    }

    #[test]
    fn numeric_inputs_are_limited_to_the_slider_range() {
        assert!(validate_numeric_value(30.0, "Position", -30.0, 30.0).is_ok());
        assert!(validate_numeric_value(500.0, "Position", -30.0, 30.0).is_err());
        assert!(validate_numeric_value(0.5, "Radius", 0.05, 20.0).is_ok());
        assert!(validate_numeric_value(0.0, "Radius", 0.05, 20.0).is_err());
        assert!(validate_numeric_value(0.001, "Radius", 0.05, 1000.0).is_err());
        assert!(validate_numeric_value(0.001, "Size x", 0.01, 1000.0).is_err());
        assert!(validate_numeric_value(1.1, "Color", 0.0, 1.0).is_err());
        assert!(validate_numeric_value(49.0, "Camera FOV (degrees)", 50.0, 179.0).is_err());
        assert!(validate_numeric_value(180.0, "Camera FOV (degrees)", 50.0, 179.0).is_err());
        assert!(validate_numeric_value(f32::INFINITY, "Position", -30.0, 30.0).is_err());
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
