//! Editor panels, heads-up display, and dialogs.

use crate::app::{upright, Action, App, Tab};
use crate::gpu::SkyboxMode;
use crate::math::{PhysicsMode, Vec3};
use crate::scene::{Cube, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS};
use crate::scene_file::{
    Scene, View, EXAMPLES, EXPOSURE_RANGE, FOV_RANGE, LIGHT_SPEED_RANGE, PLAYBACK_SPEED_RANGE,
    RAY_SPEED_RANGE, SUN_TEMPERATURE_RANGE,
};
use crate::spectrum::{sunlight_color, DopplerMode};
use egui_macroquad::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, DragValue, FontId, Frame, Grid, Key,
    Layout, Margin, Response, RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, Ui,
    WidgetText,
};
use macroquad::math::Rect;
use std::path::Path;

const TIMELINE_HEIGHT: f32 = 58.0;

const PANEL: Color32 = Color32::from_rgb(20, 23, 31);
const ACCENT: Color32 = Color32::from_rgb(88, 156, 255);
const MUTED: Color32 = Color32::from_rgb(148, 156, 173);
const WARNING: Color32 = Color32::from_rgb(255, 184, 77);
const ERROR: Color32 = Color32::from_rgb(255, 110, 110);
const LABEL_WIDTH: f32 = 104.0;

/// Superluminal speeds are allowed because the Galilean modes can show them.
const MAX_OBJECT_BETA: f64 = 3.0;

const MODES: [(PhysicsMode, &str, &str); 4] = [
    (
        PhysicsMode::Instantaneous,
        "1  Galilean",
        "Classical snapshot: everything is seen where it is right now.",
    ),
    (
        PhysicsMode::RelativisticInstantaneous,
        "3  Lorentz",
        "Relativistic snapshot: what a grid of synchronized clocks would record. Shows length \
         contraction without light delay.",
    ),
    (
        PhysicsMode::Galilean,
        "2  Galilean",
        "Classical motion with light that takes time to arrive. Allows faster-than-light objects.",
    ),
    (
        PhysicsMode::Relativistic,
        "4  Lorentz",
        "What a real camera would photograph.",
    ),
];

const SHORTCUTS: [(&str, &str); 17] = [
    ("Esc / M", "Open or close the menu"),
    ("W A S D", "Move"),
    ("Shift / Ctrl", "Move up / down"),
    (
        "Mouse",
        "Look around (hold right button while the menu is open)",
    ),
    ("Arrows", "Look around"),
    ("Wheel", "Change top camera speed while flying"),
    ("Space", "Play or pause"),
    (", / .", "Step time backwards / forwards"),
    ("F", "Double playback speed while held"),
    ("1 - 4", "Physics mode"),
    ("B", "Doppler shift: off, color, color + beaming"),
    ("V", "Include the camera's own velocity"),
    ("T", "Keep objects centered in spite of light delay"),
    ("Ctrl+O", "Open a scene or mesh (menu open)"),
    ("Ctrl+S", "Save the scene (menu open)"),
    ("F1 / H", "Show or hide this list"),
    ("Drag and drop", "Open a .toml scene or add an .obj mesh"),
];

pub fn apply_theme(context: &Context) {
    context.set_theme(egui::Theme::Dark);
    // The viewport assumes that interface points are window pixels.
    context.options_mut(|options| options.zoom_with_keyboard = false);
    context.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(9.0, 4.0);
        style.spacing.interact_size.y = 24.0;
        style.spacing.slider_width = 150.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(48, 54, 69));
        visuals.extreme_bg_color = Color32::from_rgb(12, 14, 20);
        visuals.selection.bg_fill = Color32::from_rgb(38, 79, 140);
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.slider_trailing_fill = true;
        visuals.hyperlink_color = ACCENT;
        let radius = CornerRadius::same(5);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = radius;
        }
        visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(37, 42, 55);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(45, 51, 66);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(49, 56, 73);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(214, 219, 230);
        visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(214, 219, 230);
    });
}

pub fn show(context: &Context, app: &mut App) {
    if app.menu_open {
        timeline(context, app);
        editor(context, app);
    } else {
        flight_display(context, app);
    }
    let free = context.available_rect();
    app.viewport = Rect::new(
        free.min.x,
        free.min.y,
        free.width().max(1.0),
        free.height().max(1.0),
    );
    frame_rate(context);
    notice(context, app, free);
    help_window(context, app);
    confirm_dialog(context, app);
}

fn editor(context: &Context, app: &mut App) {
    egui::SidePanel::left("editor")
        .resizable(true)
        .default_width(350.0)
        .width_range(310.0..=560.0)
        .frame(panel_frame())
        .show(context, |ui| {
            file_bar(ui, app);
            ui.add_space(2.0);
            ui.columns(4, |columns| {
                for (ui, (tab, name)) in columns.iter_mut().zip([
                    (Tab::Scene, "Scene"),
                    (Tab::Physics, "Physics"),
                    (Tab::Light, "Light"),
                    (Tab::View, "View"),
                ]) {
                    ui.vertical_centered_justified(|ui| {
                        ui.selectable_value(&mut app.tab, tab, name);
                    });
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match app.tab {
                    Tab::Scene => scene_tab(ui, app),
                    Tab::Physics => physics_tab(ui, app),
                    Tab::Light => light_tab(ui, app),
                    Tab::View => view_tab(ui, app),
                });
        });
}

fn file_bar(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        ui.menu_button("File", |ui| {
            ui.set_min_width(170.0);
            if ui.button("New empty scene").clicked() {
                app.request(Action::Replace(Box::new(Scene::empty()), None));
                ui.close_menu();
            }
            if ui.button("Open...    Ctrl+O").clicked() {
                app.pick_file(false);
                ui.close_menu();
            }
            if ui.button("Save    Ctrl+S").clicked() {
                app.save();
                ui.close_menu();
            }
            if ui.button("Save as...").clicked() {
                app.pick_file(true);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Quit").clicked() {
                app.request(Action::Quit);
                ui.close_menu();
            }
        });
        ui.menu_button("Examples", |ui| {
            ui.set_min_width(210.0);
            if ui.button(Scene::default().title).clicked() {
                app.request(Action::Replace(Box::default(), None));
                ui.close_menu();
            }
            for text in EXAMPLES {
                // Titles come first in the files, so there is no need to parse whole scenes here.
                let title = text
                    .lines()
                    .find_map(|line| line.strip_prefix("title = \"")?.strip_suffix('"'))
                    .unwrap_or("Example");
                if ui.button(title).clicked() {
                    match Scene::parse(text, Path::new("")) {
                        Ok(scene) => app.request(Action::Replace(Box::new(scene), None)),
                        Err(error) => app.notify(error, true),
                    }
                    ui.close_menu();
                }
            }
        });
        if ui.button("Controls").clicked() {
            app.help_open = !app.help_open;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .button("Fly")
                .on_hover_text("Hide the menu and capture the mouse (Esc to come back)")
                .clicked()
            {
                app.set_menu_open(false);
            }
        });
    });
}

fn scene_tab(ui: &mut Ui, app: &mut App) {
    let file = app
        .path
        .as_deref()
        .and_then(Path::file_name)
        .map_or("Not saved yet".into(), |name| {
            name.to_string_lossy().into_owned()
        });
    ui.add(
        TextEdit::singleline(&mut app.scene.title)
            .hint_text("Untitled scene")
            .font(FontId::proportional(17.0))
            .desired_width(f32::INFINITY)
            .frame(false),
    );
    ui.label(RichText::new(file).color(MUTED).small());
    ui.add(
        TextEdit::multiline(&mut app.scene.description)
            .hint_text("Description")
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .text_color(MUTED),
    );

    heading(
        ui,
        &format!("Objects  {}/{MAX_SCENE_OBJECTS}", app.scene.objects.len()),
    );
    ui.horizontal(|ui| {
        ui.menu_button("+ Add", |ui| add_menu(ui, app));
        ui.label(RichText::new("or drop an .obj file on the window").color(MUTED));
    });
    object_list(ui, app);
    if let Some(index) = app.selected {
        if index < app.scene.objects.len() {
            object_editor(ui, app, index);
        } else {
            app.selected = None;
        }
    }
}

fn add_menu(ui: &mut Ui, app: &mut App) {
    let position = app.placement();
    let still = Vec3::default();
    let mut added = None;
    if ui.button("Sphere").clicked() {
        let color = Vec3::new(0.2, 0.7, 1.0);
        let sphere = Sphere::new(position, 1.0, 0.0, 0.0, still, color);
        added = Some(("Sphere", SceneObject::Sphere(sphere)));
    }
    if ui.button("Cube").clicked() {
        let color = Vec3::new(0.2, 0.9, 0.3);
        let size = Vec3::new(2.0, 2.0, 2.0);
        let cube = Cube::new(position, still, 0.0, 0.0, size, color);
        added = Some(("Cube", SceneObject::Cube(cube)));
    }
    if ui.button("Rectangle").clicked() {
        let normal = -app.camera.forward();
        let color = Vec3::new(1.0, 0.7, 0.2);
        let rectangle =
            Rectangle::new(position, normal, 2.0, 2.0, position, 0.0, 0.0, still, color);
        added = Some(("Rectangle", SceneObject::Rectangle(rectangle)));
    }
    if ui.button("Plane").clicked() {
        let color = Vec3::new(0.8, 0.8, 0.8);
        let plane = Plane::new(Vec3::new(0.0, 0.0, 1.0), 0.0, still, 0.0, 0.0, still, color);
        added = Some(("Plane", SceneObject::Plane(plane)));
    }
    ui.separator();
    if ui.button("Car").clicked() {
        match crate::obj::load_obj_mesh("builtin:car", Path::new(""), position) {
            Ok((mesh, _)) => added = Some(("Car", upright(mesh))),
            Err(error) => app.notify(error, true),
        }
    }
    if ui.button("Mesh from .obj file...").clicked() {
        app.pick_file(false);
        ui.close_menu();
    }
    if let Some((name, object)) = added {
        app.add_object(name, object);
        ui.close_menu();
    }
}

fn object_list(ui: &mut Ui, app: &mut App) {
    if app.scene.objects.is_empty() {
        ui.label(RichText::new("The scene is empty.").color(MUTED));
        return;
    }
    let light_speed = app.scene.physics.light_speed;
    Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(6)
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("objects")
                .max_height(210.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for index in 0..app.scene.objects.len() {
                        let named = &app.scene.objects[index];
                        let ignored = app.is_ignored(&named.object);
                        let beta = named.object.velocity().norm() / light_speed;
                        let response = object_row(
                            ui,
                            app.selected == Some(index),
                            to_color(named.object.color()),
                            &named.name,
                            beta,
                            ignored,
                        );
                        if response.clicked() {
                            app.selected = (app.selected != Some(index)).then_some(index);
                        }
                    }
                });
        });
    let ignored = app
        .scene
        .objects
        .iter()
        .filter(|named| app.is_ignored(&named.object))
        .count();
    if ignored > 0 {
        ui.label(
            RichText::new(format!(
                "{ignored} hidden: Lorentz modes only show objects slower than light."
            ))
            .color(WARNING),
        );
    }
}

fn object_row(
    ui: &mut Ui,
    selected: bool,
    color: Color32,
    name: &str,
    beta: f64,
    ignored: bool,
) -> Response {
    let size = egui::vec2(ui.available_width(), 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if response.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if ignored {
        MUTED
    } else {
        visuals.widgets.inactive.fg_stroke.color
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 4.0, fill);
    painter.circle_filled(rect.left_center() + egui::vec2(12.0, 0.0), 5.0, color);
    let speed = if beta > 1.0e-6 {
        format!("{beta:.2} c")
    } else {
        String::new()
    };
    let speed_rect = painter.text(
        rect.right_center() - egui::vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        speed,
        FontId::proportional(12.0),
        if ignored { WARNING } else { MUTED },
    );
    let mut name_rect = rect;
    name_rect.max.x = speed_rect.left() - 6.0;
    ui.painter().with_clip_rect(name_rect).text(
        rect.left_center() + egui::vec2(24.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.5),
        text_color,
    );
    response
}

fn object_editor(ui: &mut Ui, app: &mut App, index: usize) {
    let light_speed = app.scene.physics.light_speed;
    let ignored = app.is_ignored(&app.scene.objects[index].object);
    let full = app.scene.objects.len() >= MAX_SCENE_OBJECTS;
    let mut duplicate = false;
    let mut delete = false;

    heading(ui, app.scene.objects[index].object.kind());
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            delete = ui.button(RichText::new("Delete").color(ERROR)).clicked();
            duplicate = ui
                .add_enabled(!full, egui::Button::new("Duplicate"))
                .clicked();
            ui.add(
                TextEdit::singleline(&mut app.scene.objects[index].name)
                    .hint_text("Name")
                    .desired_width(ui.available_width()),
            );
        });
    });

    let object = &mut app.scene.objects[index].object;
    Grid::new(("object", index))
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            shape_rows(ui, object);
            motion_rows(ui, object, light_speed);
        });
    object.refresh();

    let beta = object.velocity().norm() / light_speed;
    if ignored {
        ui.label(RichText::new("Hidden: faster than light in a Lorentz mode.").color(WARNING));
    } else if beta > 1.0e-6 && beta < 1.0 {
        let gamma = 1.0 / (1.0 - beta * beta).sqrt();
        ui.label(
            RichText::new(format!("Speed {beta:.4} c, Lorentz factor {gamma:.2}")).color(MUTED),
        );
    }

    if duplicate {
        let mut copy = app.scene.objects[index].clone();
        copy.name += " copy";
        app.add_object(&copy.name, copy.object);
    }
    if delete {
        app.scene.objects.remove(index);
        app.selected = None;
    }
}

/// Position, size, and orientation: whatever depends on the kind of object.
fn shape_rows(ui: &mut Ui, object: &mut SceneObject) {
    const POSITION: &str = "Where the center is at t = 0, in every mode";
    match object {
        SceneObject::Sphere(sphere) => {
            row(ui, "Position", POSITION, |ui| {
                vector(ui, &mut sphere.position)
            });
            row(ui, "Radius", "", |ui| length(ui, &mut sphere.radius));
        }
        SceneObject::Cube(cube) => {
            row(ui, "Position", POSITION, |ui| {
                vector(ui, &mut cube.position)
            });
            row(ui, "Size", "Dimensions at rest", |ui| {
                ui.horizontal(|ui| {
                    length(ui, &mut cube.size.x);
                    length(ui, &mut cube.size.y);
                    length(ui, &mut cube.size.z);
                });
            });
        }
        SceneObject::Mesh(mesh) => {
            row(ui, "Position", POSITION, |ui| {
                vector(ui, &mut mesh.position)
            });
            row(ui, "Scale", "Half of the longest side", |ui| {
                length(ui, &mut mesh.scale)
            });
            row(ui, "Triangles", &mesh.source, |ui| {
                ui.label(mesh.triangles.len().to_string());
            });
        }
        SceneObject::Rectangle(rectangle) => {
            row(ui, "Position", POSITION, |ui| {
                let before = rectangle.position;
                vector(ui, &mut rectangle.position);
                // The pivot travels with the rectangle.
                rectangle.rotation_position =
                    rectangle.rotation_position + rectangle.position - before;
            });
            row(ui, "Size", "Width and height at rest", |ui| {
                ui.horizontal(|ui| {
                    length(ui, &mut rectangle.width);
                    length(ui, &mut rectangle.height);
                });
            });
            row(ui, "Normal", "Direction the rectangle faces", |ui| {
                vector(ui, &mut rectangle.normal)
            });
            row(ui, "Pivot", "Point the rotations turn around", |ui| {
                vector(ui, &mut rectangle.rotation_position)
            });
        }
        SceneObject::Plane(plane) => {
            row(ui, "Normal", "Direction the plane faces", |ui| {
                vector(ui, &mut plane.normal)
            });
            row(ui, "Offset", "Distance from the origin", |ui| {
                ui.add(DragValue::new(&mut plane.constant).speed(0.02));
            });
            row(ui, "Pivot", "Point the rotations turn around", |ui| {
                vector(ui, &mut plane.rotation_position)
            });
        }
    }
}

/// Properties every object has.
fn motion_rows(ui: &mut Ui, object: &mut SceneObject, light_speed: f64) {
    let (velocity, around_z, around_x, color) = match object {
        SceneObject::Sphere(sphere) => (
            &mut sphere.speed,
            &mut sphere.omega1,
            &mut sphere.omega2,
            &mut sphere.color,
        ),
        SceneObject::Plane(plane) => (
            &mut plane.speed,
            &mut plane.omega1,
            &mut plane.omega2,
            &mut plane.color,
        ),
        SceneObject::Rectangle(rectangle) => (
            &mut rectangle.speed,
            &mut rectangle.omega1,
            &mut rectangle.omega2,
            &mut rectangle.color,
        ),
        SceneObject::Cube(cube) => (
            &mut cube.speed,
            &mut cube.theta,
            &mut cube.phi,
            &mut cube.color,
        ),
        SceneObject::Mesh(mesh) => (
            &mut mesh.speed,
            &mut mesh.omega1,
            &mut mesh.omega2,
            &mut mesh.color,
        ),
    };
    row(
        ui,
        "Velocity / c",
        "As a fraction of the speed of light",
        |ui| {
            ui.horizontal(|ui| {
                for component in [&mut velocity.x, &mut velocity.y, &mut velocity.z] {
                    let mut beta = *component / light_speed;
                    let widget = DragValue::new(&mut beta)
                        .speed(0.005)
                        .range(-MAX_OBJECT_BETA..=MAX_OBJECT_BETA)
                        .max_decimals(4);
                    if ui.add(widget).changed() {
                        *component = beta * light_speed;
                    }
                }
            });
        },
    );
    row(ui, "Rotation", "Around X first, then around Z", |ui| {
        ui.horizontal(|ui| {
            for (axis, angle) in [("X", around_x), ("Z", around_z)] {
                let mut degrees = angle.to_degrees();
                let widget = DragValue::new(&mut degrees)
                    .prefix(format!("{axis} "))
                    .suffix("°")
                    .speed(1.0)
                    .max_decimals(1);
                if ui.add(widget).changed() {
                    *angle = degrees.to_radians();
                }
            }
        });
    });
    row(ui, "Color", "", |ui| {
        let current = to_color(*color);
        let mut edited = [current.r(), current.g(), current.b()];
        if ui.color_edit_button_srgb(&mut edited).changed() {
            let [red, green, blue] = edited.map(|channel| channel as f64 / 255.0);
            *color = Vec3::new(red, green, blue);
        }
    });
}

fn physics_tab(ui: &mut Ui, app: &mut App) {
    let physics = &mut app.scene.physics;
    heading(ui, "How the world is seen");
    for (title, modes) in [
        ("Instantaneous light", &MODES[..2]),
        ("Finite light speed", &MODES[2..]),
    ] {
        ui.label(RichText::new(title).color(MUTED));
        ui.columns(2, |columns| {
            for (ui, (mode, name, description)) in columns.iter_mut().zip(modes) {
                ui.vertical_centered_justified(|ui| {
                    ui.selectable_value(&mut physics.mode, *mode, *name)
                        .on_hover_text(*description);
                });
            }
        });
    }
    let description = MODES
        .iter()
        .find(|(mode, ..)| *mode == physics.mode)
        .map_or("", |(_, _, description)| description);
    ui.label(RichText::new(description).color(MUTED));

    let mode = physics.mode;
    let lorentz = matches!(
        mode,
        PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous
    );
    heading(ui, "Speeds");
    Grid::new("speeds")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            row(ui, "Light speed c", "Units per second", |ui| {
                ui.add(Slider::new(&mut physics.light_speed, LIGHT_SPEED_RANGE).max_decimals(2));
            });
            row(
                ui,
                "Ray speed",
                "Only for Galilean with finite light speed",
                |ui| {
                    ui.add_enabled(
                        mode == PhysicsMode::Galilean,
                        Slider::new(&mut physics.ray_speed, RAY_SPEED_RANGE).max_decimals(2),
                    );
                },
            );
        });
    if lorentz {
        ui.label(
            RichText::new("Slower light makes every relativistic effect stronger.").color(MUTED),
        );
    }

    heading(ui, "Options");
    ui.add_enabled(
        mode.camera_velocity_applies(),
        egui::Checkbox::new(&mut physics.camera_velocity, "Camera velocity  (V)"),
    )
    .on_hover_text(
        "See the scene from the moving camera: aberration, and Doppler shift if enabled. \
         Lorentz modes limit the camera to 0.99 c.",
    )
    .on_disabled_hover_text("Has no effect in this mode.");
    ui.add_enabled(
        !mode.is_instantaneous(),
        egui::Checkbox::new(&mut physics.center_delay, "Compensate light delay  (T)"),
    )
    .on_hover_text(
        "Shows each object where it is now instead of where its light left. Not physical, but \
         handy to compare shapes between modes.",
    )
    .on_disabled_hover_text("Only for modes with finite light speed.");
}

fn light_tab(ui: &mut Ui, app: &mut App) {
    let instantaneous = app.scene.physics.mode.is_instantaneous();
    let camera_velocity = app.scene.physics.camera_velocity;
    let light = &mut app.scene.light;
    heading(ui, "Doppler shift  (B)");
    ui.horizontal(|ui| {
        for (mode, hint) in [
            (DopplerMode::Off, "Objects keep their own colors."),
            (
                DopplerMode::Color,
                "Motion shifts the color of light. Brightness stays comparable.",
            ),
            (
                DopplerMode::ColorAndBeaming,
                "Also the real change in brightness: approaching objects glare, receding ones fade.",
            ),
        ] {
            ui.selectable_value(&mut light.doppler, mode, mode.label())
                .on_hover_text(hint);
        }
    });
    if light.doppler == DopplerMode::Off {
        ui.label(RichText::new("Turn it on to use the sun settings.").color(MUTED));
    } else if instantaneous {
        ui.label(
            RichText::new("There is no shift with instantaneous light, only the sun's color.")
                .color(WARNING),
        );
    } else if !camera_velocity {
        ui.label(
            RichText::new("The sky only shifts with Camera velocity (V), as you move.")
                .color(MUTED),
        );
    }
    ui.add_enabled_ui(light.doppler != DopplerMode::Off, |ui| {
        heading(ui, "Sun");
        Grid::new("sun")
            .num_columns(2)
            .min_col_width(LABEL_WIDTH)
            .show(ui, |ui| {
                row(ui, "Temperature", "6500 K looks white", |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = 110.0;
                        ui.add(
                            Slider::new(&mut light.sun_temperature, SUN_TEMPERATURE_RANGE)
                                .logarithmic(true)
                                .fixed_decimals(0)
                                .suffix(" K"),
                        );
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                        ui.painter().circle_filled(
                            rect.center(),
                            8.0,
                            to_color(sunlight_color(light.sun_temperature)),
                        );
                    });
                });
                row(ui, "Azimuth", "0° is +X, 90° is +Y", |ui| {
                    ui.add(
                        Slider::new(&mut light.sun_azimuth, -180.0..=180.0)
                            .fixed_decimals(0)
                            .suffix("°"),
                    );
                });
                row(ui, "Elevation", "Height above the horizon", |ui| {
                    ui.add(
                        Slider::new(&mut light.sun_elevation, -90.0..=90.0)
                            .fixed_decimals(0)
                            .suffix("°"),
                    );
                });
            });
        ui.label(
            RichText::new(
                "The sun is at rest in the world. Its direction changes the shift, not the shading.",
            )
            .color(MUTED),
        );
    });
    ui.add_enabled_ui(light.doppler == DopplerMode::ColorAndBeaming, |ui| {
        heading(ui, "Camera exposure");
        ui.add(
            Slider::new(&mut light.exposure, EXPOSURE_RANGE)
                .fixed_decimals(1)
                .suffix(" stops"),
        )
        .on_hover_text("Lower it when approaching objects are burnt out");
    });
}

fn view_tab(ui: &mut Ui, app: &mut App) {
    heading(ui, "Camera");
    Grid::new("camera")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            row(ui, "Position", "", |ui| {
                let mut position = app.camera.position();
                vector(ui, &mut position);
                app.camera.set_position(position);
            });
            row(ui, "Field of view", "Full horizontal angle", |ui| {
                let slider = Slider::new(&mut app.camera.fov, FOV_RANGE)
                    .fixed_decimals(0)
                    .suffix("°");
                if ui.add(slider).changed() {
                    app.camera.update_ray_plane();
                }
            });
            row(
                ui,
                "Top speed",
                "The wheel also changes it in flight",
                |ui| {
                    let limit = if app.scene.physics.camera_velocity {
                        app.camera_speed_limit()
                    } else {
                        100.0
                    };
                    ui.horizontal(|ui| {
                        ui.add(
                            DragValue::new(&mut app.camera_max_speed)
                                .speed(0.05)
                                .range(0.0..=limit)
                                .max_decimals(2),
                        );
                        let beta = app.camera_max_speed / app.scene.physics.light_speed;
                        ui.label(RichText::new(format!("{beta:.2} c")).color(MUTED));
                    });
                },
            );
        });
    ui.horizontal(|ui| {
        if ui
            .button("Back to start")
            .on_hover_text("Return to the camera stored in the scene")
            .clicked()
        {
            let (width, height) = app.render_size;
            app.camera = app.scene.camera.camera(width, height);
        }
        if ui
            .button("Set as start")
            .on_hover_text("Store the current camera in the scene")
            .clicked()
        {
            app.scene.camera = View::from_camera(&app.camera);
        }
    });

    heading(ui, "Background");
    let sky = &mut app.scene.sky;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut sky.background, SkyboxMode::Stars, "Stars");
        ui.selectable_value(&mut sky.background, SkyboxMode::Solid, "Solid color");
        if sky.background == SkyboxMode::Solid {
            let mut color = sky.color.map(|channel| (channel * 255.0).round() as u8);
            if ui.color_edit_button_srgb(&mut color).changed() {
                sky.color = color.map(|channel| channel as f64 / 255.0);
            }
        }
    });

    heading(ui, "Image quality");
    ui.add(
        Slider::new(&mut app.render_scale, 25.0..=200.0)
            .fixed_decimals(0)
            .suffix(" %"),
    )
    .on_hover_text("Above 100 % the image is averaged down, which smooths edges");
    let (width, height) = app.render_size;
    ui.label(RichText::new(format!("Rendering {width} x {height} pixels")).color(MUTED));
}

fn timeline(context: &Context, app: &mut App) {
    egui::TopBottomPanel::bottom("timeline")
        .exact_height(TIMELINE_HEIGHT)
        .frame(panel_frame())
        .show(context, |ui| {
            ui.horizontal_centered(|ui| {
                let play = if app.paused {
                    "▶  Play"
                } else {
                    "⏸  Pause"
                };
                if ui
                    .add_sized([84.0, 30.0], egui::Button::new(play))
                    .on_hover_text("Space")
                    .clicked()
                {
                    app.paused = !app.paused;
                }
                let time = &mut app.scene.time;
                if ui
                    .button("⏮")
                    .on_hover_text("Back to the start time")
                    .clicked()
                {
                    time.current = time.start;
                }
                let latest_start = time.end - 0.01;
                ui.add(
                    DragValue::new(&mut time.start)
                        .speed(0.05)
                        .range(-1.0e6..=latest_start)
                        .max_decimals(2),
                )
                .on_hover_text("Start time");
                // From the right, so that the slider takes whatever is left.
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        DragValue::new(&mut time.speed)
                            .speed(0.01)
                            .range(PLAYBACK_SPEED_RANGE)
                            .prefix("speed x")
                            .max_decimals(2),
                    )
                    .on_hover_text("Playback speed (hold F to double it)");
                    ui.add(
                        DragValue::new(&mut time.current)
                            .speed(0.01)
                            .range(time.start..=time.end)
                            .prefix("t = ")
                            .fixed_decimals(2),
                    )
                    .on_hover_text("Current time");
                    let earliest_end = time.start + 0.01;
                    ui.add(
                        DragValue::new(&mut time.end)
                            .speed(0.05)
                            .range(earliest_end..=1.0e6)
                            .max_decimals(2),
                    )
                    .on_hover_text("End time");
                    ui.spacing_mut().slider_width = ui.available_width().max(80.0);
                    ui.add(
                        Slider::new(&mut time.current, time.start..=time.end)
                            .show_value(false)
                            .trailing_fill(true),
                    );
                });
            });
        });
}

fn flight_display(context: &Context, app: &App) {
    egui::Area::new("flight".into())
        .anchor(Align2::LEFT_TOP, [12.0, 12.0])
        .interactable(false)
        .show(context, |ui| {
            overlay_frame().show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let physics = &app.scene.physics;
                ui.label(RichText::new(physics.mode.label()).strong());
                ui.label(format!(
                    "t = {:.2}{}",
                    app.scene.time.current,
                    if app.paused { "  paused" } else { "" }
                ));
                let mut options = Vec::new();
                if app.scene.light.doppler != DopplerMode::Off {
                    options.push(format!("Doppler: {}", app.scene.light.doppler.label()));
                }
                if physics.camera_velocity {
                    options.push("Camera velocity".to_owned());
                }
                if physics.center_delay {
                    options.push("Delay compensated".to_owned());
                }
                if !options.is_empty() {
                    ui.label(RichText::new(options.join("  |  ")).color(ACCENT));
                }
                ui.label(format!(
                    "Top speed {:.2} c",
                    app.camera_max_speed / physics.light_speed
                ));
                let hidden = app
                    .scene
                    .objects
                    .iter()
                    .filter(|named| app.is_ignored(&named.object))
                    .count();
                if hidden > 0 {
                    ui.label(
                        RichText::new(format!("{hidden} hidden, faster than light")).color(WARNING),
                    );
                }
                ui.label(RichText::new("Esc: menu    F1: controls").color(MUTED));
            });
        });
}

fn frame_rate(context: &Context) {
    egui::Area::new("frame_rate".into())
        .anchor(Align2::RIGHT_TOP, [-12.0, 12.0])
        .interactable(false)
        .show(context, |ui| {
            overlay_frame().show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let rate = macroquad::time::get_fps();
                ui.label(RichText::new(format!("{rate} fps")).color(MUTED));
            });
        });
}

fn notice(context: &Context, app: &App, area: egui::Rect) {
    let Some(notice) = &app.notice else {
        return;
    };
    egui::Area::new("notice".into())
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(area.center_top() + egui::vec2(0.0, 14.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(context, |ui| {
            overlay_frame().show(ui, |ui| {
                ui.set_max_width(520.0);
                let color = if notice.is_error {
                    ERROR
                } else {
                    Color32::WHITE
                };
                ui.label(RichText::new(&notice.text).color(color));
            });
        });
}

fn help_window(context: &Context, app: &mut App) {
    egui::Window::new("Controls")
        .open(&mut app.help_open)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(context, |ui| {
            Grid::new("shortcuts")
                .num_columns(2)
                .spacing([20.0, 6.0])
                .show(ui, |ui| {
                    for (keys, action) in SHORTCUTS {
                        ui.label(RichText::new(keys).strong().color(ACCENT));
                        ui.label(action);
                        ui.end_row();
                    }
                });
        });
}

fn confirm_dialog(context: &Context, app: &mut App) {
    let Some(action) = app.pending.clone() else {
        return;
    };
    let mut cancel = context.input(|input| input.key_pressed(Key::Escape));
    let response = egui::Modal::new("confirm".into()).show(context, |ui| {
        ui.set_width(300.0);
        ui.label(RichText::new("Discard changes?").size(17.0).strong());
        ui.label("The objects in this scene have changes that are not saved.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Discard").color(ERROR)).clicked() {
                app.perform(action);
            }
            if ui.button("Keep editing").clicked() {
                cancel = true;
            }
        });
    });
    if cancel || response.should_close() {
        app.pending = None;
    }
}

fn panel_frame() -> Frame {
    Frame::new()
        .fill(PANEL)
        .inner_margin(Margin::symmetric(12, 10))
}

fn overlay_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgba_unmultiplied(12, 14, 20, 200))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(10, 7))
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).size(15.0).strong());
}

/// A labeled line of a two-column grid.
fn row(ui: &mut Ui, label: &str, hint: &str, content: impl FnOnce(&mut Ui)) {
    let response = ui.label(WidgetText::from(label).color(MUTED));
    if !hint.is_empty() {
        response.on_hover_text(hint);
    }
    content(ui);
    ui.end_row();
}

fn vector(ui: &mut Ui, value: &mut Vec3) {
    ui.horizontal(|ui| {
        for component in [&mut value.x, &mut value.y, &mut value.z] {
            ui.add(DragValue::new(component).speed(0.03).max_decimals(3));
        }
    });
}

fn length(ui: &mut Ui, value: &mut f64) {
    ui.add(
        DragValue::new(value)
            .speed(0.02)
            .range(0.01..=1000.0)
            .max_decimals(3),
    );
}

fn to_color(color: Vec3) -> Color32 {
    let [red, green, blue, _] = color.clamp_color();
    Color32::from_rgb(red, green, blue)
}
