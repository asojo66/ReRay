//! Wavefront OBJ import.

use crate::material::{Maps, Surface, DEFAULT_ROUGHNESS, MAX_EMISSION};
use crate::math::Vec3;
use crate::scene::{MeshObject, MeshTriangle};
use crate::spectrum::linear_to_srgb;
use std::path::Path;

/// Meshes compiled into the executable are named `builtin:<name>`.
pub const BUILT_IN_PREFIX: &str = "builtin:";
const CAR_OBJ: &[u8] = include_bytes!("../assests/car.obj");
const CAR_MTL: &[u8] = include_bytes!("../assests/car.mtl");

/// Loads the geometry and materials of an OBJ file, with a note about them. Relative
/// paths start at `directory`.
pub fn load_obj_mesh(
    file: &str,
    directory: &Path,
    position: Vec3,
) -> Result<(MeshObject, String), String> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };
    let path = directory.join(file);
    let loaded = match file.strip_prefix(BUILT_IN_PREFIX) {
        Some("car") => tobj::load_obj_buf(&mut &CAR_OBJ[..], &options, |_| {
            tobj::load_mtl_buf(&mut &CAR_MTL[..])
        }),
        Some(name) => return Err(format!("There is no built-in mesh called {name}")),
        None => tobj::load_obj(&path, &options),
    };
    let (models, materials) = loaded.map_err(|error| format!("{file}: {error}"))?;
    let (materials, material_error) = match materials {
        Ok(materials) => (materials, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    let default_color = Vec3::new(0.78, 0.82, 0.9);
    // MTL colors are linear, as exported by Blender, while scene colors are display values.
    let mut triangles = Vec::new();
    for model in models {
        let mesh = model.mesh;
        let color = mesh
            .material_id
            .and_then(|id| surface_color(materials.get(id)?))
            .map_or(default_color, |[red, green, blue]| {
                Vec3::new(
                    linear_to_srgb(red as f64),
                    linear_to_srgb(green as f64),
                    linear_to_srgb(blue as f64),
                )
            });
        let surface = mesh
            .material_id
            .filter(|id| *id < materials.len())
            .map_or(0, |id| id as u16);
        let has_normals = mesh.normals.len() == mesh.positions.len();
        let has_uv = mesh.texcoords.len() / 2 == mesh.positions.len() / 3;
        for indices in mesh.indices.chunks_exact(3) {
            let normal = |index: u32| {
                let offset = index as usize * 3;
                mesh.normals
                    .get(offset..offset + 3)
                    .filter(|_| has_normals)
                    .map_or(Vec3::default(), |normal| {
                        Vec3::new(normal[0] as f64, normal[1] as f64, normal[2] as f64)
                    })
            };
            let uv = |index: u32| {
                let offset = index as usize * 2;
                mesh.texcoords
                    .get(offset..offset + 2)
                    .filter(|uv| has_uv && uv.iter().all(|value| value.is_finite()))
                    .map_or([0.0; 2], |uv| [uv[0] as f64, uv[1] as f64])
            };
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
                color,
                uv: std::array::from_fn(|corner| uv(indices[corner])),
                normals: std::array::from_fn(|corner| normal(indices[corner])),
                surface,
            });
        }
    }
    let note = if let Some(error) = material_error {
        format!("Default color used, MTL not loaded: {error}")
    } else if materials.is_empty() {
        "No MTL materials.".to_owned()
    } else {
        format!("{} materials.", materials.len())
    };
    let source = if file.starts_with(BUILT_IN_PREFIX) {
        file.to_owned()
    } else {
        path.to_string_lossy().into_owned()
    };
    let mut mesh =
        MeshObject::from_triangles(source, position, triangles, Vec3::new(1.0, 1.0, 1.0))?;
    if !materials.is_empty() {
        let images = path.parent().unwrap_or(Path::new(""));
        mesh.surfaces = materials
            .iter()
            .map(|material| read_surface(material, images))
            .collect();
    }
    Ok((mesh, note))
}

/// Linear color of a material. Lights show the color they emit.
fn surface_color(material: &tobj::Material) -> Option<[f32; 3]> {
    let emitted = material.emissive.unwrap_or_default();
    let brightest = emitted.into_iter().fold(0.0, f32::max);
    if brightest > 0.0 {
        return Some(emitted.map(|channel| channel / brightest));
    }
    // A texture already has the color, and some exporters write a black one next to it.
    match (material.diffuse, &material.diffuse_texture) {
        (Some([0.0, 0.0, 0.0]) | None, Some(_)) => Some([1.0; 3]),
        (diffuse, _) => diffuse,
    }
}

/// Reads the PBR extension of MTL (`Pr`, `Pm` and their maps), or the closest equivalent of the
/// classic properties, as Blender writes them.
fn read_surface(material: &tobj::Material, directory: &Path) -> Surface {
    let extra = |name: &str| material.unknown_param.get(name).map(|value| value.trim());
    let number = |name: &str| extra(name)?.parse::<f64>().ok().filter(|n| n.is_finite());
    let image = |value: Option<&str>| {
        let value = value.filter(|value| !value.is_empty())?;
        // Options go before the name of the file.
        let file = if value.starts_with('-') {
            value.split_whitespace().last()?
        } else {
            value
        };
        let file = file.replace('\\', "/");
        Some(directory.join(file).to_string_lossy().into_owned())
    };
    let roughness = number("Pr").unwrap_or_else(|| {
        material.shininess.map_or(DEFAULT_ROUGHNESS, |exponent| {
            1.0 - (exponent as f64 / 1000.0).clamp(0.0, 1.0).sqrt()
        })
    });
    let metallic = number("Pm").unwrap_or_else(|| {
        // Blender stores how metallic a surface is as the ambient color of model 3.
        let ambient = material
            .ambient
            .filter(|_| material.illumination_model == Some(3));
        ambient.map_or(0.0, |[metallic, ..]| metallic as f64)
    });
    let emission = material.emissive.unwrap_or_default();
    Surface {
        metallic: metallic.clamp(0.0, 1.0),
        roughness: roughness.clamp(0.0, 1.0),
        emission: (emission.into_iter().fold(0.0, f32::max) as f64).min(MAX_EMISSION),
        maps: Maps {
            color: image(material.diffuse_texture.as_deref()),
            normal: image(extra("norm").or(material.normal_texture.as_deref())),
            roughness: image(extra("map_Pr")),
            metallic: image(extra("map_Pm")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::load_obj_mesh;
    use crate::math::Vec3;
    use std::path::Path;

    #[test]
    fn obj_loader_triangulates_and_normalizes_a_quad() {
        let path = std::env::temp_dir().join(format!("reray-obj-test-{}.obj", std::process::id()));
        std::fs::write(&path, "v 10 0 0\nv 14 0 0\nv 14 2 0\nv 10 2 0\nf 1 2 3 4\n").unwrap();
        let (imported, _) =
            load_obj_mesh(path.to_str().unwrap(), Path::new(""), Vec3::default()).unwrap();
        let _ = std::fs::remove_file(&path);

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
    fn obj_loader_reads_physically_based_materials_and_texture_coordinates() {
        let directory = std::env::temp_dir().join(format!("reray-pbr-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let obj = directory.join("model.obj");
        let mtl = directory.join("model.mtl");
        std::fs::write(
            &obj,
            "mtllib model.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 2 0\nvt 0 1\nvn 0 0 1\n\
             usemtl steel\nf 1/1/1 2/2/1 3/3/1\nusemtl lamp\nf 1/1/1 2/2/1 3/3/1\n\
             usemtl old\nf 1/1/1 2/2/1 3/3/1\n",
        )
        .unwrap();
        std::fs::write(
            &mtl,
            "newmtl steel\nKd 0 0 0\nPr 0.25\nPm 1\nmap_Kd -s 1 1 1 steel.png\nmap_Pr rough.png\n\
             newmtl lamp\nKd 0 0 0\nKe 4 2 0\nnewmtl old\nKd 1 0 0\nNs 250\nillum 2\n",
        )
        .unwrap();
        let loaded = load_obj_mesh(obj.to_str().unwrap(), Path::new(""), Vec3::default());
        std::fs::remove_file(&obj).unwrap();
        std::fs::remove_file(&mtl).unwrap();
        std::fs::remove_dir(&directory).unwrap();

        let (mesh, _) = loaded.unwrap();
        let [steel, lamp, old] = &mesh.surfaces[..] else {
            panic!("expected three materials");
        };
        assert_eq!((steel.roughness, steel.metallic), (0.25, 1.0));
        let image = steel.maps.color.as_deref().unwrap();
        assert_eq!(Path::new(image), directory.join("steel.png"));
        assert!(steel.maps.roughness.is_some());
        assert_eq!(lamp.emission, 4.0);
        assert!((old.roughness - 0.5).abs() < 1.0e-6);

        let triangle = |surface: u16| {
            let found = mesh.triangles.iter().find(|t| t.surface == surface);
            *found.unwrap()
        };
        assert_eq!(triangle(0).uv, [[0.0, 0.0], [2.0, 0.0], [0.0, 1.0]]);
        assert_eq!(triangle(0).normals[1].z, 1.0);
        // The color comes from the texture or the emitted light.
        assert!((triangle(0).color.x - 1.0).abs() < 1.0e-10);
        assert!(triangle(1).color.x > triangle(1).color.y && triangle(1).color.z == 0.0);
    }

    #[test]
    fn obj_loader_applies_material_colors_and_survives_a_missing_mtl() {
        let directory = std::env::temp_dir().join(format!("reray-mtl-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let obj = directory.join("model.obj");
        let mtl = directory.join("model.mtl");
        std::fs::write(
            &obj,
            "mtllib model.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nusemtl red\nf 1 2 3\nusemtl gray\nf 2 4 3\n",
        )
        .unwrap();
        std::fs::write(&mtl, "newmtl red\nKd 1 0 0\nnewmtl gray\nKd 0.5 0.5 0.5\n").unwrap();
        let with_materials = load_obj_mesh(obj.to_str().unwrap(), Path::new(""), Vec3::default());
        std::fs::remove_file(&mtl).unwrap();
        let without_materials =
            load_obj_mesh(obj.to_str().unwrap(), Path::new(""), Vec3::default());
        std::fs::remove_file(&obj).unwrap();
        std::fs::remove_dir(&directory).unwrap();

        let (mesh, note) = with_materials.unwrap();
        assert_eq!(note, "2 materials.");
        let mut colors: Vec<_> = mesh
            .triangles
            .iter()
            .map(|triangle| triangle.color.clamp_color())
            .collect();
        colors.sort();
        assert_eq!(colors, [[188, 188, 188, 255], [255, 0, 0, 255]]);

        let (mesh, note) = without_materials.unwrap();
        assert_eq!(mesh.triangles.len(), 2);
        assert!(note.starts_with("Default color used"));
    }
}
