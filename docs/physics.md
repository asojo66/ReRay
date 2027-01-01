# How the physics of ReRay works

- [The idea](#the-idea)
- [The four modes](#the-four-modes)
- [Position and contraction](#position-and-contraction)
- [The moving camera](#the-moving-camera)
- [Doppler shift](#doppler-shift)
- [Color](#color)
- [The sun](#the-sun)
- [The sky](#the-sky)
- [Light between objects](#light-between-objects)
- [What is simplified](#what-is-simplified)

## The idea

A photograph collects the light that reaches the camera at one instant. To find what a pixel shows, ReRay follows its light backwards: a point that moves away from the camera through space and also *back in time*, at the speed of light.

An ordinary ray tracer would need to know where each object was at every moment along that path. Here it is the other way around: the ray, with its four coordinates `(t, x, y, z)`, is transformed into the frame where the object is at rest. There, the object is an ordinary still sphere or cube, and the intersection is an ordinary one.

The transformation contains all the physics. Contraction, delay, apparent rotation, and Doppler shift are consequences of it.

## The four modes

They combine two choices: how to change frame, and whether light takes time to arrive.

| | Instantaneous light | Finite light speed |
| --- | --- | --- |
| **Galilean** | **1.** Everyday intuition. Moving objects keep their shape. | **2.** Classical motion with light delay. Objects can be faster than light. |
| **Lorentz** | **3.** Where everything *is* at one instant of the world's time. Shows contraction. | **4.** What a camera *sees*. The real world. |

![The four modes](images/modes.jpg)

*Dice and a ball at 0.9 c, moving to the right. The finite modes are shown later than the others, to give the light time to arrive.*

- **From 1 to 3** the objects contract along their motion by `1/γ`, with `γ = 1/√(1 − v²/c²)`.
- **From 1 to 2** they stretch and shear, because light from different parts left at different times.
- **In 4** both effects combine. The delay hides the contraction: a distant object looks turned, and a sphere always has a round outline. James Terrell and Roger Penrose described it in 1959.

In mode 2, an object faster than light can be seen in two places at once. Its light from different moments arrives together, and one of the images plays backwards.

## Position and contraction

An object is centered at its **Position** at `t = 0` *of the world*, in every mode. The Lorentz modes contract it around that center. Sizes and rotations are those of the object at rest.

This choice matters because simultaneity is relative. If two objects with different velocities were placed at `t = 0` of their own clocks, they would not be where the scene says at any single moment of the world.

A plane has no center, so it keeps the point nearest to its pivot.

## The moving camera

With **Camera velocity** on, rays leave in the frame of the camera and are transformed to the world first. The result is aberration: the view ahead shrinks and gathers in the direction of motion, and things that were behind you come into view.

![A street at rest, seen from a camera at three speeds](images/camera-speed.jpg)

The velocities of the camera and the objects are combined as each theory says: added in the Galilean modes, and through a Lorentz transformation in the others.

## Doppler shift

The transformed ray already says how much time passes for the object while one second passes for the camera. The inverse of that ratio is the Doppler factor `D`: how many times the frequency grows.

- **Lorentz, finite**: exact, for any direction. For an object straight ahead it is the usual `√((1+β)/(1−β))` when it approaches. It includes the transverse shift, which comes only from time dilation.
- **Galilean, finite**: the classical `D = 1/|1 + v_r/c_ray|`, where `v_r` is the speed at which the object moves away.
- **Instantaneous**: there is no shift.

## Color

The color of a surface on a screen is three numbers, but the Doppler shift needs a complete spectrum: when a surface approaches, its infrared becomes visible. No RGB color says what happens there, so the program assumes it:

- **Visible range**: the smoothest reflectance that gives the RGB color, following the idea of Mallett and Yuksel (2019).
- **Ultraviolet**: absorbed below about 370 nm, as most paints do.
- **Infrared**: reflected like the brightest of the three channels, and falling to 10 % between 1.8 and 3 µm.

The shifted spectrum is converted to color with the CIE 1931 observer. Some consequences may surprise you:

- White paper does not turn red when it recedes. It turns yellow and orange, and then almost black, because what you see left it as ultraviolet.
- A red object that approaches turns pale and then bluish, because red paint also reflects infrared.
- Fast objects lose their own color. All of them end up dark when receding, and bluish when approaching.

With **beaming**, brightness follows from the invariance of `I/f³`. A blackbody at temperature `T` looks exactly like another one at `D·T`, so an approaching object is not only bluer but also much brighter.

All of this depends only on `D` and the temperature of the light, so it is computed once into a table. The shader reads it a few times per pixel.

## The sun

Unless they have light of their own, objects reflect a sun that is **at rest in the world**, very far away. It emits as a blackbody at the temperature you choose. The light is therefore shifted twice:

1. From the sun to the surface, by `D_sun = γ(1 + v_s/c)`, where `v_s` is the speed of the object towards the sun. In the Galilean mode it is `|1 + v_s/c_ray|`.
2. From the surface to the camera, by `D`.

The camera sees light at `D_sun · D · T`, reflected at the wavelength that the surface received.

![The same seven spheres under suns of 3000, 6500 and 12000 K](images/sun-temperature.jpg)

*White spheres from receding at 0.6 c, on the left, to approaching at 0.6 c, on the right.*

**Why 6500 K looks white.** It is close to daylight, and it is the white of sRGB screens. The camera has a fixed white balance at that temperature, so any other sun tints the scene, even when nothing moves. The brightness of a still white surface does not depend on the temperature.

## The sky

The sky is at rest in the world, so it shifts when *you* move with **Camera velocity** on: bluer and denser ahead, redder and sparser behind.

- **Stars** are blackbodies between 3200 and 12000 K, so the shift only changes their apparent temperature.
- **A solid background** is shifted like a painted surface in white light. The sun slider does not tint it, so at rest it is always the color you chose.

## Light between objects

The options of the **Render** tab follow the light further back: from the surface you see to the sun, or to the other objects that light it. Each of these paths starts at the place *and time* where the previous one ended, and goes through the same transformations.

![Two mirrors facing the same posts, the right one approaching at 0.5 c](images/speeding-mirror.jpg)

*Both mirrors face the same posts. The right one approaches at 0.5 c.*

- **Shadows are late.** The shadow of a moving object falls where the object blocked the light, not where it is now.
- **Moving mirrors** do not reflect light at the angle it arrives with. In Lorentz mode with finite light, the ray is taken to the frame where the mirror is at rest, reflected there, and brought back. In the Galilean mode light moves at a fixed speed for the camera, and the angle comes from matching the waves at the moving surface.
- **The Doppler shift accumulates** at every surface on the way. Paint changes color as [explained above](#color), while the gloss of plastic and white metals is neutral at any shift.
- **Moving lamps** light what is ahead of them more, and with bluer light. No extra rule is needed for this: aberration makes the lamp look larger or smaller from each place, and each path carries its shift.
- **The sun** is a distant disk, as large as the real one in the sky. A surface that moves towards it sees it smaller, hotter, and displaced. The ambient light behaves as a uniform glow at rest in the world.

Surfaces reflect with the GGX model used in most games and films, including the light that bounces between its microscopic facets.

The results were compared with exact solutions calculated separately. The image of a moving ball in a moving mirror falls within half a pixel of its place and has the expected color, in Galilean and Lorentz modes. A closed room with a lamp looks the same at rest and when it travels at 0.6 c together with the camera, as the principle of relativity demands.

## Reusing light from previous frames

**Reduce noise** needs to know where each point of the image was in the previous frame, and that depends on the physics too. ReRay follows the object back along its path until the moment when the light that the previous camera received left it. In Lorentz mode, the direction is then seen from the frame of that camera, which adds the aberration of its velocity. With instantaneous light there is no delay, but in the Lorentz mode "the same time" is the one of the camera.

This finds the points within a tenth of a pixel in the four modes, with the camera and the objects moving at up to 0.7 c.

## What is simplified

- **Reduce noise** mixes light of several frames and nearby pixels, so the indirect light of fast lamps arrives a few frames late.
- **Without the options of the Render tab**, there are no shadows or reflections, light does not bounce between objects, and the shading depends on the angle of view. The sun only decides the color and the beaming.
- **Colors are tracked as three numbers between bounces.** The spectrum is rebuilt at each surface, so a path with several strong Doppler shifts is approximate.
- **Shading in the instantaneous modes** uses the directions of the camera's frame, since instantaneous light is not possible in reality. In the Galilean mode with finite light too.
- **Nothing is transparent.** Glass is shown as an opaque, glossy surface.
- **Extremely concentrated light**, such as the sun reflected by a small mirror on a wall, is blurred or dimmed to avoid isolated bright dots.
- **No gravity or acceleration.** Every object moves in a straight line at constant speed, and there is no curved spacetime.
- **Accelerating the camera**, by hand or along a path, changes its velocity from one frame to the next. Each image is right for the velocity of that moment. The time of the scene is always the one of the world, and not the one of a clock that travels with the camera.
- **Compensate light delay** together with **Camera velocity** does not align the centers exactly while the camera moves.
- **Colors outside what a screen can show** lose saturation until they fit.

## References

- J. Terrell, "Invisibility of the Lorentz Contraction", *Physical Review* 116 (1959).
- R. Penrose, "The apparent shape of a relativistically moving sphere", *Mathematical Proceedings of the Cambridge Philosophical Society* 55 (1959).
- E. Heitz, "Sampling the GGX Distribution of Visible Normals", *Journal of Computer Graphics Techniques* 7 (2018).
- I. Mallett and C. Yuksel, "Spectral Primary Decomposition for Rendering with sRGB Reflectance", *Eurographics Symposium on Rendering* (2019).
