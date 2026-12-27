# ReRay user guide

- [The two states: menu and flight](#the-two-states-menu-and-flight)
- [Controls](#controls)
- [Time](#time)
- [Scene: adding and editing objects](#scene-adding-and-editing-objects)
- [Physics](#physics)
- [Light](#light)
- [View](#view)
- [Opening and saving](#opening-and-saving)
- [If something looks wrong](#if-something-looks-wrong)

## The two states: menu and flight

ReRay starts with the **menu open**: a panel on the left, the timeline at the bottom, and the scene in the space that is left. The mouse is free. Hold the right button over the scene to look around.

Press `Esc`, `M`, or the **Fly** button to **fly**: the menu disappears and the mouse turns the camera. A small display shows the physics mode, the time, and your top speed. Press `Esc` or `M` to come back.

To quit, use **File > Quit** or close the window. If you changed any object, the program asks before discarding the changes.

## Controls

| Key | Action |
| --- | --- |
| `Esc` / `M` | Open or close the menu |
| `W` `A` `S` `D` | Move |
| `Shift` / `Ctrl` | Move up / down |
| Mouse | Look around (hold the right button while the menu is open) |
| Arrows | Look around |
| Wheel | Change your top speed, with the pointer over the scene. With Camera velocity on, the steps get finer near `c` |
| `Space` | Play or pause |
| `,` / `.` | Step time backwards / forwards while held |
| `F` | Double the playback speed while held |
| `1` – `4` | Physics mode |
| `B` | Doppler shift: off, color, color + beaming |
| `V` | Include the camera's own velocity |
| `T` | Compensate light delay |
| `Ctrl+O` / `Ctrl+S` | Open / save, with the menu open |
| `F1` / `H` | Show this list |

## Time

The timeline at the bottom has, from left to right: play, back to the start, start time, slider, end time, current time, and playback speed. Drag any number sideways to change it, or click it to type. Playback starts again when it reaches the end.

With finite light speed you see objects *late*. Something that crosses a line at `t = 0`, 10 units away, is seen crossing it at `t = 2` when `c` is 5 units per second.

## Scene: adding and editing objects

**+ Add** places a sphere, cube, rectangle, plane, car, or mesh in front of the camera. A scene holds up to 32 objects. Click one in the list to edit it, and click it again to close its editor.

| Property | Meaning |
| --- | --- |
| Position | Where the center is at `t = 0`, measured in the world. It is the same in every physics mode. |
| Size, radius, scale | Dimensions of the object **at rest**. The Lorentz modes contract it around its center. The scale of a mesh is half of its longest side. |
| Velocity / c | Velocity as a fraction of the speed of light, up to 3 per axis. The line below shows the total speed and the Lorentz factor. |
| Rotation | Turn around X first, then around Z. |
| Color | For meshes, it multiplies the colors of the materials. |
| Normal, pivot | For planes and rectangles: the direction they face, and the point their rotation turns around. |

Nothing with mass can reach the speed of light, so the Lorentz modes hide objects at `c` or faster and say how many are hidden. The Galilean modes show them.

### Meshes

Drop a `.obj` file on the window, or use **+ Add > Mesh from .obj file**. The mesh is centered, resized, and turned upright, assuming that `+Y` points up in the file as in most of them. If yours uses `+Z`, set the X rotation to 0.

The diffuse color (`Kd`) of each material in the `.mtl` file is used. Textures and other material properties are ignored. There is no fixed limit of triangles, only of memory: 64 MiB for all the meshes of a scene.

## Physics

- **Mode** selects how motion and light work. See [How the physics works](physics.md#the-four-modes).
- **Light speed c** is in units per second. It starts at 5, slow enough to notice relativity at the scale of a room. Changing it keeps the speeds of the objects in units per second, so their fractions of `c` change.
- **Ray speed** is the speed of light in the *Galilean, finite* mode only, so that it can be studied separately.
- **Camera velocity** (`V`) shows the scene from your own moving frame, with aberration and Doppler shift. Without it, moving only changes your position. It limits you to 0.99 c, and has no effect in the *Galilean, instantaneous* mode.
- **Compensate light delay** (`T`) shows each object where it is now, not where its light left it. It is not physical, but it is handy to compare shapes between modes.

## Light

- **Doppler shift** (`B`): *Color* shifts the color and keeps the brightness comparable. *Color + beaming* also applies the real change in brightness, which is enormous: lower the **camera exposure** if approaching objects burn out.
- **Sun temperature**: 6500 K looks white. A colder sun is orange and a hotter one is blue.
- **Azimuth and elevation**: where the sun is. An object that moves towards the sun receives bluer light. The direction does not change the shading, and there are no shadows.

The sun settings only work with the Doppler shift on.

## View

- **Field of view** is the full horizontal angle.
- **Back to start** returns to the camera stored in the scene, and **Set as start** replaces it with the current one.
- **Background** is a field of stars, or a solid color. With the Doppler shift and **Camera velocity** on, both change color as you move.
- **Image quality** is the resolution compared to the window. Above 100 % the image is averaged down, which smooths the edges. Lower it if the program is slow.

## Opening and saving

**File > Save** stores the objects, camera, time, physics, light, and background in a `.toml` file. You can edit it with any text editor: see the [scene file format](scene-format.md).

Open a scene with **File > Open**, by dropping it on the window, or by passing its path when starting the program.

Meshes are not copied into the scene, which only stores where they are. Keep the `.obj` in the same folder as the scene, or below it, and you can move them together.

The examples are part of the program. Saving a changed example asks for a new file.

## If something looks wrong

| What you see | Why |
| --- | --- |
| Nothing moves | The program starts paused. Press `Space`. |
| An object is missing | It is as fast as light or faster and a Lorentz mode is selected, or it has not reached your view yet. Move the timeline. |
| Everything turned black or white | Beaming is on. Change the exposure, or use *Color* alone. |
| Receding objects are almost black | It is correct: their light has moved to the infrared, and what you see left them as ultraviolet, which paint absorbs. |
| An imported mesh is lying down | Change its X rotation by 90°. |
