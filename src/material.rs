//! Surface properties used by the optional rendering features.

use crate::obj::BUILT_IN_PREFIX;

pub const DEFAULT_ROUGHNESS: f64 = 0.5;
pub const MAX_EMISSION: f64 = 100.0;

/// Images that cover a surface: paths, or `builtin:<name>` for the generated ones, which include
/// every map.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Maps {
    pub color: Option<String>,
    pub normal: Option<String>,
    pub roughness: Option<String>,
    pub metallic: Option<String>,
}

impl Maps {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the color is a generated texture, which brings its own roughness and metallic.
    fn is_generated(&self) -> bool {
        self.color
            .as_deref()
            .and_then(|color| color.strip_prefix(BUILT_IN_PREFIX))
            .is_some_and(|name| name != "plain")
    }
}

/// A material read from an MTL file, or the result of applying the settings of an object.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    /// 0 for paint, plastic or stone, and 1 for metals.
    pub metallic: f64,
    /// 0 for a mirror and 1 for chalk.
    pub roughness: f64,
    /// Light emitted, relative to white paper in full sunlight.
    pub emission: f64,
    pub maps: Maps,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            metallic: 0.0,
            roughness: DEFAULT_ROUGHNESS,
            emission: 0.0,
            maps: Maps::default(),
        }
    }
}

/// Settings of an object. What is not set comes from the file of a mesh, or has a default.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub metallic: Option<f64>,
    pub roughness: Option<f64>,
    pub emission: Option<f64>,
    pub texture: Option<String>,
    pub normal_map: Option<String>,
    /// Side of the texture in scene units, or as a fraction of the whole for spheres and meshes.
    pub texture_size: f64,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            metallic: None,
            roughness: None,
            emission: None,
            texture: None,
            normal_map: None,
            texture_size: 1.0,
        }
    }
}

impl Material {
    /// The material without any image, for when textures are off or could not be loaded.
    pub fn apply_without_maps(&self, file: &Surface) -> Surface {
        let value = |setting: Option<f64>, file: f64| setting.unwrap_or(file).clamp(0.0, 1.0);
        Surface {
            metallic: value(self.metallic, file.metallic),
            roughness: value(self.roughness, file.roughness),
            maps: Maps::default(),
            ..self.apply(file)
        }
    }

    /// Combines the settings with the material that a mesh file gives to the same surface.
    pub fn apply(&self, file: &Surface) -> Surface {
        let mut maps = if self.texture.is_some() {
            Maps {
                color: self.texture.clone(),
                ..Maps::default()
            }
        } else {
            file.maps.clone()
        };
        if self.normal_map.is_some() {
            maps.normal.clone_from(&self.normal_map);
        }
        // Images multiply these values, so they are neutral unless the object sets them.
        let generated = maps.is_generated();
        let value = |setting: Option<f64>, file: f64, has_image: bool| {
            let default = if has_image || generated { 1.0 } else { file };
            setting.unwrap_or(default).clamp(0.0, 1.0)
        };
        Surface {
            metallic: value(self.metallic, file.metallic, maps.metallic.is_some()),
            roughness: value(self.roughness, file.roughness, maps.roughness.is_some()),
            emission: self
                .emission
                .unwrap_or(file.emission)
                .clamp(0.0, MAX_EMISSION),
            maps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Maps, Material, Surface};

    #[test]
    fn object_settings_replace_only_what_they_set() {
        let file = Surface {
            metallic: 1.0,
            roughness: 0.3,
            emission: 0.0,
            maps: Maps {
                color: Some("paint.png".to_owned()),
                roughness: Some("rough.png".to_owned()),
                ..Maps::default()
            },
        };
        let untouched = Material::default().apply(&file);
        assert_eq!(untouched.maps, file.maps);
        // An image of roughness is used as it is.
        assert_eq!((untouched.metallic, untouched.roughness), (1.0, 1.0));

        let polished = Material {
            roughness: Some(0.0),
            ..Material::default()
        };
        assert_eq!(polished.apply(&file).roughness, 0.0);
        assert_eq!(polished.apply(&file).metallic, 1.0);

        let bricks = Material {
            texture: Some("builtin:bricks".to_owned()),
            ..Material::default()
        };
        // Without the images, their metallic does not apply either.
        assert_eq!(bricks.apply(&Surface::default()).metallic, 1.0);
        let painted = bricks.apply_without_maps(&Surface::default());
        assert_eq!(painted, Surface::default());
        // The other maps of the file belong to the texture that was replaced.
        assert_eq!(bricks.apply(&file).maps.roughness, None);

        let plain = Material {
            texture: Some("builtin:plain".to_owned()),
            ..Material::default()
        };
        assert_eq!(plain.apply(&file).roughness, 0.3);
    }
}
