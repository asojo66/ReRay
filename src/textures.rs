//! Texture images: generation, loading, and packing into a single atlas for the shader.

use crate::material::Maps;
use crate::obj::BUILT_IN_PREFIX;
use crate::spectrum::linear_to_srgb;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Generated textures: name in scene files, and name in the editor.
pub const BUILT_IN_TEXTURES: [(&str, &str); 9] = [
    ("plain", "Plain color"),
    ("bricks", "Bricks"),
    ("wood", "Wood planks"),
    ("tiles", "Glazed tiles"),
    ("steel", "Steel plates"),
    ("rust", "Rusty paint"),
    ("marble", "Marble"),
    ("asphalt", "Asphalt"),
    ("planet", "Planet"),
];

const GENERATED_SIZE: usize = 512;
const MAX_IMAGE_SIZE: usize = 1024;
const ATLAS_WIDTH: usize = 4096;
const MAX_ATLAS_HEIGHT: usize = 4096;

type Pixel = [u8; 4];

/// Square images whose side is a power of two.
pub struct TextureSet {
    /// sRGB color.
    pub color: Option<Image>,
    /// X and Y of the normal, roughness, and metallic.
    pub surface: Option<Image>,
}

#[derive(Clone)]
pub struct Image {
    pub size: usize,
    pub pixels: Vec<Pixel>,
}

impl Image {
    fn from_function(size: usize, pixel: impl Fn(usize, usize) -> Pixel) -> Self {
        let pixels = (0..size * size)
            .map(|index| pixel(index % size, index / size))
            .collect();
        Self { size, pixels }
    }

    fn get(&self, x: usize, y: usize) -> Pixel {
        self.pixels[(y % self.size) * self.size + x % self.size]
    }

    /// The next mipmap level. `is_color` averages light instead of sRGB values.
    fn half(&self, is_color: bool) -> Self {
        Self::from_function(self.size / 2, |x, y| {
            let block =
                [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| self.get(2 * x + dx, 2 * y + dy));
            std::array::from_fn(|channel| {
                let values = block.map(|pixel| pixel[channel] as f32 / 255.0);
                let average = if is_color && channel < 3 {
                    let light = values.map(|value| value.powf(2.2)).iter().sum::<f32>() / 4.0;
                    light.powf(1.0 / 2.2)
                } else {
                    values.iter().sum::<f32>() / 4.0
                };
                to_byte(average)
            })
        })
    }
}

/// Loads textures once and remembers them, including the ones that failed.
#[derive(Default)]
pub struct TextureLibrary {
    sets: HashMap<Maps, Option<Arc<TextureSet>>>,
    errors: Vec<String>,
}

impl TextureLibrary {
    pub fn get(&mut self, maps: &Maps) -> Option<Arc<TextureSet>> {
        if maps.is_empty() {
            return None;
        }
        if let Some(set) = self.sets.get(maps) {
            return set.clone();
        }
        let set = match load(maps) {
            Ok(set) => Some(Arc::new(set)),
            Err(error) => {
                self.errors.push(error);
                None
            }
        };
        self.sets.insert(maps.clone(), set.clone());
        set
    }

    /// Problems found since the last call.
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
}

fn load(maps: &Maps) -> Result<TextureSet, String> {
    let mut set = TextureSet {
        color: None,
        surface: None,
    };
    if let Some(color) = &maps.color {
        if let Some(name) = color.strip_prefix(BUILT_IN_PREFIX) {
            set = generate(name)?;
        } else {
            set.color = Some(read_image(color)?);
        }
    }
    let [normal, roughness, metallic] = [&maps.normal, &maps.roughness, &maps.metallic]
        .map(|path| path.as_deref().map(read_image).transpose());
    let (normal, roughness, metallic) = (normal?.map(as_normal_map), roughness?, metallic?);
    let size = [&normal, &roughness, &metallic]
        .into_iter()
        .flatten()
        .chain(&set.surface)
        .map(|image| image.size)
        .max();
    if let (Some(size), true) = (
        size,
        normal.is_some() || roughness.is_some() || metallic.is_some(),
    ) {
        let generated = set.surface.take();
        let sample = |image: &Option<Image>, x: usize, y: usize| {
            image
                .as_ref()
                .map(|image| image.get(x * image.size / size, y * image.size / size))
        };
        set.surface = Some(Image::from_function(size, |x, y| {
            // Roughness and metallic maps multiply the value of the material, so white is neutral.
            let base = sample(&generated, x, y).unwrap_or([128, 128, 255, 255]);
            let normal = sample(&normal, x, y).unwrap_or(base);
            [
                normal[0],
                normal[1],
                sample(&roughness, x, y).map_or(base[2], |pixel| pixel[0]),
                sample(&metallic, x, y).map_or(base[3], |pixel| pixel[0]),
            ]
        }));
    }
    Ok(set)
}

/// Turns a gray bump map, where brightness is height, into a normal map.
fn as_normal_map(image: Image) -> Image {
    let is_gray = image
        .pixels
        .iter()
        .all(|[red, green, blue, _]| red.abs_diff(*green) < 8 && red.abs_diff(*blue) < 8);
    if !is_gray {
        return image;
    }
    let height = |x: usize, y: usize| image.get(x, y)[0] as f32 / 255.0 * 0.01;
    Image::from_function(image.size, |x, y| {
        let [x_slope, y_slope] = normal_from_heights(image.size, x, y, height);
        [x_slope, y_slope, 255, 255]
    })
}

/// Encoded X and Y of the normal at a pixel. Heights are relative to the side of the image.
fn normal_from_heights(
    size: usize,
    x: usize,
    y: usize,
    height: impl Fn(usize, usize) -> f32,
) -> [u8; 2] {
    let slope = size as f32 / 2.0;
    let along_x = (height(x + 1, y) - height(x + size - 1, y)) * slope;
    // Rows go down, and the Y axis of a normal map goes up.
    let along_y = (height(x, y + size - 1) - height(x, y + 1)) * slope;
    let length = (along_x * along_x + along_y * along_y + 1.0).sqrt();
    [-along_x, -along_y].map(|component| to_byte(0.5 + 0.5 * component / length))
}

/// Reads an image file, resized to a square of the nearest power of two.
fn read_image(path: &str) -> Result<Image, String> {
    let image = image::io::Reader::open(path)
        .map_err(|error| format!("{path}: {error}"))?
        .with_guessed_format()
        .map_err(|error| format!("{path}: {error}"))?
        .decode()
        .map_err(|error| format!("{path}: {error}"))?;
    let size = (image.width().max(image.height()) as usize)
        .next_power_of_two()
        .clamp(4, MAX_IMAGE_SIZE);
    let resized = image
        .resize_exact(
            size as u32,
            size as u32,
            image::imageops::FilterType::Triangle,
        )
        .to_rgba8();
    Ok(Image {
        size,
        pixels: resized.pixels().map(|pixel| pixel.0).collect(),
    })
}

/// Position of an image in the atlas, without its border.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tile {
    pub x: u16,
    pub y: u16,
    /// Zero if there is no image.
    pub size: u16,
}

pub struct Atlas {
    pub width: u16,
    pub height: u16,
    pub bytes: Vec<u8>,
    /// Color and surface tiles of each set, in the order they were given.
    pub tiles: Vec<[Tile; 2]>,
}

/// Packs images with their mipmaps. Every level has a border of one pixel that repeats the
/// opposite side, so that the filter of the GPU works at the edges. The smaller levels go in a
/// column to the right of the first one.
pub fn build_atlas(sets: &[Arc<TextureSet>]) -> Atlas {
    let mut images = Vec::new();
    for (index, set) in sets.iter().enumerate() {
        for (slot, image) in [&set.color, &set.surface].into_iter().enumerate() {
            if let Some(image) = image {
                images.push((index, slot, image.clone()));
            }
        }
    }
    images.sort_by_key(|(_, _, image)| std::cmp::Reverse(image.size));
    let (positions, height) = loop {
        let sizes: Vec<_> = images.iter().map(|(_, _, image)| image.size).collect();
        let (positions, height) = pack(&sizes);
        if height <= MAX_ATLAS_HEIGHT {
            break (positions, height);
        }
        // Too many textures: the largest ones lose detail.
        let largest = sizes[0];
        for (_, slot, image) in images.iter_mut().filter(|(_, _, i)| i.size == largest) {
            *image = image.half(*slot == 0);
        }
    };
    let mut atlas = Atlas {
        width: ATLAS_WIDTH as u16,
        height: height as u16,
        bytes: vec![0; ATLAS_WIDTH * height * 4],
        tiles: vec![[Tile::default(); 2]; sets.len()],
    };
    for ((index, slot, image), (left, top)) in images.into_iter().zip(positions) {
        atlas.tiles[index][slot] = Tile {
            x: left as u16 + 1,
            y: top as u16 + 1,
            size: image.size as u16,
        };
        let size = image.size;
        let mut level = image;
        let (mut x, mut y) = (left, top);
        loop {
            write_bordered(&mut atlas.bytes, x, y, &level);
            if level.size == 1 {
                break;
            }
            y = if x == left { top } else { y + level.size + 2 };
            x = left + size + 2;
            level = level.half(slot == 0);
        }
    }
    atlas
}

/// Places blocks of images sorted by size on shelves. Returns their corners and the total height.
fn pack(sizes: &[usize]) -> (Vec<(usize, usize)>, usize) {
    let (mut x, mut y, mut shelf) = (0, 0, 0);
    let positions = sizes
        .iter()
        .map(|size| {
            let width = size + size / 2 + 4;
            // The column of small levels is a little taller than the image, for its borders.
            let height = size + 2 * size.ilog2() as usize + 2;
            if x + width > ATLAS_WIDTH {
                (x, y) = (0, y + shelf);
                shelf = 0;
            }
            let position = (x, y);
            x += width;
            shelf = shelf.max(height);
            position
        })
        .collect();
    (positions, (y + shelf).max(1))
}

fn write_bordered(bytes: &mut [u8], left: usize, top: usize, image: &Image) {
    for row in 0..image.size + 2 {
        for column in 0..image.size + 2 {
            let pixel = image.get(column + image.size - 1, row + image.size - 1);
            let offset = ((top + row) * ATLAS_WIDTH + left + column) * 4;
            bytes[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
}

/// What a generated texture has at a point. Colors are linear and heights are relative to the
/// side of the texture.
#[derive(Clone, Copy)]
struct Texel {
    color: [f32; 3],
    height: f32,
    roughness: f32,
    metallic: f32,
}

fn generate(name: &str) -> Result<TextureSet, String> {
    let pattern: fn(f32, f32) -> Texel = match name {
        "plain" => {
            let white = |_, _| [255; 4];
            return Ok(TextureSet {
                color: Some(Image::from_function(4, white)),
                surface: None,
            });
        }
        "bricks" => bricks,
        "wood" => wood,
        "tiles" => tiles,
        "steel" => steel,
        "rust" => rust,
        "marble" => marble,
        "asphalt" => asphalt,
        "planet" => planet,
        _ => return Err(format!("There is no built-in texture called {name}")),
    };
    let size = GENERATED_SIZE;
    let texels: Vec<_> = (0..size * size)
        .map(|index| {
            let center = |position: usize| (position as f32 + 0.5) / size as f32;
            pattern(center(index % size), center(index / size))
        })
        .collect();
    let at = |x: usize, y: usize| texels[(y % size) * size + x % size];
    let color = Image::from_function(size, |x, y| {
        let [red, green, blue] = at(x, y)
            .color
            .map(|value| to_byte(linear_to_srgb(value as f64) as f32));
        [red, green, blue, 255]
    });
    let surface = Image::from_function(size, |x, y| {
        let [x_slope, y_slope] = normal_from_heights(size, x, y, |x, y| at(x, y).height);
        let texel = at(x, y);
        [
            x_slope,
            y_slope,
            to_byte(texel.roughness),
            to_byte(texel.metallic),
        ]
    });
    Ok(TextureSet {
        color: Some(color),
        surface: Some(surface),
    })
}

fn to_byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn smoothstep(start: f32, end: f32, value: f32) -> f32 {
    let part = ((value - start) / (end - start)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

fn blend(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    std::array::from_fn(|channel| mix(from[channel], to[channel], part))
}

fn scale(color: [f32; 3], gain: f32) -> [f32; 3] {
    color.map(|value| value * gain)
}

/// Random value in 0..1 for integer coordinates.
fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut state = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D)
        ^ seed.wrapping_mul(0x27D4_EB2F);
    state = (state ^ (state >> 15)).wrapping_mul(0x2C1B_3C6D);
    state = (state ^ (state >> 12)).wrapping_mul(0x297A_2D39);
    (state ^ (state >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise in 0..1 with `cells` cells per side, which repeats seamlessly.
fn noise(u: f32, v: f32, cells: [i32; 2], seed: u32) -> f32 {
    let (x, y) = (u * cells[0] as f32, v * cells[1] as f32);
    let (column, row) = (x.floor(), y.floor());
    let (part_x, part_y) = (
        smoothstep(0.0, 1.0, x - column),
        smoothstep(0.0, 1.0, y - row),
    );
    let corner = |dx: i32, dy: i32| {
        hash(
            (column as i32 + dx).rem_euclid(cells[0]),
            (row as i32 + dy).rem_euclid(cells[1]),
            0,
            seed,
        )
    };
    mix(
        mix(corner(0, 0), corner(1, 0), part_x),
        mix(corner(0, 1), corner(1, 1), part_x),
        part_y,
    )
}

/// Noise with detail at several scales, in 0..1.
fn fractal(u: f32, v: f32, cells: [i32; 2], octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut total) = (0.0, 0.0);
    for octave in 0..octaves {
        let weight = 0.5_f32.powi(octave as i32);
        let cells = cells.map(|count| count << octave);
        sum += weight * noise(u, v, cells, seed + octave);
        total += weight;
    }
    sum / total
}

/// Distance from a point to the edge of a cell, where `part` goes from 0 to 1 inside it.
fn edge(part: f32, length: f32) -> f32 {
    part.min(1.0 - part) * length
}

fn bricks(u: f32, v: f32) -> Texel {
    let (columns, rows) = (4.0, 10.0);
    let row = (v * rows).floor();
    let x = u * columns + if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let column = x.floor().rem_euclid(columns);
    let wobble = (fractal(u, v, [16, 16], 3, 5) - 0.5) * 0.008;
    let border = edge(x.fract(), 1.0 / columns).min(edge((v * rows).fract(), 1.0 / rows)) + wobble;
    let brick = smoothstep(0.005, 0.011, border);
    let tone = hash(column as i32, row as i32, 0, 1);
    let grain = fractal(u, v, [48, 48], 4, 9);
    let clay = blend([0.30, 0.065, 0.035], [0.50, 0.17, 0.085], tone);
    let clay = scale(clay, 0.65 + 0.7 * grain);
    let mortar = scale([0.46, 0.43, 0.38], 0.7 + 0.5 * grain);
    Texel {
        color: blend(mortar, clay, brick),
        height: 0.008 * brick + 0.005 * grain,
        roughness: mix(0.95, 0.75 + 0.15 * grain, brick),
        metallic: 0.0,
    }
}

fn wood(u: f32, v: f32) -> Texel {
    let planks = 4.0;
    let plank = (v * planks).floor();
    let joint = (u + hash(plank as i32, 0, 0, 3)).fract();
    let border = edge((v * planks).fract(), 1.0 / planks).min(edge(joint, 1.0));
    let board = smoothstep(0.001, 0.004, border);
    let seed = 20 + plank as u32;
    let bend = fractal(u, v, [3, 8], 3, seed);
    let rings = ((v * 9.0 + bend * 2.6) * TAU).sin() * 0.5 + 0.5;
    let fibers = fractal(u, v, [6, 128], 3, seed + 7);
    let tone = 0.75 + 0.5 * hash(plank as i32, 1, 0, 4);
    let color = blend([0.20, 0.085, 0.032], [0.46, 0.25, 0.11], rings.powf(1.5));
    let color = scale(color, tone * (0.7 + 0.6 * fibers));
    Texel {
        color: blend([0.02, 0.012, 0.008], color, board),
        height: 0.005 * board + 0.0012 * fibers + 0.0006 * rings,
        roughness: mix(0.9, 0.38 + 0.22 * fibers, board),
        metallic: 0.0,
    }
}

fn tiles(u: f32, v: f32) -> Texel {
    let count = 4.0;
    let (x, y) = (u * count, v * count);
    let border = edge(x.fract(), 1.0 / count).min(edge(y.fract(), 1.0 / count));
    let tile = smoothstep(0.004, 0.012, border);
    let (column, row) = (x.floor() as i32, y.floor() as i32);
    let tone = 0.85 + 0.15 * hash(column, row, 0, 6);
    let cloud = fractal(u, v, [8, 8], 4, 31);
    let glaze = if (column + row) % 2 == 0 {
        [0.72, 0.72, 0.68]
    } else {
        [0.045, 0.16, 0.23]
    };
    let glaze = scale(glaze, tone * (0.85 + 0.3 * cloud));
    Texel {
        color: blend([0.25, 0.24, 0.22], glaze, tile),
        height: 0.008 * tile,
        roughness: mix(0.9, 0.06 + 0.08 * cloud, tile),
        metallic: 0.0,
    }
}

fn steel(u: f32, v: f32) -> Texel {
    let count = 2.0;
    let (x, y) = ((u * count).fract(), (v * count).fract());
    let border = edge(x, 1.0 / count).min(edge(y, 1.0 / count));
    let plate = smoothstep(0.002, 0.007, border);
    let corner = |part: f32| (part.min(1.0 - part) - 0.09) / count;
    let distance = corner(x).hypot(corner(y)) / 0.016;
    let rivet = (1.0 - distance * distance).max(0.0).sqrt();
    let brushed = fractal(u, v, [4, 256], 2, 41);
    let stains = fractal(u, v, [4, 4], 5, 47);
    Texel {
        color: scale(
            [0.56, 0.57, 0.58],
            (0.25 + 0.75 * plate) * (0.8 + 0.3 * stains),
        ),
        height: 0.006 * plate + 0.011 * rivet + 0.0002 * brushed,
        roughness: mix(0.8, 0.18 + 0.14 * brushed + 0.2 * stains, plate),
        metallic: mix(0.5, 1.0, plate),
    }
}

fn rust(u: f32, v: f32) -> Texel {
    let cover = fractal(u, v, [5, 5], 6, 61) + 0.15 * (fractal(u, v, [40, 40], 3, 67) - 0.5);
    let rusty = smoothstep(0.48, 0.55, cover);
    let grain = fractal(u, v, [64, 64], 3, 71);
    let paint = scale(
        [0.05, 0.22, 0.20],
        0.85 + 0.3 * fractal(u, v, [6, 6], 4, 73),
    );
    let oxide = blend([0.10, 0.028, 0.012], [0.42, 0.14, 0.035], grain);
    Texel {
        color: blend(paint, oxide, rusty),
        height: 0.004 * (1.0 - rusty) + 0.006 * grain * rusty,
        roughness: mix(0.28, 0.9, rusty),
        metallic: 0.35 * rusty * (1.0 - grain),
    }
}

fn marble(u: f32, v: f32) -> Texel {
    let warp = fractal(u, v, [3, 3], 6, 81);
    let other = fractal(u, v, [4, 4], 6, 87);
    let vein = |value: f32, width: f32| (1.0 - ((value - 0.5).abs() / width)).clamp(0.0, 1.0);
    let dark = 0.8 * vein(warp, 0.035).powi(2) + 0.35 * vein(other, 0.09);
    let cloud = fractal(u, v, [6, 6], 4, 91);
    Texel {
        color: blend(
            scale([0.80, 0.78, 0.74], 0.85 + 0.2 * cloud),
            [0.16, 0.16, 0.18],
            dark.min(0.9),
        ),
        height: 0.0,
        roughness: 0.08 + 0.1 * dark.min(1.0),
        metallic: 0.0,
    }
}

fn asphalt(u: f32, v: f32) -> Texel {
    let stones = noise(u, v, [128, 128], 101);
    let fine = noise(u, v, [256, 256], 103);
    let patches = fractal(u, v, [4, 4], 4, 107);
    let light = (0.045 + 0.05 * patches) * (0.55 + 0.6 * stones + 0.3 * fine);
    let pebble = smoothstep(0.86, 0.95, stones);
    Texel {
        color: blend([light; 3], [0.24, 0.23, 0.21], pebble),
        height: 0.0035 * stones + 0.0012 * fine,
        roughness: 0.78 + 0.18 * fine,
        metallic: 0.0,
    }
}

/// Continents drawn with noise in space, so that the map has no seam or pinched poles.
fn planet(u: f32, v: f32) -> Texel {
    let (longitude, colatitude) = (u * TAU, v * PI);
    let point = [
        colatitude.sin() * longitude.cos(),
        colatitude.sin() * longitude.sin(),
        colatitude.cos(),
    ];
    let relief = spherical_fractal(point, 1.7, 7, 111);
    let detail = spherical_fractal(point, 9.0, 4, 131);
    let latitude = point[2].abs();
    let land = smoothstep(0.515, 0.525, relief);
    let ice = smoothstep(0.86, 0.90, latitude + 0.18 * (detail - 0.5));
    let depth = smoothstep(0.35, 0.52, relief);
    let water = blend([0.004, 0.02, 0.09], [0.015, 0.13, 0.20], depth.powi(3));
    let dry = smoothstep(0.12, 0.30, latitude) * (1.0 - smoothstep(0.35, 0.55, latitude));
    let plants = blend([0.035, 0.11, 0.025], [0.10, 0.15, 0.05], detail);
    let plains = blend(
        plants,
        [0.45, 0.30, 0.14],
        dry * smoothstep(0.4, 0.6, detail),
    );
    let rocks = blend(plains, [0.22, 0.17, 0.13], smoothstep(0.60, 0.70, relief));
    let clouds = smoothstep(0.56, 0.72, spherical_fractal(point, 3.0, 6, 151));
    let ground = blend(blend(water, rocks, land), [0.80, 0.84, 0.88], ice);
    let solid = land.max(ice);
    Texel {
        color: blend(ground, [0.85; 3], 0.9 * clouds),
        height: 0.05 * (relief - 0.52).max(0.0) * land * (1.0 - clouds),
        roughness: mix(mix(0.18, 0.85, solid), 0.95, clouds),
        metallic: 0.0,
    }
}

fn spherical_fractal(point: [f32; 3], frequency: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut total) = (0.0, 0.0);
    for octave in 0..octaves {
        let weight = 0.5_f32.powi(octave as i32);
        let position = point.map(|value| value * frequency * (1 << octave) as f32 + 19.7);
        let cell = position.map(f32::floor);
        let part: [f32; 3] =
            std::array::from_fn(|axis| smoothstep(0.0, 1.0, position[axis] - cell[axis]));
        let corner = |dx: i32, dy: i32, dz: i32| {
            hash(
                cell[0] as i32 + dx,
                cell[1] as i32 + dy,
                cell[2] as i32 + dz,
                seed + octave,
            )
        };
        let face = |dz: i32| {
            mix(
                mix(corner(0, 0, dz), corner(1, 0, dz), part[0]),
                mix(corner(0, 1, dz), corner(1, 1, dz), part[0]),
                part[1],
            )
        };
        sum += weight * mix(face(0), face(1), part[2]);
        total += weight;
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built_in(name: &str) -> Maps {
        Maps {
            color: Some(format!("{BUILT_IN_PREFIX}{name}")),
            ..Maps::default()
        }
    }

    #[test]
    fn built_in_textures_have_detail_and_repeat_without_seams() {
        std::thread::scope(|scope| {
            for (name, _) in BUILT_IN_TEXTURES.iter().skip(1) {
                scope.spawn(move || {
                    let set = load(&built_in(name)).unwrap();
                    let color = set.color.unwrap();
                    let light = |x: usize, y: usize| color.get(x, y)[1] as f32;
                    let contrast = |from: usize, to: usize| {
                        (0..color.size)
                            .map(|y| (light(from, y) - light(to, y)).abs())
                            .sum::<f32>()
                            / color.size as f32
                    };
                    let last = color.size - 1;
                    let inside = (0..last).map(|x| contrast(x, x + 1)).fold(0.0, f32::max);
                    assert!(inside > 0.5, "{name} is flat");
                    assert!(contrast(last, 0) <= inside + 1.0, "{name} has a seam");
                });
            }
        });
    }

    #[test]
    fn plain_surfaces_do_not_change_the_color() {
        let set = load(&built_in("plain")).unwrap();
        assert!(set.surface.is_none());
        assert!(set.color.unwrap().pixels.iter().all(|p| *p == [255; 4]));
    }

    #[test]
    fn mipmaps_average_light() {
        let board = Image::from_function(4, |x, y| [if (x + y) % 2 == 0 { 255 } else { 0 }; 4]);
        let half = board.half(true);
        // Half of the light is a light gray, not the middle of the scale.
        assert!((180..=190).contains(&half.get(0, 0)[0]));
        assert_eq!(half.get(0, 0)[3], 128);
    }

    #[test]
    fn atlas_tiles_do_not_overlap_and_repeat_at_their_borders() {
        let set = |size: usize, seed: u8| {
            Arc::new(TextureSet {
                color: Some(Image::from_function(size, |x, y| {
                    [seed, x as u8, y as u8, 255]
                })),
                surface: None,
            })
        };
        let sets = [set(16, 1), set(64, 2), set(16, 3)];
        let atlas = build_atlas(&sets);
        let pixel = |x: usize, y: usize| {
            let offset = (y * atlas.width as usize + x) * 4;
            &atlas.bytes[offset..offset + 4]
        };
        for (index, tile) in atlas.tiles.iter().enumerate() {
            let [color, surface] = *tile;
            assert_eq!(surface, Tile::default());
            let (x, y, size) = (color.x as usize, color.y as usize, color.size as usize);
            for row in 0..size {
                for column in 0..size {
                    let expected = [index as u8 + 1, column as u8, row as u8, 255];
                    assert_eq!(pixel(x + column, y + row), expected);
                }
                assert_eq!(pixel(x - 1, y + row), pixel(x + size - 1, y + row));
            }
            // The second level starts at the top of the column on the right.
            assert_eq!(pixel(x + size + 2, y)[0], index as u8 + 1);
        }
    }

    #[test]
    fn crowded_atlases_reduce_the_resolution() {
        let image = Image::from_function(1024, |_, _| [7; 4]);
        let set = Arc::new(TextureSet {
            color: Some(image.clone()),
            surface: Some(image),
        });
        let atlas = build_atlas(&vec![set; 12]);
        assert!(atlas.height as usize <= MAX_ATLAS_HEIGHT);
        assert!(atlas.tiles.iter().flatten().all(|tile| tile.size == 512));
    }

    #[test]
    fn missing_images_are_reported_once() {
        let mut library = TextureLibrary::default();
        let maps = Maps {
            color: Some("no/such/image.png".to_owned()),
            ..Maps::default()
        };
        assert!(library.get(&maps).is_none());
        assert!(library.get(&maps).is_none());
        assert_eq!(library.take_errors().len(), 1);
        assert!(library.take_errors().is_empty());
    }
}
