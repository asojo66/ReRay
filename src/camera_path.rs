//! Cameras that move by themselves: a smooth curve through points in time.

use crate::math::{PhysicsMode, Vec3};
use crate::scene_file::{to_vector, Physics, View};
use serde::{Deserialize, Serialize};

/// Fastest camera when nothing can reach the speed of light.
const MAX_SPEED_FRACTION: f64 = 0.99;

/// Where the camera is at a moment of the scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathPoint {
    pub time: f64,
    pub position: [f64; 3],
    /// Degrees from +X towards +Y.
    #[serde(default)]
    pub azimuth: f64,
    /// Degrees above the horizon.
    #[serde(default)]
    pub elevation: f64,
    /// Field of view, if it is not the one of the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov: Option<f64>,
}

/// The camera at some point of the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub forward: Vec3,
    pub fov: f64,
    /// Distance per unit of time of the scene, whatever the playback speed is.
    pub velocity: Vec3,
}

/// The camera at a moment, or `None` if the view has no path. Before the first point and after
/// the last one, it is at rest.
pub fn pose_at(view: &View, time: f64, physics: &Physics) -> Option<Pose> {
    let path = &view.path;
    let first = path.first()?;
    let axis = |axis: usize| path.iter().map(|point| point.position[axis]).collect();
    let position: [Vec<f64>; 3] = [0, 1, 2].map(axis);
    let times: Vec<f64> = path.iter().map(|point| point.time).collect();
    // At a point where the camera stops, every axis does.
    let is_still: Vec<bool> = path
        .windows(2)
        .map(|pair| pair[0].position == pair[1].position)
        .collect();
    let along = |values: &[f64]| interpolate(&times, values, &is_still, time);
    let [x, y, z] = position.map(|values| along(&values));
    let mut velocity = Vec3::new(x.1, y.1, z.1);
    if physics.camera_velocity && physics.mode.camera_velocity_applies() {
        let is_limited = matches!(
            physics.mode,
            PhysicsMode::Relativistic | PhysicsMode::RelativisticInstantaneous
        );
        let limit = MAX_SPEED_FRACTION * physics.light_speed;
        if is_limited && velocity.norm() > limit {
            velocity = velocity.normalized() * limit;
        }
    }
    let position = Vec3::new(x.0, y.0, z.0);

    // The camera turns the short way.
    let mut azimuth = first.azimuth;
    let azimuths: Vec<f64> = path
        .iter()
        .map(|point| {
            azimuth += (point.azimuth - azimuth + 180.0).rem_euclid(360.0) - 180.0;
            azimuth
        })
        .collect();
    let elevations: Vec<f64> = path.iter().map(|point| point.elevation).collect();
    let fovs: Vec<f64> = path
        .iter()
        .map(|point| point.fov.unwrap_or(view.fov))
        .collect();
    // Angles and zoom can stop on their own.
    let alone = |values: &[f64]| {
        let is_still: Vec<bool> = values.windows(2).map(|pair| pair[0] == pair[1]).collect();
        interpolate(&times, values, &is_still, time).0
    };
    let forward = match view.look_at {
        Some(target) if to_vector(target) != position => {
            apparent_direction(to_vector(target) - position, velocity, physics)
        }
        _ => direction(alone(&azimuths), alone(&elevations)),
    };
    Some(Pose {
        position,
        forward,
        fov: alone(&fovs),
        velocity,
    })
}

/// Greatest speed along the path.
pub fn top_speed(view: &View, physics: &Physics) -> f64 {
    let physics = Physics {
        camera_velocity: false,
        ..physics.clone()
    };
    view.path
        .windows(2)
        .flat_map(|pair| {
            (0..=16).map(move |step| {
                // The speed at the end of the path is the one just before it.
                let part = (step as f64 / 16.0).min(0.9999);
                pair[0].time + (pair[1].time - pair[0].time) * part
            })
        })
        .filter_map(|time| pose_at(view, time, &physics))
        .map(|pose| pose.velocity.norm())
        .fold(0.0, f64::max)
}

/// Unit vector of some angles in degrees.
pub fn direction(azimuth: f64, elevation: f64) -> Vec3 {
    let azimuth = azimuth.to_radians();
    let elevation = elevation.clamp(-89.0, 89.0).to_radians();
    Vec3::new(
        elevation.cos() * azimuth.cos(),
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
    )
}

/// Where the camera sees something at rest, which is not where it is if its own velocity counts.
fn apparent_direction(offset: Vec3, velocity: Vec3, physics: &Physics) -> Vec3 {
    let speed = velocity.norm();
    if !physics.camera_velocity || !physics.mode.camera_velocity_applies() || speed < 1.0e-9 {
        return offset.normalized();
    }
    let axis = velocity / speed;
    let towards = offset.normalized();
    let along = towards.dot(axis);
    let beta = speed / physics.light_speed;
    let gamma = 1.0 / (1.0 - beta * beta).max(1.0e-6).sqrt();
    let seen = match physics.mode {
        PhysicsMode::Instantaneous => towards,
        PhysicsMode::Galilean => towards + velocity / physics.ray_speed,
        // Distances along the motion are contracted.
        PhysicsMode::RelativisticInstantaneous => towards + axis * (along / gamma - along),
        // Aberration.
        PhysicsMode::Relativistic => towards + axis * ((gamma - 1.0) * along + gamma * beta),
    };
    seen.normalized()
}

/// Value and derivative at `time` of a cubic curve through the points. It is constant before the
/// first one, after the last one, and in the segments marked as still.
fn interpolate(times: &[f64], values: &[f64], is_still: &[bool], time: f64) -> (f64, f64) {
    let last = values.len() - 1;
    if last == 0 || time <= times[0] && (time < times[0] || is_still[0]) {
        return (values[0], 0.0);
    }
    if time >= times[last] {
        return (values[last], 0.0);
    }
    let segment = times.partition_point(|&start| start <= time).clamp(1, last) - 1;
    if is_still[segment] {
        return (values[segment], 0.0);
    }
    let length = |index: usize| times[index + 1] - times[index];
    let slope = |index: usize| (values[index + 1] - values[index]) / length(index);
    // The parabola through each point and its neighbors.
    let inner_tangent = |index: usize| {
        if is_still[index - 1] || is_still[index] {
            return 0.0;
        }
        let (before, after) = (length(index - 1), length(index));
        (slope(index - 1) * after + slope(index) * before) / (before + after)
    };
    let tangent = |index: usize| {
        if last == 1 {
            slope(0)
        } else if index == 0 {
            1.5 * slope(0) - 0.5 * inner_tangent(1)
        } else if index == last {
            1.5 * slope(last - 1) - 0.5 * inner_tangent(last - 1)
        } else {
            inner_tangent(index)
        }
    };
    let step = length(segment);
    let t = (time - times[segment]) / step;
    let (start, end) = (values[segment], values[segment + 1]);
    let (leaving, arriving) = (tangent(segment) * step, tangent(segment + 1) * step);
    // Hermite polynomial.
    let quadratic = 3.0 * (end - start) - 2.0 * leaving - arriving;
    let cubic = 2.0 * (start - end) + leaving + arriving;
    (
        start + t * (leaving + t * (quadratic + t * cubic)),
        (leaving + t * (2.0 * quadratic + t * 3.0 * cubic)) / step,
    )
}

#[cfg(test)]
mod tests {
    use super::{apparent_direction, pose_at, top_speed, PathPoint};
    use crate::math::{PhysicsMode, Vec3};
    use crate::scene_file::{Physics, View};

    fn point(time: f64, x: f64, y: f64, azimuth: f64) -> PathPoint {
        PathPoint {
            time,
            position: [x, y, 1.0],
            azimuth,
            elevation: 0.0,
            fov: None,
        }
    }

    fn view(path: Vec<PathPoint>) -> View {
        View {
            path,
            ..View::default()
        }
    }

    #[test]
    fn two_points_are_joined_at_constant_velocity() {
        let view = view(vec![point(0.0, 0.0, 0.0, 0.0), point(2.0, 4.0, 2.0, 0.0)]);
        let physics = Physics::default();
        for time in [0.0, 0.3, 1.0, 1.9] {
            let pose = pose_at(&view, time, &physics).unwrap();
            assert!((pose.position - Vec3::new(2.0 * time, time, 1.0)).norm() < 1.0e-12);
            assert!((pose.velocity - Vec3::new(2.0, 1.0, 0.0)).norm() < 1.0e-12);
        }
        let after = pose_at(&view, 5.0, &physics).unwrap();
        assert_eq!(after.position, Vec3::new(4.0, 2.0, 1.0));
        assert_eq!(after.velocity, Vec3::default());
        assert!((top_speed(&view, &physics) - 5.0_f64.sqrt()).abs() < 1.0e-9);
        assert!(pose_at(&View::default(), 0.0, &physics).is_none());
    }

    #[test]
    fn the_velocity_is_the_derivative_of_the_position_and_has_no_jumps() {
        let view = view(vec![
            point(0.0, 0.0, 0.0, 0.0),
            point(1.0, 1.0, 2.0, 0.0),
            point(1.5, 3.0, 2.0, 0.0),
            point(4.0, 3.0, -5.0, 0.0),
        ]);
        let at = |time: f64| pose_at(&view, time, &Physics::default()).unwrap();
        let step = 1.0e-5;
        for index in 1..80 {
            let time = index as f64 * 0.05;
            if time + step >= 4.0 {
                break;
            }
            let change = (at(time + step).position - at(time - step).position) / (2.0 * step);
            assert!((change - at(time).velocity).norm() < 1.0e-3, "t = {time}");
            assert!((at(time + step).velocity - at(time - step).velocity).norm() < 1.0e-2);
        }
        assert!((at(1.5).position - Vec3::new(3.0, 2.0, 1.0)).norm() < 1.0e-12);
    }

    #[test]
    fn the_camera_waits_between_equal_points() {
        let view = view(vec![
            point(0.0, 0.0, 0.0, 0.0),
            point(1.0, 0.0, 0.0, 0.0),
            point(2.0, 5.0, 0.0, 0.0),
        ]);
        let at = |time: f64| pose_at(&view, time, &Physics::default()).unwrap();
        assert_eq!(at(0.5).position, Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(at(0.5).velocity, Vec3::default());
        // It starts to move gradually and never backwards.
        assert!(at(1.001).velocity.x < 0.1);
        assert!((1..20).all(|step| at(1.0 + step as f64 * 0.05).velocity.x > 0.0));
    }

    #[test]
    fn the_camera_turns_the_short_way() {
        let view = view(vec![
            point(0.0, 0.0, 0.0, 170.0),
            point(1.0, 1.0, 0.0, -170.0),
        ]);
        let middle = pose_at(&view, 0.5, &Physics::default()).unwrap();
        assert!((middle.forward - Vec3::new(-1.0, 0.0, 0.0)).norm() < 1.0e-9);
    }

    #[test]
    fn the_target_is_followed_where_it_is_seen() {
        let physics = |mode, camera_velocity| Physics {
            mode,
            light_speed: 2.0,
            ray_speed: 2.0,
            camera_velocity,
            ..Physics::default()
        };
        let (offset, velocity) = (Vec3::new(0.0, 3.0, 0.0), Vec3::new(1.2, 0.0, 0.0));
        let seen = |mode| apparent_direction(offset, velocity, &physics(mode, true));
        // At 0.6 c, something on one side is seen ahead at an angle with cosine 0.6.
        let aberrated = seen(PhysicsMode::Relativistic);
        assert!((aberrated - Vec3::new(0.6, 0.8, 0.0)).norm() < 1.0e-12);
        let galilean = seen(PhysicsMode::Galilean);
        assert!((galilean.x / galilean.y - 0.6).abs() < 1.0e-12);
        let still =
            apparent_direction(offset, velocity, &physics(PhysicsMode::Relativistic, false));
        assert_eq!(still, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn the_camera_cannot_reach_the_speed_of_light() {
        let view = view(vec![point(0.0, 0.0, 0.0, 0.0), point(1.0, 50.0, 0.0, 0.0)]);
        let speed = |mode| {
            let physics = Physics {
                mode,
                camera_velocity: true,
                ..Physics::default()
            };
            pose_at(&view, 0.5, &physics).unwrap().velocity.norm() / physics.light_speed
        };
        assert!((speed(PhysicsMode::Relativistic) - 0.99).abs() < 1.0e-12);
        assert!(speed(PhysicsMode::Galilean) > 1.0);
    }
}
