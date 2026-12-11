mod gpu;
mod math;
mod scene;

use gpu::GpuRenderer;
use macroquad::prelude::*;
use macroquad::ui::{hash, root_ui, Ui};
use math::{Camera, PhysicsMode, Vec3, C};
use scene::{default_scene, Cube, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS};
use std::ops::Range;

const WIDTH: usize = 560;
const HEIGHT: usize = 240;
const START_TIME: f64 = -1.0;
const END_TIME: f64 = 3.0;
const CAMERA_MOVE_SPEED: f64 = 4.0;
const CAMERA_TURN_SPEED: f64 = 1.5;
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
    let mut ray_speed = C as f32;
    let mut start_time = START_TIME;
    let mut end_time = END_TIME;
    let mut start_time_text = START_TIME.to_string();
    let mut end_time_text = END_TIME.to_string();
    let mut render_scale = 200.0_f32;
    let mut objects = default_scene(light_speed as f64);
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

    loop {
        let frame_delta = get_frame_time() as f64;
        let time_delta = scaled_time_delta(frame_delta, is_key_down(KeyCode::F));
        let mut frame_time_changed = false;
        if is_key_pressed(KeyCode::M) {
            menu_open = !menu_open;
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
            if forward != 0.0
                || right != 0.0
                || rising != falling
                || yaw_axis != 0.0
                || pitch_axis != 0.0
            {
                render_dirty = true;
            }
            camera.move_local(forward, right, CAMERA_MOVE_SPEED * frame_delta);
            let vertical = match (rising, falling) {
                (true, false) => 1.0,
                (false, true) => -1.0,
                _ => 0.0,
            };
            camera.move_vertical(vertical, CAMERA_MOVE_SPEED * frame_delta);
            let yaw = yaw_axis * CAMERA_TURN_SPEED * frame_delta;
            let pitch = pitch_axis * CAMERA_TURN_SPEED * frame_delta;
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
        render_dirty |= frame_time_changed;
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
        if render_dirty {
            gpu_renderer.render(
                &camera,
                &objects,
                mode,
                light_speed as f64,
                effective_ray_speed,
                time,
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
                            );
                            ui.label(
                                None,
                                &format!("Internal resolution: {render_width} x {render_height}"),
                            );
                            ui.label(None, "FOV");
                            let mut fov_f32 = camera.fov as f32;
                            let changed = slider(
                                ui,
                                hash!("camera_fov"),
                                "Camera FOV (degrees)",
                                50.0..179.0,
                                &mut fov_f32,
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
                            render_dirty |= slider(
                                ui,
                                hash!("light_speed"),
                                "Light speed c",
                                1.0..20.0,
                                &mut light_speed,
                            );
                            render_dirty |= slider(
                                ui,
                                hash!("ray_speed"),
                                "Galilean ray speed",
                                0.1..20.0,
                                &mut ray_speed,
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
                            if matches!(
                                mode,
                                PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous
                            ) && objects
                                .iter()
                                .any(|object| object.velocity().norm() >= light_speed as f64)
                            {
                                ui.label(
                                    None,
                                    "Warning: Lorentz modes require every object speed to be below c.",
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
                                let title = format!("{}: {}", index + 1, object.kind());
                                ui.tree_node(hash!(index, "object_expander"), &title, |ui| {
                                    if ui.button(None, "Remove this object") {
                                        object_to_remove = Some(index);
                                    }
                                    if edit_object(ui, index, object, light_speed) {
                                        object.refresh();
                                        render_dirty = true;
                                    }
                                });
                                ui.separator();
                            }
                            if let Some(index) = object_to_remove {
                                if index < objects.len() {
                                    objects.remove(index);
                                    render_dirty = true;
                                }
                            }
                        }
                    }
                },
            );
            draw_resize_handle(resize_handle, resizing_menu);
        }
        if let Some(object) = object_to_add {
            objects.push(object);
            render_dirty = true;
        }

        next_frame().await;
    }
}

fn render_dimensions(window_width: f32, window_height: f32, scale_percent: f32) -> (usize, usize) {
    let scale = (scale_percent / 100.0).clamp(0.25, 2.0) as f64;
    let mut width = (window_width as f64 * scale).round().max(1.0) as usize;
    let mut height = (window_height as f64 * scale).round().max(1.0) as usize;
    let pixel_count = width.saturating_mul(height);
    if pixel_count > MAX_RENDER_PIXELS {
        let correction = (MAX_RENDER_PIXELS as f64 / pixel_count as f64).sqrt();
        width = (width as f64 * correction).floor().max(1.0) as usize;
        height = (height as f64 * correction).floor().max(1.0) as usize;
    }
    (width.min(u16::MAX as usize), height.min(u16::MAX as usize))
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
) {
    let lines = [
        format!(
            "t={time:.2} {} | {} | Render: {render_width}x{render_height} ({render_scale:.0}%)",
            if paused { "PAUSED" } else { "LIVE" },
            mode.label()
        ),
        "Space: pause | ,/.: time | F: 2x | 1-4: physics | M: editor".to_owned(),
        "WASD: move | Shift/Ctrl: up/down | Arrows: look".to_owned(),
    ];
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

fn slider(ui: &mut Ui, id: u64, label: &str, range: Range<f32>, value: &mut f32) -> bool {
    let old = *value;
    let min = range.start;
    let max = range.end;
    ui.slider(id, label, range, value);
    *value = value.clamp(min, max);
    (*value - old).abs() > f32::EPSILON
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
    Ok((start, end))
}

fn edit_scalar(ui: &mut Ui, id: u64, label: &str, value: &mut f64, min: f32, max: f32) -> bool {
    let mut edited = *value as f32;
    let changed = slider(ui, id, label, min..max, &mut edited);
    if changed {
        *value = edited as f64;
    }
    changed
}

fn edit_vec3(ui: &mut Ui, id: u64, label: &str, value: &mut Vec3, min: f32, max: f32) -> bool {
    ui.label(None, label);
    let mut changed = false;
    changed |= edit_scalar(ui, hash!(id, "x"), "x", &mut value.x, min, max);
    changed |= edit_scalar(ui, hash!(id, "y"), "y", &mut value.y, min, max);
    changed |= edit_scalar(ui, hash!(id, "z"), "z", &mut value.z, min, max);
    changed
}

fn edit_object(ui: &mut Ui, index: usize, object: &mut SceneObject, light_speed: f32) -> bool {
    let id = hash!(index, "object");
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
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "radius"),
                "Radius",
                &mut sphere.radius,
                0.05,
                20.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut sphere.speed,
                -light_speed,
                light_speed,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut sphere.omega1,
                -3.14,
                3.14,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut sphere.omega2,
                -3.14,
                3.14,
            );
            changed |= edit_vec3(ui, hash!(id, "color"), "Color", &mut sphere.color, 0.0, 1.0);
        }
        SceneObject::Plane(plane) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "normal"),
                "Normal",
                &mut plane.normal,
                -1.0,
                1.0,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "constant"),
                "Plane offset",
                &mut plane.constant,
                -20.0,
                20.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "pivot"),
                "Rotation pivot",
                &mut plane.rotation_position,
                -30.0,
                30.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut plane.speed,
                -light_speed,
                light_speed,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut plane.omega1,
                -3.14,
                3.14,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut plane.omega2,
                -3.14,
                3.14,
            );
            changed |= edit_vec3(ui, hash!(id, "color"), "Color", &mut plane.color, 0.0, 1.0);
        }
        SceneObject::Rectangle(rectangle) => {
            changed |= edit_vec3(
                ui,
                hash!(id, "position"),
                "Position",
                &mut rectangle.position,
                -30.0,
                30.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "normal"),
                "Normal",
                &mut rectangle.normal,
                -1.0,
                1.0,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "width"),
                "Width",
                &mut rectangle.width,
                0.05,
                30.0,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "height"),
                "Height",
                &mut rectangle.height,
                0.05,
                30.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "pivot"),
                "Rotation pivot",
                &mut rectangle.rotation_position,
                -30.0,
                30.0,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut rectangle.speed,
                -light_speed,
                light_speed,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut rectangle.omega1,
                -3.14,
                3.14,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut rectangle.omega2,
                -3.14,
                3.14,
            );
            changed |= edit_vec3(
                ui,
                hash!(id, "color"),
                "Color",
                &mut rectangle.color,
                0.0,
                1.0,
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
            );
            changed |= edit_vec3(ui, hash!(id, "size"), "Size", &mut cube.size, 0.05, 20.0);
            changed |= edit_vec3(
                ui,
                hash!(id, "velocity"),
                "Velocity",
                &mut cube.speed,
                -light_speed,
                light_speed,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_x"),
                "Rotation X",
                &mut cube.theta,
                -3.14,
                3.14,
            );
            changed |= edit_scalar(
                ui,
                hash!(id, "rotation_y"),
                "Rotation Y",
                &mut cube.phi,
                -3.14,
                3.14,
            );
            changed |= edit_vec3(ui, hash!(id, "color"), "Color", &mut cube.color, 0.0, 1.0);
        }
    }
    changed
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
    use super::{parse_time_bounds, render_dimensions, scaled_time_delta, MAX_RENDER_PIXELS};

    #[test]
    fn fast_simulation_doubles_the_time_delta() {
        assert_eq!(scaled_time_delta(0.25, false), 0.25);
        assert_eq!(scaled_time_delta(0.25, true), 0.5);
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
    }

    #[test]
    fn render_dimensions_follow_window_size_and_scale() {
        assert_eq!(render_dimensions(1120.0, 480.0, 50.0), (560, 240));

        let (width, height) = render_dimensions(3840.0, 2160.0, 200.0);
        assert!(width * height <= MAX_RENDER_PIXELS);
        assert!(((width as f64 / height as f64) - (3840.0 / 2160.0)).abs() < 0.002);
    }
}
