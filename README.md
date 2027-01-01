<p align="center"><img src="assests/icon/icon-256.png" width="128" alt=""></p>

<h1 align="center">ReRay</h1>

<p align="center">A real-time relativistic ray tracer: see what objects moving close to the speed of light would really look like.</p>

![The ReRay editor with the car race example: the same red car at rest and at 0.5, 0.8 and 0.95 c](docs/images/editor.jpg)

Every ray is traced through space *and* time, and transformed into the frame of each object it may hit. Length contraction, light delay, Terrell rotation, aberration, and the Doppler shift are not added as effects: they come out of the same transformation.

- **Four kinds of physics** to compare, switched with one key: Galilean or Lorentz, with instantaneous or finite light.
- **Fly through the scene** at up to 0.99 c and see it from your own moving frame.
- **Physically based color**: Doppler shift and beaming computed from full spectra, lit by a sun of any temperature.
- **Optional path tracing**: textures, PBR materials, shadows, reflections, and global illumination, all of them relativistic too. Each one is a separate switch, and a filter removes the grain while you move.
- **Camera paths**: the camera can fly by itself along points that you choose, at relativistic speeds too.
- **An editor** for spheres, cubes, rectangles, planes, and `.obj` meshes with their materials.
- **Scenes in readable files**, with [fifteen examples](#examples) built in.
- **Runs on the GPU**, meshes with thousands of triangles included.

## Get started

Install [Rust](https://rustup.rs), then run this in the project folder:

```sh
cargo run --release
```

ReRay opens with its menu on the left. Choose a scene from **Examples**, press `Space` to play, and press `Esc` to hide the menu and fly.

To open a scene directly, add its path: `cargo run --release -- scenes/car-race.toml`.

### Main controls

| Key | Action |
| --- | --- |
| `Esc` or `M` | Open or close the menu |
| `W` `A` `S` `D`, `Shift` / `Ctrl` | Move, up / down |
| Mouse | Look around |
| Wheel | Change your top speed |
| `Space`, `,` `.` | Play or pause, step through time |
| `1` `2` `3` `4` | Physics mode |
| `B` | Doppler shift |
| `V` | See the scene from your own moving frame |
| `C` | Follow the camera path of the scene, or leave it |

Press `F1` in ReRay for the full list, or read the [user guide](docs/user-guide.md).

## One scene, four physics

Three dice and a ball fly past at 0.9 c, from left to right:

![The same scene in the four physics modes](docs/images/modes.jpg)

Mode 3 shows what a grid of synchronized clocks would record: everything is contracted. Mode 4 shows what a camera would photograph. Light from the far corners left earlier, so the dice look *rotated* instead of contracted, and the outline of the ball stays round. This is the Terrell–Penrose effect.

[How the physics works](docs/physics.md) explains the modes, the color model, and what is simplified.

## Better images, if your computer can

The **Render** tab has five switches. All of them are off when the program starts, so it runs on modest computers, and each one works without the others.

![The same scene with everything off, and adding textures, PBR materials, shadows, reflections, and global illumination](docs/images/rendering.jpg)

They follow the same physics as the rest: shadows take time to arrive, a moving mirror reflects at a different angle and shifts the color, and a lamp that approaches lights the walls ahead of it more. While nothing moves, the image keeps getting cleaner.

**Reduce noise**, also in that tab, cleans the image while things move. It costs frames per second, and it looks for each point where it was *seen* in the previous frame, with its light delay and aberration.

![The gallery example while the camera walks, without and with Reduce noise](docs/images/reduce-noise.jpg)

## Examples

All of them are in the **Examples** menu, and as files in [`scenes/`](scenes).

### Relativity

| | |
| --- | --- |
| ![](docs/images/terrell-rotation.jpg) | **Terrell rotation.** Fast dice look turned, not squashed. Press `3` to see the contraction that the eye misses. |
| ![](docs/images/ladder-paradox.jpg) | **Ladder in the barn.** A 7 m ladder fits in a 4 m barn, with both ends inside at once. Press `1` to see that it never fits without relativity. |
| ![](docs/images/doppler-spheres.jpg) | **Doppler spheres.** Seven identical white balls, from receding at 0.6 c to approaching at 0.6 c. |
| ![](docs/images/car-race.jpg) | **Car race.** The same car at rest and at 0.5, 0.8, and 0.95 c. Press `B` to add color, or `V` and drive along. |
| ![](docs/images/relativistic-avenue.jpg) | **Relativistic avenue.** Drive down a street at rest. Hold `W`, raise your speed with the wheel, and watch it bend and turn blue. |
| ![](docs/images/faster-than-light.jpg) | **Faster than light.** Without relativity, a ball at 2 c outruns its own light. It appears out of nowhere and splits into two images, one playing backwards. |

### The camera moves by itself

These start playing when you open them. Move to take the controls, and press `C` to give them back.

| | |
| --- | --- |
| ![](docs/images/avenue-ride.jpg) | **Ride to 0.95 c.** The camera speeds up along a colonnade and brakes at the gate. Press `V` to take away the effects of your own velocity. |
| ![](docs/images/planet-flyby.jpg) | **Planet flyby.** Past a planet and its moon at 0.9 c. The planet is always round, small while you approach and huge while you leave. |
| ![](docs/images/particle-beams.jpg) | **Riding a particle beam.** Two beams at 0.8 c meet head-on. From one of them, the other comes at 0.976 c, and not at 1.6 c. |
| ![](docs/images/night-train.jpg) | **Night train.** A train lights a dark station at 0.7 c, and its windows go from white to red as they pass. Needs every **Render** option. |
| ![](docs/images/gallery.jpg) | **Gallery walk.** A gallery lit only by its lamps, and a golden ball that crosses it at 0.6 c. Needs every **Render** option, with *Reduce noise*. |

### Light and materials

| | |
| --- | --- |
| ![](docs/images/materials.jpg) | **Materials.** Every built-in texture, and spheres from polished to rough and from plastic to metal. Made for trying the **Render** tab. |
| ![](docs/images/speeding-mirror.jpg) | **Speeding mirror.** Two mirrors face the same posts. In the one that approaches at 0.5 c they look smaller, farther away, and bluer. Needs *Reflections*. |
| ![](docs/images/hall-of-mirrors.jpg) | **Hall of mirrors.** A ball crosses between two mirrors at 0.5 c. Each reflection is older than the previous one, so they fall behind. Needs *PBR materials*, *Reflections*, and 8 light bounces. |
| ![](docs/images/passing-lamp.jpg) | **Passing lamp.** A lamp enters a dark corridor at 0.6 c, and its light spreads over the walls behind a visible front. Needs *PBR materials* and *Global illumination*. |

Two older recordings, with two cubes and a sphere at 0.95 c seen by two cameras:

![](examples/cam1.gif) ![](examples/cam2.gif)

## Documentation

- [User guide](docs/user-guide.md): the menu, flying, editing, materials, rendering options, and files.
- [How the physics works](docs/physics.md): modes, Doppler color, the sun, reflected light, and known limits.
- [Scene file format](docs/scene-format.md): write scenes by hand or generate them.

## Platforms

Windows, Linux, and macOS, using OpenGL. Development and testing happen on Windows; the other two are built by the release workflow but are less tested. On Linux, the file dialogs need a desktop portal, which most desktops include.

## Development

```sh
cargo test
cargo clippy --all-targets
```

| File | Contents |
| --- | --- |
| `src/app.rs` | Application state, input, and frame loop |
| `src/ui.rs` | Panels, dialogs, and in-flight display |
| `src/math.rs` | Vectors, camera, rays, and frame transformations |
| `src/scene.rs` | Objects and their intersections, as a CPU reference for the shader |
| `src/gpu.rs`, `src/shaders/` | The shaders and the data sent to them |
| `src/advanced.rs` | The optional rendering features, the images that improve over time, and the noise filter |
| `src/camera_path.rs` | Cameras that move by themselves |
| `src/material.rs`, `src/textures.rs` | Materials, and loading, generating, and packing textures |
| `src/spectrum.rs` | Spectral color model |
| `src/obj.rs`, `src/bvh.rs` | Mesh import and acceleration structure |
| `src/scene_file.rs` | Scene files and built-in examples |

The intersection code exists both on the CPU, where it is tested, and in `src/shaders/common.glsl`. A change to one needs the same change in the other.

## Credits

The car is [Red Car](https://poly.pizza/m/dVLJ5CjB0h) by [J-Toastie](https://poly.pizza/u/J-Toastie), from Poly Pizza, licensed under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

## Use of AI

Parts of this project were developed with the help of AI tools.

## License

[MIT](LICENSE), except for the car model, which keeps [its own license](#credits).
