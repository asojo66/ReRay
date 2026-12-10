# Relativistic Raytracer

Ray tracer ported to Rust. Macroquad displays the rendered image in a live window while Rayon distributes pixel rows across CPU threads. The scene keeps the relativistic ray transforms, moving objects, rotations, checker patterns, and the original camera setup.

## Run

Install the stable Rust toolchain, then run:

```powershell
cargo run --release
```

The release profile is recommended because every frame traces the scene on the CPU. No C++ compiler, CMake, or ffmpeg is needed.

## Controls

- The app starts paused with the editor hidden. `M` opens or closes the in-window scene editor.
- With the editor closed: `Space` resumes/pauses, `,` / `.` step time, `W` / `S` move forward/back, `A` / `D` strafe, `Shift` / `Ctrl` move vertically, and arrows rotate the camera.
- Hold `F` to double simulation speed, including while stepping time with `,` / `.`.
- With the editor closed, `1`–`4` select Galilean instantaneous, Galilean finite-speed, Lorentz instantaneous, and Lorentz finite-speed modes, respectively.
- Close the window: exit.

The window is resizable and the render resolution follows its dimensions. The editor is organized into **Display**, **Physics**, and **Objects** tabs; drag the handle on its right edge to resize it. The FPS counter is in the upper-right corner, and a world-axis orientation gizmo in the lower-right follows the camera. The render-scale slider controls internal resolution from 25% to 200% of the window size (default 50%), with a pixel-count cap to avoid excessive allocations. The Physics tab lets you enter any finite initial and final times (defaults `-1` and `3`), as long as final time is greater than initial time. In the Objects tab, expand an object row to edit its properties. The initial scene shows two cubes moving at `0.95c` and a stationary plane. Camera movement changes only its position; at each frame the camera is treated as instantaneously at rest relative to space.

The editor can add, select, remove, and edit spheres, planes, rectangles, and cubes, including their geometry, velocity, rotation, and color. It also exposes the invariant light speed `c` and Galilean ray speed. In Lorentz finite-speed mode the ray speed is tied to `c`; in Galilean finite-speed mode it is independently configurable; instantaneous modes ignore the ray-speed setting.

The four physics modes share the same scene and intersection code:

- **Galilean instantaneous** (default): Galilean transformations, with objects evaluated at the ray's emission time.
- **Galilean finite-speed**: Galilean position and velocity transformations; the ray has a configurable finite speed in the observer frame, so its speed relative to moving objects changes.
- **Lorentz instantaneous**: Lorentz transformations, with rays propagating instantaneously in the observer frame.
- **Lorentz finite-speed**: the existing relativistic transformations, with finite ray speed `C`.

## Examples

Two cubes and a sphere moving at 0.95c as seen by two different cameras. Relativistic effects such as Terrell rotation are present.

![](examples/cam1.gif) ![](examples/cam2.gif)

A perpendicular plane coming at 0.9c before and after crossing the camera view.

![](examples/planebefore.jpeg) ![](examples/planeafter.jpeg)

