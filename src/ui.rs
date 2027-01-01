//! Editor panels, heads-up display, and dialogs.

use crate::advanced::{Features, BOUNCES_RANGE, SAMPLES_RANGE};
use crate::app::{upright, Action, App, Pick, Tab};
use crate::camera_path::top_speed;
use crate::gpu::SkyboxMode;
use crate::material::{Material, Surface, MAX_EMISSION};
use crate::math::{PhysicsMode, Vec3};
use crate::obj::BUILT_IN_PREFIX;
use crate::scene::{Cube, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS};
use crate::scene_file::{
    NamedObject, Scene, AMBIENT_RANGE, EXAMPLES, EXPOSURE_RANGE, FOV_RANGE, LIGHT_SPEED_RANGE,
    PLAYBACK_SPEED_RANGE, RAY_SPEED_RANGE, SUN_TEMPERATURE_RANGE, TEXTURE_SIZE_RANGE,
};
use crate::spectrum::{sunlight_color, DopplerMode};
use crate::textures::BUILT_IN_TEXTURES;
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

const SHORTCUTS: [(&str, &str); 18] = [
    ("Esc / M", "Open or close the menu"),
    ("W A S D", "Move"),
    ("Shift / Ctrl", "Move up / down"),
    (
        "Mouse",
        "Look around (hold right button while the menu is open)",
    ),
    ("Arrows", "Look around"),
    ("Wheel", "Change your top speed"),
    ("Space", "Play or pause"),
    (", / .", "Step time backwards / forwards"),
    ("F", "Double playback speed while held"),
    ("1 - 4", "Physics mode"),
    ("B", "Doppler shift: off, color, color + beaming"),
    ("V", "Include the camera's own velocity"),
    ("C", "Follow the camera path of the scene, or leave it"),
    ("T", "Keep objects centered in spite of light delay"),
    ("Ctrl+O", "Open a scene or mesh (menu open)"),
    ("Ctrl+S", "Save the scene (menu open)"),
    ("F1 / H", "Show or hide this list"),
    (
        "Drag and drop",
        "Open a .toml scene, add an .obj mesh, or put an image on the selected object",
    ),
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
            ui.columns(5, |columns| {
                for (ui, (tab, name)) in columns.iter_mut().zip([
                    (Tab::Scene, "Scene"),
                    (Tab::Physics, "Physics"),
                    (Tab::Light, "Light"),
                    (Tab::View, "View"),
                    (Tab::Render, "Render"),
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
                    Tab::Render => render_tab(ui, app),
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
                app.pick_file(Pick::Open);
                ui.close_menu();
            }
            if ui.button("Save    Ctrl+S").clicked() {
                app.save();
                ui.close_menu();
            }
            if ui.button("Save as...").clicked() {
                app.pick_file(Pick::SaveAs);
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
            for (topic, texts) in EXAMPLES {
                ui.separator();
                ui.label(RichText::new(topic).color(MUTED).small());
                for text in texts {
                    // Titles come first in the files, so there is no need to parse them whole.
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
        app.pick_file(Pick::Open);
        ui.close_menu();
    }
    if let Some((name, object)) = added {
        app.add_object(NamedObject::new(name, object));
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

    material_editor(ui, app, index);

    if duplicate {
        let mut copy = app.scene.objects[index].clone();
        copy.name += " copy";
        app.add_object(copy);
    }
    if delete {
        app.scene.objects.remove(index);
        app.selected = None;
    }
}

/// What the optional rendering features do with an object.
fn material_editor(ui: &mut Ui, app: &mut App, index: usize) {
    let features = app.rendering.features;
    let mut pick = None;
    let NamedObject {
        object, material, ..
    } = &mut app.scene.objects[index];
    let from_file = matches!(object, SceneObject::Mesh(_));
    heading(ui, "Material");
    Grid::new(("material", index))
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            // What is shown for the values that are not set.
            let defaults = material.apply(&Surface::default());
            for (label, hint, value, default, maximum) in [
                (
                    "Metallic",
                    "0 for paint, plastic or stone, 1 for metal",
                    &mut material.metallic,
                    defaults.metallic,
                    1.0,
                ),
                (
                    "Roughness",
                    "0 is a mirror, 1 is chalk",
                    &mut material.roughness,
                    defaults.roughness,
                    1.0,
                ),
                (
                    "Own light",
                    "1 is as bright as white paper in the sun",
                    &mut material.emission,
                    defaults.emission,
                    MAX_EMISSION,
                ),
            ] {
                row(ui, label, hint, |ui| {
                    material_value(ui, value, default, maximum, from_file)
                });
            }
            row(ui, "Texture", "Color of the surface", |ui| {
                texture_picker(ui, &mut material.texture, from_file, &mut pick);
            });
            row(
                ui,
                "Relief",
                "Image with a normal map, or with heights in gray",
                |ui| relief_picker(ui, material, &mut pick),
            );
            let hint = if matches!(object, SceneObject::Sphere(_) | SceneObject::Mesh(_)) {
                "1 wraps the object once, and smaller values repeat the image"
            } else {
                "Side of the image, in the units of the scene"
            };
            row(ui, "Texture size", hint, |ui| {
                ui.add(
                    DragValue::new(&mut material.texture_size)
                        .speed(0.02)
                        .range(TEXTURE_SIZE_RANGE)
                        .max_decimals(3),
                );
            });
        });
    let unused = [
        (
            "Textures",
            !features.textures && (material.texture.is_some() || material.normal_map.is_some()),
        ),
        (
            "PBR materials",
            !features.pbr
                && (material.emission.is_some()
                    || !features.reflections
                        && (material.metallic.is_some() || material.roughness.is_some())),
        ),
    ];
    for (name, _) in unused.into_iter().filter(|(_, is_unused)| *is_unused) {
        ui.label(RichText::new(format!("Turn on {name} in the Render tab.")).color(WARNING));
    }
    if let Some(pick) = pick {
        app.pick_file(pick);
    }
}

/// A value of a material. Meshes can leave it to their file.
fn material_value(
    ui: &mut Ui,
    value: &mut Option<f64>,
    default: f64,
    maximum: f64,
    from_file: bool,
) {
    ui.horizontal(|ui| {
        if from_file {
            let mut is_set = value.is_some();
            if ui
                .checkbox(&mut is_set, "")
                .on_hover_text("Replace the value of the file")
                .changed()
            {
                *value = is_set.then_some(default);
            }
            if value.is_none() {
                ui.label(RichText::new("from the file").color(MUTED));
                return;
            }
        }
        let mut edited = value.unwrap_or(default);
        ui.spacing_mut().slider_width = 110.0;
        let slider = Slider::new(&mut edited, 0.0..=maximum)
            .logarithmic(maximum > 1.0)
            .smallest_positive(0.01)
            .max_decimals(2);
        if ui.add(slider).changed() {
            *value = Some(edited);
        }
    });
}

fn texture_picker(
    ui: &mut Ui,
    texture: &mut Option<String>,
    from_file: bool,
    pick: &mut Option<Pick>,
) {
    let none = if from_file {
        "From the file"
    } else {
        "Checkers"
    };
    let built_in = |texture: &str| {
        let name = texture.strip_prefix(BUILT_IN_PREFIX)?;
        BUILT_IN_TEXTURES.iter().find(|(known, _)| *known == name)
    };
    let current = match texture.as_deref() {
        None => none.to_owned(),
        Some(file) => built_in(file).map_or_else(|| file_name(file), |(_, label)| (*label).into()),
    };
    egui::ComboBox::from_id_salt("texture")
        .width(170.0)
        .selected_text(current)
        .show_ui(ui, |ui| {
            ui.selectable_value(texture, None, none);
            for (name, label) in BUILT_IN_TEXTURES {
                ui.selectable_value(texture, Some(format!("{BUILT_IN_PREFIX}{name}")), label);
            }
            if ui.button("Image file...").clicked() {
                *pick = Some(Pick::Texture);
            }
        });
}

fn relief_picker(ui: &mut Ui, material: &mut Material, pick: &mut Option<Pick>) {
    ui.horizontal(|ui| {
        let label = material
            .normal_map
            .as_deref()
            .map_or("Image file...".to_owned(), file_name);
        if ui.button(label).clicked() {
            *pick = Some(Pick::NormalMap);
        }
        if material.normal_map.is_some() && ui.button("Remove").clicked() {
            material.normal_map = None;
        }
    });
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or(path.to_owned(), |name| name.to_string_lossy().into_owned())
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
    let is_sunlit = app.rendering.features.is_sunlit();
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
        if !is_sunlit {
            ui.label(
                RichText::new(
                    "The sun settings need this, or the lighting options of the Render tab.",
                )
                .color(MUTED),
            );
        }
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
    ui.add_enabled_ui(light.doppler != DopplerMode::Off || is_sunlit, |ui| {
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
            RichText::new(if is_sunlit {
                "The sun is at rest in the world."
            } else {
                "The sun is at rest in the world. Its direction changes the shift, not the shading."
            })
            .color(MUTED),
        );
    });
    ui.add_enabled_ui(is_sunlit, |ui| {
        heading(ui, "Ambient light");
        ui.add(Slider::new(&mut light.ambient, AMBIENT_RANGE).fixed_decimals(2))
            .on_hover_text("Soft light from every side, relative to the sun")
            .on_disabled_hover_text("Needs PBR materials, Shadows, or Global illumination.");
    });
    let has_exposure = light.doppler == DopplerMode::ColorAndBeaming || is_sunlit;
    ui.add_enabled_ui(has_exposure, |ui| {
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
    // The path decides these while the camera follows it.
    let is_free = !app.is_following_path();
    Grid::new("camera")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            row(ui, "Position", "", |ui| {
                ui.add_enabled_ui(is_free, |ui| {
                    let mut position = app.camera.position();
                    vector(ui, &mut position);
                    app.camera.set_position(position);
                });
            });
            row(ui, "Field of view", "Full horizontal angle", |ui| {
                let slider = Slider::new(&mut app.camera.fov, FOV_RANGE)
                    .fixed_decimals(0)
                    .suffix("°");
                if ui.add_enabled(is_free, slider).changed() {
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
            app.follow_path = false;
        }
        if ui
            .button("Set as start")
            .on_hover_text("Store the current camera in the scene")
            .clicked()
        {
            app.scene.camera.start_from(&app.camera);
        }
    });
    camera_path(ui, app);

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
}

/// The points that the camera goes through by itself.
fn camera_path(ui: &mut Ui, app: &mut App) {
    heading(ui, "Camera path");
    let now = app.scene.time.current;
    if app.scene.camera.path.is_empty() {
        ui.label(
            RichText::new(
                "The camera can move by itself: go somewhere, choose a time in the bar below and \
                 add a point. Repeat it for each place.",
            )
            .color(MUTED),
        );
    } else {
        ui.checkbox(&mut app.follow_path, "Follow the path")
            .on_hover_text("C. Moving the camera yourself also turns it off");
    }
    ui.horizontal(|ui| {
        if ui
            .button(format!("Add point at t = {now:.2}"))
            .on_hover_text("The camera will be at this moment as it is now")
            .clicked()
        {
            // The first point should not take the control away.
            app.follow_path &= !app.scene.camera.path.is_empty();
            app.scene.camera.add_point(now, &app.camera);
        }
        if !app.scene.camera.path.is_empty() && ui.button("Remove all").clicked() {
            app.scene.camera.path.clear();
        }
    });
    if app.scene.camera.path.is_empty() {
        return;
    }

    let mut removed = None;
    Grid::new("camera_path").striped(true).show(ui, |ui| {
        for (index, point) in app.scene.camera.path.iter().enumerate() {
            let is_current = (point.time - now).abs() < 0.005;
            let label = RichText::new(format!("t = {:.2}", point.time));
            if ui
                .selectable_label(is_current, label)
                .on_hover_text("Go to this moment")
                .clicked()
            {
                let time = &mut app.scene.time;
                time.current = point.time.clamp(time.start, time.end);
                app.paused = true;
                app.follow_path = true;
            }
            let [x, y, z] = point.position;
            ui.label(RichText::new(format!("{x:.1}, {y:.1}, {z:.1}")).color(MUTED));
            if ui.small_button("✖").on_hover_text("Remove").clicked() {
                removed = Some(index);
            }
            ui.end_row();
        }
    });
    if let Some(index) = removed {
        app.scene.camera.path.remove(index);
    }

    ui.horizontal(|ui| {
        let target = &mut app.scene.camera.look_at;
        let mut is_looking = target.is_some();
        if ui
            .checkbox(&mut is_looking, "Look at")
            .on_hover_text("Keep this point in the center of the image all along the path")
            .changed()
        {
            *target = is_looking.then_some([0.0, 0.0, 1.0]);
        }
        if let Some(target) = target {
            for component in target {
                ui.add(DragValue::new(component).speed(0.03).max_decimals(3));
            }
        }
    });
    ui.checkbox(&mut app.scene.time.playing, "Play when the scene is opened");
    let physics = &app.scene.physics;
    let fraction = top_speed(&app.scene.camera, physics) / physics.light_speed;
    let is_too_fast =
        fraction > 0.99 && physics.camera_velocity && physics.mode.camera_velocity_applies();
    let text = format!("Top speed along the path: {fraction:.2} c");
    ui.label(RichText::new(text).color(if is_too_fast { WARNING } else { MUTED }))
        .on_hover_text("In units of time of the scene. Move the points apart in time to lower it.");
}

fn render_tab(ui: &mut Ui, app: &mut App) {
    heading(ui, "Optional features");
    ui.label(
        RichText::new("Each one works on its own. Turn off the ones your computer cannot handle.")
            .color(MUTED),
    );
    let features = &mut app.rendering.features;
    for (enabled, name, cost, hint) in [
        (
            &mut features.textures,
            "Textures",
            "cheap",
            "Images on the surfaces: the ones of the meshes and the ones chosen in the Scene tab.",
        ),
        (
            &mut features.pbr,
            "PBR materials",
            "cheap",
            "Physically based materials: metals, highlights, relief and objects that shine, lit by \
             the sun of the Light tab.",
        ),
        (
            &mut features.shadows,
            "Shadows",
            "medium",
            "Objects block the light of the sun. Their shadows take time to arrive too.",
        ),
        (
            &mut features.reflections,
            "Reflections",
            "expensive",
            "Surfaces reflect the other objects, more or less sharply depending on their roughness.",
        ),
        (
            &mut features.global_illumination,
            "Global illumination",
            "expensive",
            "Light bounces between the objects and takes their color with it.",
        ),
    ] {
        ui.horizontal(|ui| {
            ui.checkbox(enabled, name).on_hover_text(hint);
            ui.label(RichText::new(cost).color(MUTED).small());
        });
    }
    ui.horizontal(|ui| {
        if ui.button("All on").clicked() {
            *features = Features {
                textures: true,
                pbr: true,
                shadows: true,
                reflections: true,
                global_illumination: true,
            };
        }
        if ui.button("All off").clicked() {
            *features = Features::default();
        }
    });
    let features = *features;

    heading(ui, "Quality");
    Grid::new("quality")
        .num_columns(2)
        .min_col_width(LABEL_WIDTH)
        .show(ui, |ui| {
            let hint = if features.any() {
                "The edges get smooth by themselves while nothing moves"
            } else {
                "Above 100 % the image is averaged down, which smooths edges"
            };
            row(ui, "Resolution", hint, |ui| {
                ui.add(
                    Slider::new(app.render_scale(), 25.0..=200.0)
                        .fixed_decimals(0)
                        .suffix(" %"),
                );
            });
            row(
                ui,
                "Light bounces",
                "Surfaces that light can visit before the one you see",
                |ui| {
                    ui.add_enabled(
                        features.has_bounces(),
                        Slider::new(&mut app.rendering.bounces, BOUNCES_RANGE),
                    );
                },
            );
            row(
                ui,
                "Samples",
                "Light paths per pixel in each frame. More of them mean less noise while moving, \
                 but fewer frames per second.",
                |ui| {
                    ui.add_enabled(
                        features.has_bounces() || features.shadows,
                        Slider::new(&mut app.rendering.samples, SAMPLES_RANGE),
                    );
                },
            );
            row(
                ui,
                "Reduce noise",
                "Cleans the light that bounces with the previous frames and the pixels around, \
                 which makes each frame slower. Textures and edges stay sharp, but soft \
                 reflections and indirect light are approximate.",
                |ui| {
                    ui.add_enabled(
                        features.has_bounces(),
                        egui::Checkbox::without_text(&mut app.rendering.denoise),
                    );
                },
            );
        });
    let (width, height) = app.render_size;
    ui.label(RichText::new(format!("Rendering {width} x {height} pixels")).color(MUTED));
    if features.any() {
        let (done, needed) = app.refinement();
        ui.add(
            egui::ProgressBar::new(done as f32 / needed as f32)
                .desired_height(6.0)
                .fill(ACCENT),
        );
        ui.label(RichText::new("The image gets cleaner while nothing moves.").color(MUTED));
    }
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
                if app.is_following_path() {
                    options.push("Camera path".to_owned());
                }
                if physics.center_delay {
                    options.push("Delay compensated".to_owned());
                }
                if !options.is_empty() {
                    ui.label(RichText::new(options.join("  |  ")).color(ACCENT));
                }
                ui.label(if app.is_following_path() {
                    format!("Speed {:.2} c", app.camera_speed() / physics.light_speed)
                } else {
                    format!(
                        "Top speed {:.2} c",
                        app.camera_max_speed / physics.light_speed
                    )
                });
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
    let (text, is_error) = match &app.notice {
        _ if app.frames_before_compiling > 0 => (
            "Preparing the new rendering options. This can take a few seconds.",
            false,
        ),
        Some(notice) => (notice.text.as_str(), notice.is_error),
        None => return,
    };
    egui::Area::new("notice".into())
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(area.center_top() + egui::vec2(0.0, 14.0))
        .order(egui::Order::Foreground)
        .interactable(false)
        .show(context, |ui| {
            overlay_frame().show(ui, |ui| {
                ui.set_max_width(520.0);
                let color = if is_error { ERROR } else { Color32::WHITE };
                ui.label(RichText::new(text).color(color));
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
        ui.label("This scene has changes that are not saved.");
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
