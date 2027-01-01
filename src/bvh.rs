//! Bounding volume hierarchy for imported meshes, laid out for stackless traversal in a shader.

use crate::math::Vec3;
use crate::scene::MeshTriangle;

const MAX_LEAF_TRIANGLES: usize = 4;

/// Nodes are stored in depth-first order. A ray that enters a node continues with the next one;
/// a ray that misses it jumps to `skip`, the first node outside its subtree.
#[derive(Clone, Copy, Debug)]
pub struct BvhNode {
    pub minimum: [u16; 3],
    pub maximum: [u16; 3],
    pub skip: u32,
    pub first_triangle: u32,
    /// Zero for interior nodes.
    pub triangle_count: u8,
}

/// Maps a normalized mesh coordinate in `[-1, 1]` to the 16-bit value stored on the GPU.
pub fn quantize(component: f64) -> u16 {
    ((component.clamp(-1.0, 1.0) + 1.0) * 32767.5).round() as u16
}

/// Builds the hierarchy, reordering `triangles` so that every leaf covers a contiguous range.
pub fn build(triangles: &mut [MeshTriangle]) -> Vec<BvhNode> {
    let mut nodes = Vec::new();
    if !triangles.is_empty() {
        build_node(triangles, 0, &mut nodes);
    }
    nodes
}

fn build_node(triangles: &mut [MeshTriangle], first: usize, nodes: &mut Vec<BvhNode>) {
    let (minimum, maximum) = quantized_bounds(triangles);
    let index = nodes.len();
    let is_leaf = triangles.len() <= MAX_LEAF_TRIANGLES;
    nodes.push(BvhNode {
        minimum,
        maximum,
        skip: 0,
        first_triangle: first as u32,
        triangle_count: if is_leaf { triangles.len() as u8 } else { 0 },
    });
    if !is_leaf {
        let axis = widest_centroid_axis(triangles);
        let middle = triangles.len() / 2;
        triangles.select_nth_unstable_by(middle, |left, right| {
            component(centroid(left), axis).total_cmp(&component(centroid(right), axis))
        });
        let (left, right) = triangles.split_at_mut(middle);
        build_node(left, first, nodes);
        build_node(right, first + middle, nodes);
    }
    nodes[index].skip = nodes.len() as u32;
}

/// Bounds of the quantized vertices, one step wider so flat boxes keep some thickness.
fn quantized_bounds(triangles: &[MeshTriangle]) -> ([u16; 3], [u16; 3]) {
    let mut minimum = [u16::MAX; 3];
    let mut maximum = [0_u16; 3];
    for vertex in triangles
        .iter()
        .flat_map(|triangle| [triangle.a, triangle.b, triangle.c])
    {
        for axis in 0..3 {
            let value = quantize(component(vertex, axis));
            minimum[axis] = minimum[axis].min(value.saturating_sub(1));
            maximum[axis] = maximum[axis].max(value.saturating_add(1));
        }
    }
    (minimum, maximum)
}

fn widest_centroid_axis(triangles: &[MeshTriangle]) -> usize {
    let extent = |axis: usize| {
        let (low, high) = triangles.iter().fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(low, high), triangle| {
                let value = component(centroid(triangle), axis);
                (low.min(value), high.max(value))
            },
        );
        high - low
    };
    (0..3)
        .max_by(|left, right| extent(*left).total_cmp(&extent(*right)))
        .unwrap_or(0)
}

fn centroid(triangle: &MeshTriangle) -> Vec3 {
    (triangle.a + triangle.b + triangle.c) / 3.0
}

fn component(vector: Vec3, axis: usize) -> f64 {
    match axis {
        0 => vector.x,
        1 => vector.y,
        _ => vector.z,
    }
}

#[cfg(test)]
mod tests {
    use super::{build, component, quantize};
    use crate::math::Vec3;
    use crate::scene::MeshTriangle;

    fn scattered_triangles(count: usize) -> Vec<MeshTriangle> {
        (0..count)
            .map(|index| {
                let angle = index as f64 * 2.399;
                let height = index as f64 / count as f64 * 1.8 - 0.9;
                let a = Vec3::new(angle.cos() * 0.9, angle.sin() * 0.9, height);
                MeshTriangle {
                    a,
                    b: a + Vec3::new(0.05, 0.0, 0.02),
                    c: a + Vec3::new(0.0, 0.05, -0.02),
                    color: Vec3::new(1.0, 1.0, 1.0),
                    ..Default::default()
                }
            })
            .collect()
    }

    #[test]
    fn leaves_cover_every_triangle_once_and_bound_it() {
        let mut triangles = scattered_triangles(300);
        let nodes = build(&mut triangles);
        let mut covered = vec![0; triangles.len()];
        for node in &nodes {
            let first = node.first_triangle as usize;
            for index in first..first + node.triangle_count as usize {
                covered[index] += 1;
                let triangle = triangles[index];
                for vertex in [triangle.a, triangle.b, triangle.c] {
                    for axis in 0..3 {
                        let value = quantize(component(vertex, axis));
                        assert!(node.minimum[axis] <= value && value <= node.maximum[axis]);
                    }
                }
            }
        }
        assert!(covered.iter().all(|count| *count == 1));
    }

    #[test]
    fn skip_links_leave_a_subtree_whose_bounds_are_nested() {
        let mut triangles = scattered_triangles(300);
        let nodes = build(&mut triangles);
        assert_eq!(nodes[0].skip as usize, nodes.len());
        for (index, node) in nodes.iter().enumerate() {
            let skip = node.skip as usize;
            assert!(skip > index && skip <= nodes.len());
            if node.triangle_count > 0 {
                assert_eq!(skip, index + 1);
            }
            for child in &nodes[index + 1..skip] {
                assert!(child.skip as usize <= skip);
                for axis in 0..3 {
                    assert!(node.minimum[axis] <= child.minimum[axis]);
                    assert!(node.maximum[axis] >= child.maximum[axis]);
                }
            }
        }
    }

    #[test]
    fn identical_centroids_still_terminate() {
        let mut triangles = vec![scattered_triangles(1)[0]; 50];
        let nodes = build(&mut triangles);
        assert_eq!(
            nodes
                .iter()
                .map(|node| node.triangle_count as usize)
                .sum::<usize>(),
            50
        );
    }
}
