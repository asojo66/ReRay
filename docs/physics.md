# How the physics of ReRay works

- [The idea](#the-idea)
- [The four modes](#the-four-modes)
- [Position and contraction](#position-and-contraction)
- [The moving camera](#the-moving-camera)
- [Doppler shift](#doppler-shift)
- [Color](#color)
- [The sun](#the-sun)
- [The sky](#the-sky)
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

Objects do not shine: they reflect a sun that is **at rest in the world**, very far away. It emits as a blackbody at the temperature you choose. The light is therefore shifted twice:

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

## What is simplified

- **No shadows or reflections**, and light does not bounce between objects.
- **Shading depends on the angle of view**, not on the direction of the sun. The sun only decides the color and the beaming.
- **No gravity or acceleration.** Every object moves in a straight line at constant speed, and there is no curved spacetime.
- **Accelerating the camera** changes its velocity from one frame to the next. Each image is right for the velocity of that moment.
- **Compensate light delay** together with **Camera velocity** does not align the centers exactly while the camera moves.
- **Colors outside what a screen can show** lose saturation until they fit.

## References

- J. Terrell, "Invisibility of the Lorentz Contraction", *Physical Review* 116 (1959).
- R. Penrose, "The apparent shape of a relativistically moving sphere", *Mathematical Proceedings of the Cambridge Philosophical Society* 55 (1959).
- I. Mallett and C. Yuksel, "Spectral Primary Decomposition for Rendering with sRGB Reflectance", *Eurographics Symposium on Rendering* (2019).
