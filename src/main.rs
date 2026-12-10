mod math;
mod scene;

use macroquad::prelude::*;
use math::{Camera, PhysicsMode, Vec3};
use rayon::prelude::*;
use scene::{default_scene, render_pixel};

const WIDTH: usize = 560;
const HEIGHT: usize = 240;
const START_TIME: f64 = -1.0;
const END_TIME: f64 = 3.0;
const CAMERA_MOVE_SPEED: f64 = 4.0;
const CAMERA_TURN_SPEED: f64 = 1.5;

fn window_conf() -> Conf {
    Conf {
        window_title: "Relativistic Raytracer".to_owned(),
        window_width: (WIDTH * 2) as i32,
        window_height: (HEIGHT * 2) as i32,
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
    let objects = default_scene();
    let mut pixels = vec![0_u8; WIDTH * HEIGHT * 4];
    let texture = Texture2D::from_rgba8(WIDTH as u16, HEIGHT as u16, &pixels);
    texture.set_filter(FilterMode::Nearest);
    let mut time = START_TIME;
    let mut paused = false;
    let mut mode = PhysicsMode::Relativistic;

    loop {
        let frame_delta = get_frame_time() as f64;
        let forward = key_axis(KeyCode::W, KeyCode::S);
        let right = key_axis(KeyCode::D, KeyCode::A);
        camera.move_local(forward, right, CAMERA_MOVE_SPEED * frame_delta);
        let rising = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let falling = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let vertical = match (rising, falling) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => 0.0,
        };
        camera.move_vertical(vertical, CAMERA_MOVE_SPEED * frame_delta);
        let yaw = key_axis(KeyCode::Left, KeyCode::Right) * CAMERA_TURN_SPEED * frame_delta;
        let pitch = key_axis(KeyCode::Up, KeyCode::Down) * CAMERA_TURN_SPEED * frame_delta;
        camera.rotate(yaw, pitch);

        if is_key_pressed(KeyCode::Space) {
            paused = !paused;
        }
        if is_key_pressed(KeyCode::Key1) {
            mode = PhysicsMode::Instantaneous;
        } else if is_key_pressed(KeyCode::Key2) {
            mode = PhysicsMode::Galilean;
        } else if is_key_pressed(KeyCode::Key3) {
            mode = PhysicsMode::RelativisticInstantaneous;
        } else if is_key_pressed(KeyCode::Key4) {
            mode = PhysicsMode::Relativistic;
        }
        if is_key_down(KeyCode::Comma) {
            time -= frame_delta;
        }
        if is_key_down(KeyCode::Period) {
            time += frame_delta;
        }
        if !paused && !is_key_down(KeyCode::Comma) && !is_key_down(KeyCode::Period) {
            time += frame_delta;
        }
        if time > END_TIME {
            time = START_TIME;
        } else if time < START_TIME {
            time = END_TIME;
        }

        pixels
            .par_chunks_mut(WIDTH * 4)
            .enumerate()
            .for_each(|(y, row)| {
                let source_y = HEIGHT - 1 - y;
                for x in 0..WIDTH {
                    let pixel = render_pixel(camera.ray(x, source_y, time), &objects, mode);
                    let offset = x * 4;
                    row[offset..offset + 4].copy_from_slice(&pixel);
                }
            });
        texture.update_from_bytes(WIDTH as u32, HEIGHT as u32, &pixels);

        clear_background(BLACK);
        draw_texture_ex(
            &texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(screen_width(), screen_height())),
                ..Default::default()
            },
        );
        draw_text(
            &format!(
                "t={time:.2} {} | {} | 1-4 mode | ,/. time | WASD move | Shift/Ctrl up/down | Arrows look",
                if paused { "PAUSED" } else { "LIVE" },
                mode.label()
            ),
            12.0,
            28.0,
            20.0,
            WHITE,
        );
        draw_fps();
        next_frame().await;
    }
}

fn key_axis(positive: KeyCode, negative: KeyCode) -> f64 {
    (if is_key_down(positive) { 1.0 } else { 0.0 })
        - (if is_key_down(negative) { 1.0 } else { 0.0 })
}
