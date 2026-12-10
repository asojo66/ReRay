# Relativistic Raytracer

Ray tracer ported to Rust. Macroquad displays the rendered image in a live window while Rayon distributes pixel rows across CPU threads. The scene keeps the relativistic ray transforms, moving objects, rotations, checker patterns, and the original camera setup.

## Run

Install the stable Rust toolchain, then run:

```powershell
cargo run --release
```

The release profile is recommended because every frame traces the scene on the CPU. No C++ compiler, CMake, or ffmpeg is needed.

## Controls

- `Space`: pause or resume time.
- `PageDown` / `PageUp`: move backward or forward through time.
- `W` / `S`: move forward or backward.
- `A` / `D`: move left or right.
- `Shift` / `Ctrl`: move up or down.
- Arrow keys: rotate the camera view (left/right yaw, up/down pitch).
- Close the window: exit.

The animation loops from time `-1` to `3`. The window shows two cubes moving at `0.95c` and a stationary plane. Camera movement changes only its position; at each frame the camera is treated as instantaneously at rest relative to space. Its movement does not add a camera velocity or change the objects' relativistic calculations.

## Examples

Two cubes and a sphere moving at 0.95c as seen by two different cameras. Relativistic effects such as Terrell rotation are present.

![](examples/cam1.gif) ![](examples/cam2.gif)

A perpendicular plane coming at 0.9c before and after crossing the camera view.

![](examples/planebefore.jpeg) ![](examples/planeafter.jpeg)

