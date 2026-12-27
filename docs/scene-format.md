# ReRay scene file format

ReRay scenes are [TOML](https://toml.io) files. Only `version` is required; everything else has a default. This is a complete scene:

```toml
version = 1
title = "Fast ball"

[physics]
mode = "lorentz-finite"

[[objects]]
name = "Ball"
shape = "sphere"
position = [6.0, 0.0, 1.0]
velocity = [0.0, 0.8, 0.0]
color = [1.0, 0.4, 0.2]

[[objects]]
name = "Ground"
shape = "plane"
position = [0.0, 0.0, 0.0]
```

The files in [`scenes/`](../scenes) are good starting points.

**Units.** Lengths are in scene units, and times in seconds. Angles are in degrees. The velocities of objects are fractions of the speed of light. Colors are sRGB values from 0 to 1. `+Z` is up.

Misspelled fields, and fields that do not apply to a shape, are errors. The program says which one and does not load the scene.

## Top level

| Field | Default | |
| --- | --- | --- |
| `version` | required | Always `1` |
| `title` | empty | Name of the scene |
| `description` | empty | Text shown in the **Scene** tab |

## `[camera]`

| Field | Default | |
| --- | --- | --- |
| `position` | `[0, 0, 1]` | |
| `azimuth` | `0` | Direction of view: 0 is `+X`, 90 is `+Y` |
| `elevation` | `0` | Above the horizon, from -89 to 89 |
| `fov` | `120` | Full horizontal angle, from 20 to 170 |

## `[physics]`

| Field | Default | |
| --- | --- | --- |
| `mode` | `"galilean-instantaneous"` | Also `"galilean-finite"`, `"lorentz-instantaneous"`, `"lorentz-finite"` |
| `light_speed` | `5` | From 1 to 20 units per second |
| `ray_speed` | `5` | Speed of light in `galilean-finite`, from 0.1 to 20 |
| `camera_velocity` | `false` | See the scene from the moving camera |
| `center_delay` | `false` | Compensate light delay |

The [physics page](physics.md#the-four-modes) explains the modes.

## `[time]`

| Field | Default | |
| --- | --- | --- |
| `start`, `end` | `-1`, `3` | Ends of the timeline. `end` must be later than `start` |
| `current` | `-1` | Time shown when the scene opens. Moved inside the timeline if needed |
| `speed` | `1` | Playback speed, from 0.05 to 4 |

With finite light speed, remember the delay when choosing `current`: something at a distance `d` is seen `d / light_speed` later.

## `[light]`

| Field | Default | |
| --- | --- | --- |
| `doppler` | `"off"` | Also `"color"`, `"color-and-beaming"` |
| `exposure` | `0` | In stops, from -10 to 10. Used with beaming |
| `sun_temperature` | `6500` | In kelvin, from 1000 to 20000 |
| `sun_azimuth` | `180` | Where the sun is: 0 is `+X`, 90 is `+Y` |
| `sun_elevation` | `45` | Above the horizon |

## `[sky]`

| Field | Default | |
| --- | --- | --- |
| `background` | `"stars"` | Also `"solid"` |
| `color` | `[0.01, 0.015, 0.04]` | For the solid background |

## `[[objects]]`

One block for each object, up to 32. These fields work for every shape:

| Field | Default | |
| --- | --- | --- |
| `shape` | required | `"sphere"`, `"cube"`, `"rectangle"`, `"plane"`, or `"mesh"` |
| `position` | required | Center of the object at time 0 of the world. For a plane, any point of it |
| `name` | `"Object 1"`, ... | |
| `velocity` | `[0, 0, 0]` | Fraction of the speed of light on each axis |
| `rotation_x`, `rotation_z` | `0` | Around X first, then around Z |
| `color` | `[0.8, 0.8, 0.8]` | |

And these depend on the shape. Sizes are those of the object at rest, and must be positive.

| Shape | Field | Default | |
| --- | --- | --- | --- |
| `sphere` | `radius` | `1` | |
| `cube` | `size` | `[1, 1, 1]` | Length of each side |
| `rectangle` | `size` | `[1, 1]` | Width and height |
| `rectangle`, `plane` | `normal` | `[0, 0, 1]` | Direction it faces |
| `rectangle`, `plane` | `pivot` | same as `position` | Point the rotations turn around |
| `mesh` | `file` | required | Path of the `.obj`, relative to the scene file |
| `mesh` | `scale` | `1` | Half of the longest side |

Most `.obj` files use `+Y` as up. Write `rotation_x = 90.0` to stand them upright. The file name `"builtin:car"` is the car included in the program.

Objects at the speed of light or faster are only visible in the Galilean modes.
