//! Spectral color model: what a surface or a star looks like when its light is Doppler shifted.
//!
//! Surfaces are lit by a distant blackbody sun at rest in the world, and reflect a smooth spectrum
//! derived from their RGB color. The light is shifted twice: on its way to a moving surface and
//! then on its way to the camera. The reflected spectrum is linear in the color, so what the
//! observer sees is a matrix that depends only on the second shift and on the temperature of the
//! light received. The matrices are integrated once against the CIE 1931 observer and stored in a
//! texture.

use crate::math::{PhysicsMode, Vec3};
use serde::{Deserialize, Serialize};

/// Temperature of the light that looks white, close to the sRGB white point.
pub const WHITE_TEMPERATURE: f64 = 6500.0;
/// `hc / k` in nm K.
const PLANCK_CONSTANT: f64 = 1.438_777e7;

const FIRST_WAVELENGTH: f64 = 380.0;
const LAST_WAVELENGTH: f64 = 780.0;
const KNOT_SPACING: f64 = 10.0;
const INTEGRATION_STEP: f64 = 5.0;

/// Both axes of the table are spaced evenly in `log2`: the Doppler factor between surface and
/// camera, and the temperature of the received light relative to 6500 K.
const LOWEST_OCTAVE: f64 = -4.0;
const STEPS_PER_OCTAVE: f64 = 16.0;
const DOPPLER_STEPS: usize = 161;
const TEMPERATURE_STEPS: usize = 193;
/// Reflectance for red, green, and blue, near-infrared reflectance, and the bare light.
const COLUMNS: usize = 5;
const ILLUMINANT: usize = 4;

pub const TEXTURE_WIDTH: u16 = (2 * COLUMNS * DOPPLER_STEPS) as u16;
pub const TEXTURE_HEIGHT: u16 = TEMPERATURE_STEPS as u16;

/// Distant light source at rest in the world frame.
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    /// Unit vector pointing towards the sun.
    pub direction: Vec3,
    pub temperature: f64,
}

impl Sun {
    pub fn from_angles(azimuth_degrees: f64, elevation_degrees: f64, temperature: f64) -> Self {
        let (azimuth, elevation) = (azimuth_degrees.to_radians(), elevation_degrees.to_radians());
        Self {
            direction: Vec3::new(
                elevation.cos() * azimuth.cos(),
                elevation.cos() * azimuth.sin(),
                elevation.sin(),
            ),
            temperature,
        }
    }

    /// Frequency of the sunlight received by a moving surface over the emitted one. Reference for
    /// the shader function `sunlight_factor`.
    #[allow(dead_code)]
    pub fn doppler_factor(&self, velocity: Vec3, mode: PhysicsMode, ray_speed: f64) -> f64 {
        let approach = 1.0 + velocity.dot(self.direction) / ray_speed;
        match mode {
            PhysicsMode::Relativistic => {
                approach / (1.0 - velocity.norm_squared() / (ray_speed * ray_speed)).sqrt()
            }
            PhysicsMode::Galilean => approach.abs().max(1.0e-3),
            PhysicsMode::Instantaneous | PhysicsMode::RelativisticInstantaneous => 1.0,
        }
    }
}

/// How the frequency shift between emitter and observer affects the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DopplerMode {
    Off,
    /// Shifts the spectrum but keeps the brightness of a white surface.
    Color,
    /// Shifts the spectrum and applies relativistic beaming.
    ColorAndBeaming,
}

impl DopplerMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Color,
            Self::Color => Self::ColorAndBeaming,
            Self::ColorAndBeaming => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Color => "Color",
            Self::ColorAndBeaming => "Color + beaming",
        }
    }
}

/// Display color of white paper at rest under a sun of the given temperature.
pub fn sunlight_color(temperature: f64) -> Vec3 {
    let bare = vec![[1.0]; integration_wavelengths().count()];
    let [white] = integrate(&observed_light(WHITE_TEMPERATURE), &bare);
    let [light] = integrate(&observed_light(temperature), &bare);
    let balanced = std::array::from_fn(|channel| light[channel] / white[channel]);
    let brightness = luminance(balanced);
    display_color(balanced.map(|channel: f64| channel / brightness))
}

/// CIE 1931 2 degree color matching functions every 10 nm from 380 nm.
#[rustfmt::skip]
const COLOR_MATCHING: [[f64; 3]; 41] = [
    [0.0014, 0.00004, 0.0065],
    [0.0042, 0.0001, 0.0201],
    [0.0143, 0.0004, 0.0679],
    [0.0435, 0.0012, 0.2074],
    [0.1344, 0.004, 0.6456],
    [0.2839, 0.0116, 1.3856],
    [0.3483, 0.023, 1.7471],
    [0.3362, 0.038, 1.7721],
    [0.2908, 0.06, 1.6692],
    [0.1954, 0.091, 1.2876],
    [0.0956, 0.139, 0.813],
    [0.032, 0.208, 0.4652],
    [0.0049, 0.323, 0.272],
    [0.0093, 0.503, 0.1582],
    [0.0633, 0.71, 0.0782],
    [0.1655, 0.862, 0.0422],
    [0.2904, 0.954, 0.0203],
    [0.4334, 0.995, 0.0087],
    [0.5945, 0.995, 0.0039],
    [0.7621, 0.952, 0.0021],
    [0.9163, 0.87, 0.0017],
    [1.0263, 0.757, 0.0011],
    [1.0622, 0.631, 0.0008],
    [1.0026, 0.503, 0.0003],
    [0.8544, 0.381, 0.0002],
    [0.6424, 0.265, 0.0],
    [0.4479, 0.175, 0.0],
    [0.2835, 0.107, 0.0],
    [0.1649, 0.061, 0.0],
    [0.0874, 0.032, 0.0],
    [0.0468, 0.017, 0.0],
    [0.0227, 0.0082, 0.0],
    [0.0114, 0.0041, 0.0],
    [0.0058, 0.0021, 0.0],
    [0.0029, 0.001, 0.0],
    [0.00144, 0.00052, 0.0],
    [0.00069, 0.00025, 0.0],
    [0.00033, 0.00012, 0.0],
    [0.00017, 0.00006, 0.0],
    [0.00008, 0.00003, 0.0],
    [0.00004, 0.000015, 0.0],
];

/// Reflectance of pure red and pure green at the same wavelengths; blue is the remainder to one.
/// These are the smoothest curves (least squared slope) that stay within `[0, 1]`, add up to a
/// flat white, and reproduce each sRGB primary under the 6500 K illuminant, following Mallett and
/// Yuksel, "Spectral Primary Decomposition for Rendering with sRGB Reflectance" (2019).
#[rustfmt::skip]
const RED_GREEN_REFLECTANCE: [[f64; 2]; 41] = [
    [0.0499, 0.0],
    [0.0498, 0.0],
    [0.0495, 0.0],
    [0.0486, 0.0],
    [0.0458, 0.0],
    [0.0384, 0.0],
    [0.0253, 0.0],
    [0.0132, 0.0],
    [0.0145, 0.0049],
    [0.0, 0.1176],
    [0.0, 0.2913],
    [0.0, 0.4949],
    [0.0, 0.6956],
    [0.0, 0.8647],
    [0.0, 0.9741],
    [0.0, 1.0],
    [0.0, 1.0],
    [0.0, 1.0],
    [0.0, 1.0],
    [0.0, 0.9464],
    [0.1966, 0.7481],
    [0.505, 0.472],
    [0.7921, 0.2079],
    [0.9675, 0.0325],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
    [1.0, 0.0],
];

/// Color and brightness of reflected light for every surface shift and light temperature.
pub struct SpectrumTable {
    /// Each column holds linear sRGB for unit luminance of the received light. The fourth
    /// component is only used by the bare light: the logarithm of its luminance relative to 6500 K.
    cells: Vec<[[f64; 4]; COLUMNS]>,
}

impl SpectrumTable {
    pub fn new() -> Self {
        let step_ratio = |step: usize| (LOWEST_OCTAVE + step as f64 / STEPS_PER_OCTAVE).exp2();
        let reflectances: Vec<Vec<[f64; COLUMNS]>> = (0..DOPPLER_STEPS)
            .map(|step| {
                integration_wavelengths()
                    .map(|wavelength| {
                        let [red, green, blue, infrared] =
                            surface_reflectance(wavelength * step_ratio(step));
                        [red, green, blue, infrared, 1.0]
                    })
                    .collect()
            })
            .collect();
        let bare = vec![[1.0]; integration_wavelengths().count()];
        let [white] = integrate(&observed_light(WHITE_TEMPERATURE), &bare);

        let mut cells = Vec::with_capacity(TEMPERATURE_STEPS * DOPPLER_STEPS);
        for temperature_step in 0..TEMPERATURE_STEPS {
            let light = observed_light(step_ratio(temperature_step) * WHITE_TEMPERATURE);
            for reflectance in &reflectances {
                let colors = integrate(&light, reflectance)
                    .map(|color| std::array::from_fn(|channel| color[channel] / white[channel]));
                let luminance = luminance(colors[ILLUMINANT]);
                let mut columns =
                    colors.map(|[red, green, blue]: [f64; 3]| [red, green, blue, 0.0]);
                for value in columns.iter_mut().flatten() {
                    *value /= luminance;
                }
                columns[ILLUMINANT][3] = luminance.ln();
                cells.push(columns);
            }
        }
        Self { cells }
    }

    /// RGBA8 texels holding pairs of 16-bit values; the shader undoes the same mapping.
    pub fn encode(&self) -> Vec<u8> {
        let quantize =
            |value: f64| ((value.clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes();
        self.cells
            .iter()
            .flatten()
            .flat_map(|column| {
                [
                    quantize((column[0] + 2.0) / 10.0),
                    quantize((column[1] + 2.0) / 10.0),
                    quantize((column[2] + 2.0) / 10.0),
                    quantize((column[3] + 64.0) / 80.0),
                ]
            })
            .flatten()
            .collect()
    }

    /// CPU reference of the shader function with the same name. Colors are sRGB display values,
    /// `doppler` is the shift from surface to camera and `sunlight` the one from sun to surface.
    #[allow(dead_code)]
    pub fn doppler_shift(
        &self,
        color: Vec3,
        doppler: f64,
        sunlight: f64,
        temperature: f64,
        mode: DopplerMode,
        exposure: f64,
    ) -> Vec3 {
        if mode == DopplerMode::Off {
            return color;
        }
        let rest_ratio = temperature / WHITE_TEMPERATURE;
        let columns = self.lookup(doppler, rest_ratio * sunlight * doppler);
        let [red, green, blue] = [color.x, color.y, color.z].map(srgb_to_linear);
        let weights = [red, green, blue, red.max(green).max(blue)];
        let gain = if mode == DopplerMode::Color {
            1.0
        } else {
            // The surface sees the sun as a hotter disk that aberration makes `sunlight^2` smaller.
            let rest = self.lookup(1.0, rest_ratio)[ILLUMINANT][3];
            exposure * (columns[ILLUMINANT][3] - rest).exp() / (sunlight * sunlight)
        };
        let mut shifted = [0.0; 3];
        for (column, weight) in columns.iter().zip(weights) {
            for channel in 0..3 {
                shifted[channel] += column[channel] * weight * gain;
            }
        }
        display_color(shifted)
    }

    fn lookup(&self, doppler: f64, light_ratio: f64) -> [[f64; 4]; COLUMNS] {
        let locate = |ratio: f64, steps: usize| {
            let position =
                ((ratio.log2() - LOWEST_OCTAVE) * STEPS_PER_OCTAVE).clamp(0.0, (steps - 1) as f64);
            let step = (position as usize).min(steps - 2);
            (step, position - step as f64)
        };
        let (doppler_step, doppler_fraction) = locate(doppler, DOPPLER_STEPS);
        let (light_step, light_fraction) = locate(light_ratio, TEMPERATURE_STEPS);
        let mut columns = [[0.0; 4]; COLUMNS];
        for (row, row_weight) in [(0, 1.0 - light_fraction), (1, light_fraction)] {
            for (offset, weight) in [(0, 1.0 - doppler_fraction), (1, doppler_fraction)] {
                let cell = &self.cells[(light_step + row) * DOPPLER_STEPS + doppler_step + offset];
                for (value, part) in columns.iter_mut().flatten().zip(cell.iter().flatten()) {
                    *value += part * weight * row_weight;
                }
            }
        }
        columns
    }
}

fn integration_wavelengths() -> impl Iterator<Item = f64> {
    let steps = ((LAST_WAVELENGTH - FIRST_WAVELENGTH) / INTEGRATION_STEP) as usize;
    (0..=steps).map(|step| FIRST_WAVELENGTH + step as f64 * INTEGRATION_STEP)
}

/// Blackbody radiance weighted by the observer's XYZ response at each integration wavelength.
/// `I / f^3` is invariant, so a blackbody shifted by `D` is a blackbody at `D * T`.
fn observed_light(temperature: f64) -> Vec<[f64; 3]> {
    integration_wavelengths()
        .map(|wavelength| {
            let radiance = planck(wavelength, temperature);
            interpolate(&COLOR_MATCHING, wavelength).map(|response| response * radiance)
        })
        .collect()
}

/// Linear sRGB of the light after each of the reflectances sampled at the same wavelengths.
fn integrate<const N: usize>(light: &[[f64; 3]], reflectances: &[[f64; N]]) -> [[f64; 3]; N] {
    let mut sums = [[0.0; 3]; N];
    for (light, reflectance) in light.iter().zip(reflectances) {
        for (sum, reflected) in sums.iter_mut().zip(reflectance) {
            for (total, response) in sum.iter_mut().zip(light) {
                *total += response * reflected;
            }
        }
    }
    sums.map(|[x, y, z]| {
        [
            3.2404542 * x - 1.5371385 * y - 0.4985314 * z,
            -0.9692660 * x + 1.8760108 * y + 0.0415560 * z,
            0.0556434 * x - 0.2040259 * y + 1.0572252 * z,
        ]
    })
}

/// Blackbody spectral radiance per unit wavelength, up to a constant factor.
fn planck(wavelength: f64, temperature: f64) -> f64 {
    (560.0 / wavelength).powi(5) / (PLANCK_CONSTANT / (wavelength * temperature)).exp_m1()
}

/// Reflectance of pure red, green, and blue, and the part shared by any pigment of the same
/// brightness. RGB says nothing outside the visible range, so there the model follows typical
/// paints: they absorb the ultraviolet, their colors converge to a high near-infrared
/// reflectance, and they are nearly black in the thermal infrared.
fn surface_reflectance(wavelength: f64) -> [f64; 4] {
    let [red, green] = interpolate(&RED_GREEN_REFLECTANCE, wavelength);
    let ultraviolet = 0.05 + 0.95 / (1.0 + ((370.0 - wavelength) / 3.0).exp());
    let pigment = 1.0 - smoothstep(LAST_WAVELENGTH, 1000.0, wavelength);
    let near_infrared = 0.1 + 0.8 * (1.0 - smoothstep(1800.0, 3000.0, wavelength));
    let visible = ultraviolet * pigment;
    [
        red * visible,
        green * visible,
        (1.0 - red - green) * visible,
        (1.0 - pigment) * near_infrared,
    ]
}

fn smoothstep(start: f64, end: f64, value: f64) -> f64 {
    let position = ((value - start) / (end - start)).clamp(0.0, 1.0);
    position * position * (3.0 - 2.0 * position)
}

/// Linear interpolation between knots, constant beyond the visible range.
fn interpolate<const N: usize>(knots: &[[f64; N]], wavelength: f64) -> [f64; N] {
    let position =
        ((wavelength - FIRST_WAVELENGTH) / KNOT_SPACING).clamp(0.0, (knots.len() - 1) as f64);
    let index = (position as usize).min(knots.len() - 2);
    let fraction = position - index as f64;
    std::array::from_fn(|component| {
        knots[index][component] * (1.0 - fraction) + knots[index + 1][component] * fraction
    })
}

fn luminance([red, green, blue]: [f64; 3]) -> f64 {
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// Maps linear light to display values. Colors outside the sRGB gamut are desaturated and
/// overexposed ones are dimmed, both without changing their hue channel by channel.
fn display_color(color: [f64; 3]) -> Vec3 {
    let brightness = luminance(color).max(0.0);
    let lowest = color[0].min(color[1]).min(color[2]);
    let saturation = if lowest < 0.0 {
        brightness / (brightness - lowest)
    } else {
        1.0
    };
    let color = color.map(|channel| brightness + (channel - brightness) * saturation);
    let peak = color[0].max(color[1]).max(color[2]).max(1.0);
    let [red, green, blue] = color.map(|channel| linear_to_srgb(channel / peak));
    Vec3::new(red, green, blue)
}

pub fn linear_to_srgb(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 {
        12.92 * value
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn srgb_to_linear(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        observed_light, planck, surface_reflectance, DopplerMode, SpectrumTable, Sun, ILLUMINANT,
        TEXTURE_HEIGHT, TEXTURE_WIDTH,
    };
    use crate::math::{PhysicsMode, Ray, Vec3, Vec4, C};

    #[test]
    fn observer_data_gives_the_known_chromaticity_of_a_blackbody() {
        // Planckian locus at 6500 K: x = 0.3135, y = 0.3237.
        let mut xyz = [0.0; 3];
        for light in observed_light(6500.0) {
            for (sum, value) in xyz.iter_mut().zip(light) {
                *sum += value;
            }
        }
        let total: f64 = xyz.iter().sum();
        assert!((xyz[0] / total - 0.3135).abs() < 5.0e-4);
        assert!((xyz[1] / total - 0.3237).abs() < 5.0e-4);
    }

    #[test]
    fn surfaces_never_reflect_more_light_than_they_receive() {
        for step in 0..1000 {
            let wavelength = 50.0 + 20.0 * step as f64;
            let columns = surface_reflectance(wavelength);
            assert!(columns.iter().all(|value| (-1.0e-9..=1.0).contains(value)));
            assert!(columns.iter().sum::<f64>() <= 1.0 + 1.0e-9);
        }
    }

    #[test]
    fn colors_are_unchanged_without_relative_motion() {
        let table = SpectrumTable::new();
        for color in [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.1, 0.8, 1.0),
            Vec3::new(0.8, 0.4, 0.2),
            Vec3::new(1.0, 1.0, 1.0),
        ] {
            for mode in [DopplerMode::Color, DopplerMode::ColorAndBeaming] {
                let seen = table.doppler_shift(color, 1.0, 1.0, 6500.0, mode, 1.0);
                assert!((seen - color).norm() < 0.01, "{color:?} became {seen:?}");
            }
        }
    }

    #[test]
    fn shifted_white_changes_hue_and_brightness_in_the_right_direction() {
        let table = SpectrumTable::new();
        let gray = Vec3::new(0.4, 0.4, 0.4);
        let mode = DopplerMode::ColorAndBeaming;
        let approaching = table.doppler_shift(gray, 1.3, 1.0, 6500.0, mode, 1.0);
        let receding = table.doppler_shift(gray, 0.8, 1.0, 6500.0, mode, 1.0);
        assert!(approaching.z > approaching.x && approaching.x > gray.x);
        assert!(receding.x > receding.z && receding.x < gray.x);
        // Red paint seen through its green absorption band turns dark.
        let red = table.doppler_shift(
            Vec3::new(1.0, 0.0, 0.0),
            0.7,
            1.0,
            6500.0,
            DopplerMode::Color,
            1.0,
        );
        assert!(red.x < 0.3 && red.y < 0.3 && red.z < 0.3);
    }

    #[test]
    fn beaming_follows_the_shifted_blackbody_spectrum() {
        // The eye peaks at 555 nm, so its brightness must follow Planck's law there.
        let table = SpectrumTable::new();
        let seen = table.lookup(1.0, 64.0)[ILLUMINANT][3] - table.lookup(1.0, 32.0)[ILLUMINANT][3];
        let expected = planck(555.0, 64.0 * 6500.0) / planck(555.0, 32.0 * 6500.0);
        assert!((seen.exp() / expected - 1.0).abs() < 0.002);
    }

    #[test]
    fn table_fits_the_ranges_used_by_the_texture() {
        let table = SpectrumTable::new();
        for column in table.cells.iter().flatten() {
            assert!(column[..3].iter().all(|value| (-2.0..=8.0).contains(value)));
            assert!((-64.0..=16.0).contains(&column[3]));
        }
        assert_eq!(
            table.encode().len(),
            TEXTURE_WIDTH as usize * TEXTURE_HEIGHT as usize * 4
        );
    }

    #[test]
    fn sunlight_shift_and_reflection_shift_compose() {
        // A surface moving towards both the sun and the camera acts as a moving mirror.
        let sun = Sun::from_angles(180.0, 0.0, 6500.0);
        let velocity = Vec3::new(-3.0, 0.0, 0.0);
        let beta = 3.0 / C;
        let received = sun.doppler_factor(velocity, PhysicsMode::Relativistic, C);
        let seen = Ray::new(Vec4::default(), Vec3::new(1.0, 0.0, 0.0), C)
            .to_object_frame(velocity, PhysicsMode::Relativistic, C)
            .doppler_factor();
        assert!((received * seen - (1.0 + beta) / (1.0 - beta)).abs() < 1.0e-12);

        let classical = sun.doppler_factor(velocity, PhysicsMode::Galilean, C);
        assert!((classical - (1.0 + beta)).abs() < 1.0e-12);
        // Sunlight across the motion is still blueshifted by the slow clock of the surface.
        let across = Sun::from_angles(90.0, 0.0, 6500.0);
        let transverse = across.doppler_factor(velocity, PhysicsMode::Relativistic, C);
        assert!((transverse - 1.25).abs() < 1.0e-12);
    }

    #[test]
    fn sun_temperature_tints_surfaces_at_rest_without_dimming_them() {
        let table = SpectrumTable::new();
        let gray = Vec3::new(0.5, 0.5, 0.5);
        for mode in [DopplerMode::Color, DopplerMode::ColorAndBeaming] {
            let warm = table.doppler_shift(gray, 1.0, 1.0, 3000.0, mode, 1.0);
            let cold = table.doppler_shift(gray, 1.0, 1.0, 15000.0, mode, 1.0);
            assert!(warm.x > gray.x && warm.z < gray.z);
            assert!(cold.x < gray.x && cold.z > gray.z);
        }
    }
}
