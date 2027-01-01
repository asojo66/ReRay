mod advanced;
mod app;
mod bvh;
mod camera_path;
mod gpu;
mod material;
mod math;
mod obj;
mod scene;
mod scene_file;
mod spectrum;
mod textures;
mod ui;

use app::App;
use macroquad::prelude::*;
use macroquad::window::miniquad::conf::{AppleGfxApi, Icon, Platform};
use std::path::Path;

fn window_icon() -> Icon {
    fn pixels<const BYTES: usize>(png: &[u8]) -> [u8; BYTES] {
        Image::from_file_with_format(png, Some(ImageFormat::Png))
            .ok()
            .and_then(|image| image.bytes.try_into().ok())
            .expect("the embedded icons have fixed sizes")
    }
    Icon {
        small: pixels(include_bytes!("../assests/icon/icon-16.png")),
        medium: pixels(include_bytes!("../assests/icon/icon-32.png")),
        big: pixels(include_bytes!("../assests/icon/icon-64.png")),
    }
}

fn window_conf() -> Conf {
    Conf {
        window_title: "ReRay".to_owned(),
        window_width: 1280,
        window_height: 720,
        window_resizable: true,
        icon: Some(window_icon()),
        platform: Platform {
            // The shader and the interface library only support OpenGL.
            apple_gfx_api: AppleGfxApi::OpenGl,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let mut app = App::new();
    if let Some(path) = std::env::args().nth(1) {
        app.open_path(Path::new(&path));
    }
    while app.frame() {
        next_frame().await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icons_match_the_sizes_the_system_expects() {
        let icon = super::window_icon();
        for pixels in [&icon.small[..], &icon.medium[..], &icon.big[..]] {
            assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] == 255));
        }
    }
}
