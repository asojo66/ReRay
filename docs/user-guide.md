# ReRay user guide

- [The two states: menu and flight](#the-two-states-menu-and-flight)
- [Controls](#controls)
- [Time](#time)
- [Scene: adding and editing objects](#scene-adding-and-editing-objects)
- [Physics](#physics)
- [Light](#light)
- [View](#view)
- [Render](#render)
- [Opening and saving](#opening-and-saving)
- [If something looks wrong](#if-something-looks-wrong)

## The two states: menu and flight

ReRay starts with the **menu open**: a panel on the left, the timeline at the bottom, and the scene in the space that is left. The mouse is free. Hold the right button over the scene to look around.

Press `Esc`, `M`, or the **Fly** button to **fly**: the menu disappears and the mouse turns the camera. A small display shows the physics mode, the time, and your top speed. Press `Esc` or `M` to come back.

To quit, use **File > Quit** or close the window. If you changed any object or the camera path, the program asks before discarding the changes.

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
| `C` | Follow the camera path of the scene, or leave it |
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

The materials of the `.mtl` file are used. Without the [Render](#render) options, only their diffuse color (`Kd`) is visible. With them, ReRay also reads:

| | From the file |
| --- | --- |
| Textures | `map_Kd`, `map_Pr`, `map_Pm`, `norm`, `map_Bump` |
| Roughness | `Pr`, or an estimate from the shininess `Ns` |
| Metallic | `Pm`, or `illum 3` for old files with reflections |
| Own light | `Ke` |

There is no fixed limit of triangles, only of memory: 64 MiB for all the meshes of a scene.

### Materials

These properties are at the end of the editor of each object. They only matter with the options of the [Render](#render) tab, and ReRay says which one is missing.

| Property | Meaning |
| --- | --- |
| Metallic | 0 for paint, plastic, or stone. 1 for metal, which reflects with its own color. |
| Roughness | 0 is a mirror, 1 is chalk. |
| Own light | Light the object emits. 1 is as bright as white paper in the sun, and a lamp that lights a room needs 5 or more. |
| Texture | One of the nine included, or an image: `.png`, `.jpg`, `.bmp`, or `.tga`. You can also drop the image on the window with the object selected. |
| Relief | A normal map, or an image in gray where white is higher. |
| Texture size | Side of the image in scene units, starting at the lower left corner of each face. For spheres and meshes, 1 wraps the object once and smaller values repeat the image. |

The included textures bring their own roughness, metallic, and relief, and the values above multiply them. The color of the object tints the texture: leave it white to see the image as it is. In meshes, each value comes from the file unless you check its box.

Images are resized to squares of up to 1024 pixels. If they do not fit together in the memory reserved for them, the largest ones lose detail.

## Physics

- **Mode** selects how motion and light work. See [How the physics works](physics.md#the-four-modes).
- **Light speed c** is in units per second. It starts at 5, slow enough to notice relativity at the scale of a room. Changing it keeps the speeds of the objects in units per second, so their fractions of `c` change.
- **Ray speed** is the speed of light in the *Galilean, finite* mode only, so that it can be studied separately.
- **Camera velocity** (`V`) shows the scene from your own moving frame, with aberration and Doppler shift. Without it, moving only changes your position. It limits you to 0.99 c, and has no effect in the *Galilean, instantaneous* mode.
- **Compensate light delay** (`T`) shows each object where it is now, not where its light left it. It is not physical, but it is handy to compare shapes between modes.

## Light

- **Doppler shift** (`B`): *Color* shifts the color and keeps the brightness comparable. *Color + beaming* also applies the real change in brightness, which is enormous: lower the **camera exposure** if approaching objects burn out.
- **Sun temperature**: 6500 K looks white. A colder sun is orange and a hotter one is blue.
- **Azimuth and elevation**: where the sun is. An object that moves towards the sun receives bluer light. The direction only changes the shading with the lighting options of the [Render](#render) tab.
- **Ambient light**: soft light from every side, for the places that the sun does not reach.

The sun settings work with the Doppler shift on, or with *PBR materials*, *Shadows*, or *Global illumination*. The ambient light needs one of these three.

## View

- **Field of view** is the full horizontal angle.
- **Back to start** returns to the camera stored in the scene, and **Set as start** replaces it with the current one.

### Camera path

![The View tab with the path of the gallery example](images/camera-path.jpg)

The camera can move by itself along points that you choose:

1. Go where you want the camera to be, and choose a time in the bar below.
2. Press **Add point**. If there was already a point at that time, it is replaced.
3. Repeat it for each place, and press `Space` to see the result.

The camera goes smoothly through all the points, at constant velocity if there are only two. To make it wait somewhere, add the same place at two times. Before the first point and after the last one it stands still.

- **Follow the path** (`C`) gives the control to the path. Moving yourself takes it back: with the keys, or by looking around while the menu is open. In flight, the mouse alone does not.
- **Look at** keeps a point in the center of the image, whatever the direction at each point of the path is. With **Camera velocity** on, this takes aberration into account.
- **Play when the scene is opened** is meant for scenes to show to others.

With **Camera velocity** on, you see what a traveler on that path would see: the velocity comes from the distance between the points and the time of the *scene* between them, whatever the playback speed is. The tab shows the top speed. In the Lorentz modes, the image never goes beyond 0.99 c, so move the points apart in time if it turns yellow.

### Background

A field of stars, or a solid color. With the Doppler shift and **Camera velocity** on, both change color as you move.

## Render

![The Render tab with every option on](images/render-tab.jpg)

Everything here is **off when the program starts**, and it is not saved in the scenes: a scene made on a fast computer never slows down another one. Turn on what yours can handle, in any combination.

| Option | What it adds | Cost |
| --- | --- | --- |
| Textures | Images on the surfaces | Low |
| PBR materials | Metals, highlights, relief, objects with their own light, and light from the sun | Low |
| Shadows | Shadows of the sun | Medium |
| Reflections | Other objects reflected on the surfaces | High |
| Global illumination | Light that bounces between objects, and lamps that light the scene | High |

As a reference, an RTX 3060 Ti draws the car race at 1280 x 720 in about 1 ms with everything off or only the first three, 4 ms with reflections, 5 ms with global illumination, and 8 ms with everything on.

The first time you use a combination, the graphics card needs a few seconds to prepare it and the window stops responding. If the card does not support it, ReRay says so and shows the basic image.

- **Resolution** is relative to the window. Without options, it starts at 200 % and the image is averaged down to smooth the edges. With them it starts at 100 %, because the edges get smooth by themselves. Lower it first if the program is slow.
- **Light bounces**: how many surfaces light can visit before the one you see. More of them brighten closed rooms, and allow mirrors inside mirrors.
- **Samples**: light paths for each pixel in each frame. More of them mean less noise while you move, and fewer frames per second.
- **Reduce noise**: see below.

Reflections and global illumination follow a few random paths of light per pixel, so the image is **grainy while something moves**. When everything is still, each frame adds more paths and the bar shows the progress. Pause with `Space` to get a clean image.

### Reduce noise

![The gallery example while the camera walks, without and with Reduce noise](images/reduce-noise.jpg)

This filter gives a clean image **also while things move**, with reflections or global illumination on. It reuses the light of the previous frames, and averages each pixel with the ones around it on the same surface. Textures, edges, and direct light are left out of it, so they stay sharp.

It makes each frame two to four times slower: with everything on, the gallery example goes at about 40 frames per second at 1280 x 720 on an RTX 3060 Ti.

The result is approximate. The light takes a few frames to react when a lamp moves fast, and soft shadows and blurred reflections can look smoother than they are. On a still image these differences disappear as the frames add up. Turn it off for the most exact image.

## Opening and saving

**File > Save** stores the objects, camera, time, physics, light, and background in a `.toml` file. You can edit it with any text editor: see the [scene file format](scene-format.md).

Open a scene with **File > Open**, by dropping it on the window, or by passing its path when starting the program.

Meshes are not copied into the scene, which only stores where they are. Keep the `.obj` in the same folder as the scene, or below it, and you can move them together.

The examples are part of the program. Saving a changed example asks for a new file.

## If something looks wrong

| What you see | Why |
| --- | --- |
| Nothing moves | Most scenes start paused. Press `Space`. |
| The camera moves alone, or does not obey the mouse | It is following the path of the scene. Press `C` or move with the keys. |
| An object is missing | It is as fast as light or faster and a Lorentz mode is selected, or it has not reached your view yet. Move the timeline. |
| Everything turned black or white | Beaming is on. Change the exposure, or use *Color* alone. |
| Receding objects are almost black | It is correct: their light has moved to the infrared, and what you see left them as ultraviolet, which paint absorbs. |
| A metal is almost black | It reflects the black sky. Turn on *Reflections* and put something around it, or raise the ambient light. |
| The image is grainy | Turn on **Reduce noise**, raise **Samples**, or stop moving and pause. Small, bright lamps are the hardest case. |
| A texture or an own light does not show | Turn on *Textures* or *PBR materials* in the Render tab. |
| An imported mesh is lying down | Change its X rotation by 90°. |
