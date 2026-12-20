# Relativistic Raytracer

Ray tracer ported to Rust. Macroquad renders rays in a GPU fragment shader, supporting Metal on macOS and OpenGL elsewhere. The scene keeps the relativistic ray transforms, moving objects, rotations, checker patterns, and the original camera setup.

## Run

Install the stable Rust toolchain, then run:

```powershell
cargo run --release
```

The release profile is recommended. No C++ compiler, CMake, or ffmpeg is needed.

## Controls

- The app starts paused with the editor hidden. `M` opens or closes the in-window scene editor, releasing or recapturing the mouse cursor.
- With the editor closed: the mouse looks around, `W` / `S` move forward/back, `A` / `D` strafe, `Shift` / `Ctrl` move vertically, and arrows remain an alternate camera-rotation control. `Space` resumes/pauses and `,` / `.` step time.
- In finite-speed modes, `T` toggles center-delay compensation; the same switch is in the **Physics** tab. It offsets each finite-speed ray by the camera-to-center travel time so the object's center stays aligned with instantaneous modes while the object's shape can still deform. This is a visual, non-physical adjustment.
- `V` toggles camera-velocity composition; the same switch is in the **Physics** tab. It applies to Galilean finite-speed and both Lorentz modes, including Lorentz instantaneous. Galilean mode composes velocities by vector addition, while Lorentz modes use an inverse Lorentz boost and cap camera speed at `0.99c`. Galilean instantaneous ignores this option.
- Camera movement accelerates and coasts to a stop. Scroll the mouse wheel while the editor is closed to adjust maximum movement speed in `0.05` units/s steps. With `V` off the maximum has no physical upper bound; with `V` on it is clamped to `0.99c`, using the current physical light speed set in the Physics tab. The initial maximum is `0.5c`.
- In **Display**, choose **Procedural stars** or **Solid color** for the skybox. The star field is generated from ray direction in the skybox rest frame and is used only when a ray misses every scene object. Solid color can be edited with the RGB controls; no image file is required.
- Hold `F` to double simulation speed, including while stepping time with `,` / `.`.
- With the editor closed, `1`–`4` select Galilean instantaneous, Galilean finite-speed, Lorentz instantaneous, and Lorentz finite-speed modes, respectively.
- `Esc` or close the window: exit.

The window is resizable and the render resolution follows its dimensions. The editor is organized into **Display**, **Physics**, and **Objects** tabs; drag the handle on its right edge to resize it. The FPS counter is in the upper-right corner, and a world-axis orientation gizmo in the lower-right follows the camera. The render-scale slider controls internal resolution from 25% to 200% of the window size (default 50%), with a pixel-count cap to avoid excessive allocations. The Physics tab lets you enter any finite initial and final times (defaults `-1` and `3`), as long as final time is greater than initial time. In the Objects tab, expand an object row to edit its properties. The initial scene contains two cubes moving at `0.95c`, a superluminal sphere to demonstrate its double image in Galilean finite-speed mode, and a stationary plane. The sphere is ignored with a warning in Lorentz modes because its speed exceeds `c`. Camera movement is kinematic by default; enabling `V` also transforms rays and object velocities into the moving camera frame in supported modes.

The editor can add, select, remove, and edit spheres, planes, rectangles, cubes, and imported Wavefront `.obj` meshes, including geometry, velocity, rotation, scale, and color. Use the **Import Wavefront .obj** expander in the Objects tab and enter a path. Faces are triangulated; MTL materials are not imported. Mesh data is stored in a dynamically sized GPU texture (up to 64 MiB), so there is no fixed triangle-count cap. Numeric values can be typed directly beside each slider, within that slider's range, as long as they remain finite and valid for that parameter. The GPU scene supports up to 32 objects. It also exposes the invariant light speed `c` and Galilean ray speed. In Lorentz finite-speed mode the ray speed is tied to `c`; in Galilean finite-speed mode it is independently configurable; instantaneous modes ignore the ray-speed setting.

The four physics modes share the same scene and intersection code:

- **Galilean instantaneous** (default): a snapshot with Galilean position transforms; ray speed is ignored, so there is no retardation or superluminal image duplication.
- **Galilean finite-speed**: Galilean position and velocity transformations; the ray has a configurable finite speed in the observer frame, so its speed relative to moving objects changes. If an object's speed exceeds the ray speed, the same object can appear twice, with one image temporally reversed.
- **Lorentz instantaneous**: Lorentz transformations, with rays propagating instantaneously in the observer frame.
- **Lorentz finite-speed**: the existing relativistic transformations, with finite ray speed `C`.

## Examples

Two cubes and a sphere moving at 0.95c as seen by two different cameras. Relativistic effects such as Terrell rotation are present.

![](examples/cam1.gif) ![](examples/cam2.gif)

A perpendicular plane coming at 0.9c before and after crossing the camera view.

![](examples/planebefore.jpeg) ![](examples/planeafter.jpeg)

