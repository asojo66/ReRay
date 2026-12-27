//! Wavefront OBJ import.

use crate::math::Vec3;
use crate::scene::{MeshObject, MeshTriangle};
use crate::spectrum::linear_to_srgb;
use std::path::Path;

/// Meshes compiled into the executable are named `builtin:<name>`.
pub const BUILT_IN_PREFIX: &str = "builtin:";
const CAR_OBJ: &[u8] = include_bytes!("../assests/car.obj");
const CAR_MTL: &[u8] = include_bytes!("../assests/car.mtl");

/// Loads the geometry and diffuse colors of an OBJ file, with a note about its materials. Relative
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
            .and_then(|id| materials.get(id)?.diffuse)
            .map_or(default_color, |[red, green, blue]| {
                Vec3::new(
                    linear_to_srgb(red as f64),
                    linear_to_srgb(green as f64),
                    linear_to_srgb(blue as f64),
                )
            });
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
                color,
            });
        }
    }
    let note = if let Some(error) = material_error {
        format!("Default color used, MTL not loaded: {error}")
    } else if materials.is_empty() {
        "No MTL materials.".to_owned()
    } else if materials
        .iter()
        .any(|material| material.diffuse_texture.is_some())
    {
        format!("{} materials; textures are ignored.", materials.len())
    } else {
        format!("{} materials.", materials.len())
    };
    let source = if file.starts_with(BUILT_IN_PREFIX) {
        file.to_owned()
    } else {
        path.to_string_lossy().into_owned()
    };
    let mesh = MeshObject::from_triangles(source, position, triangles, Vec3::new(1.0, 1.0, 1.0))?;
    Ok((mesh, note))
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
