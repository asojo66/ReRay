// Halves the time that NVIDIA drivers need to compile this. The others ignore it.
#pragma optionNV(unroll none)

// Optional rendering features. Each of these is defined as 0 or 1 before this file, so a variant
// of the shader only contains what it uses:
//   TEXTURES              images on the surfaces
//   PBR                   metals, highlights, relief and lights
//   SHADOWS               shadows of the sun
//   REFLECTIONS           other objects reflected on the surfaces
//   GLOBAL_ILLUMINATION   light that bounces between objects
//   DENOISE               separates the light that is noisy, to clean it in `denoise.glsl`

// Surfaces are lit from the sun, instead of by the angle they are seen at.
#define SUNLIT (PBR || SHADOWS || GLOBAL_ILLUMINATION)
#define SPECULAR (PBR || REFLECTIONS)
#define LAMPS (PBR && GLOBAL_ILLUMINATION)
#define MAX_BOUNCES 8
#define MAX_SAMPLES 16

// First material, size of the texture, first attribute of a mesh, and range of its UV.
uniform vec4 u_g[32];
// Sizes of the atlas and of the table of materials.
uniform vec4 u_atlas_info;
// Samples already accumulated, samples per frame, bounces, and ambient light.
uniform vec4 u_quality;
// For each of the 4 main lamps: center at t = 0 and radius, and velocity and probability.
uniform vec4 u_lamps[8];
// What the camera was in the previous frame: position and time, velocity, and rays.
uniform vec4 u_past_camera;
uniform vec4 u_past_velocity;
uniform vec4 u_past_plane;
uniform vec4 u_past_step_x;
uniform vec4 u_past_step_y;
// Shift in time of each object in the previous frame.
uniform vec4 u_past_delays[8];
// Number of the frame, and most frames that can be reused when something moves.
uniform vec4 u_denoise;
uniform sampler2D u_materials;
uniform sampler2D u_atlas;
// Average of the previous frames.
uniform sampler2D u_previous;
#if DENOISE
uniform sampler2D u_previous_diffuse;
uniform sampler2D u_previous_mirror;
uniform sampler2D u_previous_guide;
uniform sampler2D u_previous_diffuse_tint;
uniform sampler2D u_previous_mirror_tint;
#endif

const float MAX_INDIRECT = 20.0;
const float SUN_RADIUS = 0.0047;

// ---------------------------------------------------------------- random numbers

vec2 random_pixel;
float random_sample;
float random_step;

vec3 mixed(vec3 value) {
    value = fract(value * vec3(0.1031, 0.1030, 0.0973));
    value += dot(value, value.yxz + 33.33);
    return fract((value.xxy + value.yxx) * value.zyx);
}

// Based on the hash functions of D. Hoskins. A single pass leaves diagonal lines between pixels.
vec3 hash33(vec3 value) {
    return mixed(mixed(value) * 1543.0 + value.zxy);
}

// The first surface uses a sequence that fills the space evenly, which converges faster. Later
// bounces depend on too many numbers for that and use independent ones.
void random_numbers(out vec3 first, out vec2 second) {
    random_step += 1.0;
    if (random_step < 1.5) {
        vec3 offset = hash33(vec3(random_pixel, 1.0));
        vec3 other = hash33(vec3(random_pixel, 2.0));
        first = fract(offset + random_sample * vec3(0.8812714616, 0.7766393890, 0.6844301295));
        second = fract(other.xy + random_sample * vec2(0.6031687406, 0.5315553977));
    } else {
        float seed = random_sample * 16.0 + random_step;
        first = hash33(vec3(random_pixel, seed * 2.0 + 101.0));
        second = hash33(vec3(random_pixel + 0.5, seed * 2.0 + 102.0)).xy;
    }
}

// ---------------------------------------------------------------- materials

struct Object {
    vec4 a;
    vec4 b;
    vec4 c;
    vec4 d;
    vec4 e;
    vec4 f;
    vec4 g;
};

Object object_at(float index) {
    Object object;
    for (int i = 0; i < 32; i++) {
        if (float(i) == index) {
            object.a = u_a[i];
            object.b = u_b[i];
            object.c = u_c[i];
            object.d = u_d[i];
            object.e = u_e[i];
            object.f = u_f[i];
            object.g = u_g[i];
            break;
        }
    }
    return object;
}

struct Surface {
    // Everything is in the rotated frame of the object.
    vec3 position;
    // Facing the viewer: the real normal, and the one with smoothing and relief.
    vec3 normal;
    vec3 bumped;
    // Linear color.
    vec3 color;
    float metallic;
    float roughness;
    float emission;
};

vec4 material_texel(float material, float part) {
    float index = material * 4.0 + part;
    float row = floor(index / u_atlas_info.z);
    vec2 uv = vec2(index - row * u_atlas_info.z + 0.5, row + 0.5) / u_atlas_info.zw;
    return floor(texture2D(u_materials, uv) * 255.0 + 0.5);
}

vec4 atlas_level(vec2 corner, float size, float level, vec2 uv) {
    float scale = exp2(-level);
    vec2 start = level < 0.5 ? corner
        : corner + vec2(size + 2.0, size * (1.0 - 2.0 * scale) + 2.0 * (level - 1.0));
    return texture2D(u_atlas, (start + uv * size * scale) / u_atlas_info.xy);
}

// Samples an image that repeats. `footprint` is the size of a pixel in UV units.
vec4 sample_atlas(vec4 corner_bytes, float log_size, vec2 uv, float footprint) {
    vec2 corner = corner_bytes.rb * 256.0 + corner_bytes.ga;
    float size = exp2(log_size);
    float level = clamp(log2(max(footprint * size, 1.0e-6)), 0.0, log_size);
    float lower = floor(level);
    vec2 wrapped = fract(uv);
    return mix(atlas_level(corner, size, lower, wrapped),
               atlas_level(corner, size, min(lower + 1.0, log_size), wrapped), level - lower);
}

vec3 mesh_direction(vec2 bytes) {
    // Octahedral map.
    vec2 flat_part = bytes / 127.0 - 1.0;
    vec3 direction = vec3(flat_part, 1.0 - abs(flat_part.x) - abs(flat_part.y));
    if (direction.z < 0.0) {
        direction.xy = (1.0 - abs(direction.yx)) * vec2(direction.x >= 0.0 ? 1.0 : -1.0,
                                                        direction.y >= 0.0 ? 1.0 : -1.0);
    }
    return normalize(direction);
}

vec2 mesh_uv(float texel, float range) {
    vec4 bytes = mesh_bytes(texel);
    return (bytes.rb * 256.0 + bytes.ga) / 65535.0 * range;
}

// `pixel` is the size of a pixel at the surface, in the units of the object.
Surface surface_at(Object object, Hit hit, RayData ray, float parameter, float pixel) {
    Surface surface;
    vec3 position = ray.origin + ray.displacement * parameter;
    vec3 color = object.e.xyz;
    vec3 normal;
    // Directions in which the coordinates of the texture grow. V goes up, unlike rows of images.
    vec3 tangent;
    vec3 upward;
    vec2 uv;
    float uv_per_unit;
    float checker = 1.0;
    float texture_size = max(object.g.y, 1.0e-4);
    float material = object.g.x;
    bool is_smooth = false;
    vec3 smooth_normal;
    float kind = object.f.y;

    if (kind < 1.5) {
        normal = normalize(position - object.a.xyz);
        float theta = acos(clamp(normal.z, -1.0, 1.0));
        float phi = atan(normal.y, normal.x);
        checker = sin(6.0 * theta) * cos(6.0 * phi) > 0.0 ? 1.0 : 0.6;
        // A texture of the whole size wraps the sphere once. Smaller ones repeat undistorted.
        float rows = max(1.0, floor(1.0 / texture_size + 0.5));
        float columns = texture_size > 0.99 ? 1.0 : floor(2.0 / texture_size + 0.5);
        uv = vec2((phi / (2.0 * PI) + 0.5) * columns, (1.0 - theta / PI) * rows);
        uv_per_unit = rows / (PI * object.a.w);
        float horizontal = max(length(normal.xy), 1.0e-5);
        tangent = vec3(-normal.y, normal.x, 0.0) / horizontal;
        upward = cross(normal, tangent);
    } else if (kind < 4.5) {
        vec3 center = vec3(0.0);
        float width = 4.0;
        // Width and height of the face, and direction it is meant to be seen from.
        vec2 face = vec2(0.0);
        vec3 outward;
        if (kind < 2.5) {
            normal = normalize(object.a.xyz);
            outward = normal;
        } else if (kind < 3.5) {
            normal = normalize(object.b.xyz);
            center = object.a.xyz;
            width = object.a.w;
            face = vec2(object.a.w, object.b.w);
            outward = normal;
        } else {
            vec3 relative = (position - object.a.xyz) / object.b.xyz;
            vec3 size = abs(relative);
            normal = size.x >= size.y && size.x >= size.z ? vec3(1.0, 0.0, 0.0)
                : (size.y >= size.z ? vec3(0.0, 1.0, 0.0) : vec3(0.0, 0.0, 1.0));
            outward = normal * sign(dot(relative, normal));
            center = object.a.xyz + outward * 0.5 * dot(object.b.xyz, normal);
            width = normal.x > 0.5 ? object.b.y : object.b.x;
            face = vec2(width, normal.z > 0.5 ? object.b.y : object.b.z);
        }
        tangent = basis_u(normal);
        upward = normalize(cross(tangent, normal));
        vec2 along = vec2(dot(position - center, tangent), dot(position - center, upward));
        checker = cos(2.0 * PI * 4.0 / width * along.x) * sin(2.0 * PI * 4.0 / width * along.y)
            > 0.0 ? 0.66 : 1.0;
        // Images start at the lower left corner, and are not mirrored when seen from outside.
        tangent = basis_u(outward);
        upward = cross(tangent, outward);
        if (abs(outward.z) > 0.99999) {
            upward = -upward;
        } else {
            tangent = -tangent;
        }
        uv = (vec2(dot(position - center, tangent), dot(position - center, upward)) + 0.5 * face)
            / texture_size;
        uv_per_unit = 1.0 / texture_size;
    } else {
        float scale = max(object.a.w, 1.0e-6);
        vec3 a = mesh_vertex(hit.triangle);
        vec3 b = mesh_vertex(hit.triangle + 2.0);
        vec3 c = mesh_vertex(hit.triangle + 4.0);
        color *= vec3(mesh_bytes(hit.triangle + 1.0).ba, mesh_bytes(hit.triangle + 3.0).b) / 255.0;
        vec3 edge1 = b - a;
        vec3 edge2 = c - a;
        vec3 face = cross(edge1, edge2);
        normal = normalize(face);
        // Barycentric coordinates of the point.
        vec3 from_a = (position - object.a.xyz) / scale - a;
        float area = dot(face, face);
        float v = dot(cross(from_a, edge2), face) / area;
        float w = dot(cross(edge1, from_a), face) / area;
        float u = 1.0 - v - w;

        float corners = object.g.z + floor((hit.triangle - object.b.z) / 6.0 + 0.5) * 5.0;
        vec4 normals_ab = mesh_bytes(corners + 3.0);
        vec4 normal_c_material = mesh_bytes(corners + 4.0);
        material += normal_c_material.b * 256.0 + normal_c_material.a;
        // Triangles of flat meshes store their own normal.
        smooth_normal = normalize(mesh_direction(normals_ab.rg) * u
            + mesh_direction(normals_ab.ba) * v + mesh_direction(normal_c_material.rg) * w);
        is_smooth = true;

        if (object.g.w > 0.0) {
            vec2 uv_a = mesh_uv(corners, object.g.w);
            vec2 uv_b = mesh_uv(corners + 1.0, object.g.w);
            vec2 uv_c = mesh_uv(corners + 2.0, object.g.w);
            uv = (uv_a * u + uv_b * v + uv_c * w) / texture_size;
            vec2 delta1 = uv_b - uv_a;
            vec2 delta2 = uv_c - uv_a;
            float determinant = delta1.x * delta2.y - delta2.x * delta1.y;
            uv_per_unit = sqrt(abs(determinant) / sqrt(area)) / (scale * texture_size);
            if (abs(determinant) > 1.0e-12) {
                tangent = (edge1 * delta2.y - edge2 * delta1.y) * sign(determinant);
                upward = (edge2 * delta1.x - edge1 * delta2.x) * sign(determinant);
            } else {
                tangent = basis_u(normal);
                upward = cross(tangent, normal);
            }
        } else {
            // Without coordinates, the texture is projected along the nearest axis.
            vec3 size = abs(normal);
            vec3 point = from_a + a;
            vec3 axis = size.x >= size.y && size.x >= size.z ? vec3(1.0, 0.0, 0.0)
                : (size.y >= size.z ? vec3(0.0, 1.0, 0.0) : vec3(0.0, 0.0, 1.0));
            tangent = axis.x > 0.5 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
            upward = axis.y > 0.5 ? vec3(0.0, 0.0, 1.0) : vec3(0.0, 1.0, 0.0);
            uv = vec2(dot(point, tangent), dot(point, upward)) / (2.0 * texture_size);
            uv_per_unit = 1.0 / (2.0 * scale * texture_size);
        }
    }

    vec4 values = material_texel(material, 0.0);
    surface.metallic = values.r / 255.0;
    surface.roughness = values.g / 255.0;
    surface.emission = (values.b * 256.0 + values.a) / 65535.0 * 100.0;
    surface.position = position;
    surface.color = linear_from_display(color);
    vec3 bumped = is_smooth ? smooth_normal : normal;
    if (is_smooth && dot(smooth_normal, normal) < 0.0) bumped = -smooth_normal;

#if TEXTURES
    vec4 tiles = material_texel(material, 3.0);
    // Rows of images go down.
    vec2 image_uv = vec2(uv.x, -uv.y);
    // A surface seen at an angle covers more of the texture with each pixel.
    float facing = max(abs(dot(normal, ray.direction)), 0.05);
    float footprint = pixel * uv_per_unit / sqrt(facing);
    if (tiles.r > 0.5) {
        checker = 1.0;
        surface.color *= linear_from_display(sample_atlas(material_texel(material, 1.0),
            tiles.r - 1.0, image_uv, footprint).rgb);
    }
#if SPECULAR
    if (tiles.g > 0.5) {
        vec4 maps = sample_atlas(material_texel(material, 2.0), tiles.g - 1.0, image_uv, footprint);
        surface.roughness *= maps.b;
        surface.metallic *= maps.a;
        vec2 slope = maps.rg * 2.0 - 1.0;
        vec3 side = normalize(tangent - bumped * dot(tangent, bumped));
        vec3 up = normalize(upward - bumped * dot(upward, bumped));
        bumped = normalize(side * slope.x + up * slope.y
            + bumped * sqrt(max(1.0 - dot(slope, slope), 0.01)));
    }
#endif
#endif
    surface.color *= checker < 1.0 ? linear_from_display(vec3(checker)) : vec3(1.0);

    bool is_behind = dot(normal, ray.direction) > 0.0;
    surface.normal = is_behind ? -normal : normal;
    surface.bumped = is_behind ? -bumped : bumped;
    return surface;
}

// ---------------------------------------------------------------- spectra

// Part of a reflection that is the same for every wavelength. Paint loses its color when light is
// shifted from the ultraviolet or the infrared, but gloss and white metals stay neutral.
float neutral_part(vec3 mirrored) {
    return min(min(mirrored.r, mirrored.g), mirrored.b);
}

// Light of a blackbody reflected by a surface, as the camera sees it: `color` is the part that
// behaves as paint, and `mirrored` the part that is reflected without entering the material, both
// linear. `doppler` is the shift from the surface to the camera. `source` is the temperature of
// the light at rest over 6500 K, and `received` the one the surface sees.
vec3 seen_light(vec3 color, vec3 mirrored, float doppler, float received, float source) {
    if (u_ray.w < 0.5) {
        if (source == 1.0) return color + mirrored;
        doppler = 1.0;
        received = source;
    }
    vec2 ratios = vec2(doppler, received * doppler);
    float neutral = neutral_part(mirrored);
    color += mirrored - neutral;
    vec4 bare = spectrum_column(4.0, ratios);
    vec3 light = spectrum_column(0.0, ratios).rgb * color.r
        + spectrum_column(1.0, ratios).rgb * color.g
        + spectrum_column(2.0, ratios).rgb * color.b
        + spectrum_column(3.0, ratios).rgb * max(max(color.r, color.g), color.b)
        + bare.rgb * neutral;
    if (u_ray.w > 1.5) {
        light *= exp(bare.w - spectrum_column(4.0, vec2(1.0, source)).w);
    }
    return light;
}

// Color that a surface gives to any light it reflects, as the camera sees it.
vec3 seen_color(vec3 color, vec3 mirrored, float doppler) {
    if (u_ray.w < 0.5) return color + mirrored;
    vec2 ratios = vec2(doppler, 1.0);
    float neutral = neutral_part(mirrored);
    color += mirrored - neutral;
    return max(spectrum_column(0.0, ratios).rgb * color.r
        + spectrum_column(1.0, ratios).rgb * color.g
        + spectrum_column(2.0, ratios).rgb * color.b
        + spectrum_column(3.0, ratios).rgb * max(max(color.r, color.g), color.b)
        + neutral, vec3(0.0));
}

// ---------------------------------------------------------------- reflection model

vec3 basis_for(vec3 normal) {
    return normalize(abs(normal.z) < 0.9 ? vec3(-normal.y, normal.x, 0.0)
                                         : vec3(0.0, -normal.z, normal.y));
}

vec3 to_frame(vec3 local, vec3 normal) {
    vec3 side = basis_for(normal);
    return side * local.x + cross(normal, side) * local.y + normal * local.z;
}

vec3 fresnel(vec3 head_on, float cosine) {
    float grazing = 1.0 - clamp(cosine, 0.0, 1.0);
    float squared = grazing * grazing;
    return head_on + (1.0 - head_on) * (squared * squared * grazing);
}

float smith(float cosine, float alpha2) {
    return 2.0 * cosine / (cosine + sqrt(alpha2 + (1.0 - alpha2) * cosine * cosine));
}

// Highlight of a distant light, relative to white paper that faces it.
vec3 highlight(vec3 normal, vec3 view, vec3 light, vec3 head_on, float roughness) {
    vec3 middle = normalize(view + light);
    float alpha = max(roughness * roughness, 0.002);
    float alpha2 = alpha * alpha;
    float normal_view = max(dot(normal, view), 1.0e-4);
    float normal_light = max(dot(normal, light), 0.0);
    float normal_middle = clamp(dot(normal, middle), 0.0, 1.0);
    float base = normal_middle * normal_middle * (alpha2 - 1.0) + 1.0;
    float distribution = alpha2 / max(base * base, 1.0e-12);
    float masking = smith(normal_view, alpha2) * smith(max(normal_light, 1.0e-4), alpha2);
    return fresnel(head_on, dot(view, middle)) * (distribution * masking / (4.0 * normal_view));
}

// How much uniform light from every side this model reflects, for a material that reflects all of
// it, and the part that comes from the Fresnel effect. Fitted to the integral of the model.
vec2 reflected_fraction(float roughness, float normal_view) {
    float alpha = roughness * roughness;
    float mu = normal_view;
    float lost = alpha * (24.9 - 21.7 * mu + 93.6 * alpha + 348.6 * alpha * mu - 42.2 * mu * mu)
        / (1.0 + 325.4 * alpha + 21.6 * mu + 219.2 * alpha * mu);
    float grazing = pow(max(1.0 - mu, 1.0e-4), 5.0 * exp(-2.47 * alpha))
        / (1.0 + 44.0 * alpha * sqrt(alpha));
    float total = clamp(1.0 - lost, 0.05, 1.0);
    return vec2(total, min(grazing, total));
}

// Microscopic facet of a rough surface, among the visible ones (E. Heitz, 2018).
vec3 random_facet(vec3 view, vec3 normal, float alpha, vec2 random) {
    vec3 side = basis_for(normal);
    vec3 other = cross(normal, side);
    vec3 local = vec3(dot(view, side), dot(view, other), max(dot(view, normal), 1.0e-4));
    vec3 stretched = normalize(vec3(alpha * local.xy, local.z));
    float squared = dot(stretched.xy, stretched.xy);
    vec3 t1 = squared > 1.0e-7 ? vec3(-stretched.y, stretched.x, 0.0) * inversesqrt(squared)
                               : vec3(1.0, 0.0, 0.0);
    vec3 t2 = cross(stretched, t1);
    float radius = sqrt(random.x);
    float angle = 2.0 * PI * random.y;
    float x = radius * cos(angle);
    float y = radius * sin(angle);
    float shift = 0.5 * (1.0 + stretched.z);
    y = (1.0 - shift) * sqrt(max(1.0 - x * x, 0.0)) + shift * y;
    vec3 facet = t1 * x + t2 * y + stretched * sqrt(max(1.0 - x * x - y * y, 0.0));
    facet = normalize(vec3(alpha * facet.xy, max(facet.z, 1.0e-6)));
    return side * facet.x + other * facet.y + normal * facet.z;
}

vec3 random_diffuse(vec3 normal, vec2 random) {
    float radius = sqrt(random.x);
    float angle = 2.0 * PI * random.y;
    return to_frame(vec3(radius * cos(angle), radius * sin(angle), sqrt(1.0 - random.x)), normal);
}

// Direction a ray came from before it met a mirror that moves. Light has a fixed speed for the
// camera here, as in the Galilean mode, so the law of reflection depends on the speed of the
// mirror: the frequency and the wave fronts must match at its surface.
vec3 reflect_on_moving_mirror(vec3 direction, vec3 normal, vec3 velocity, float speed) {
    float approach = dot(velocity, normal) / speed;
    if (abs(approach) >= 0.999) return reflect(direction, normal);
    float change = -2.0 * (dot(direction, normal) + approach) / (1.0 - approach * approach);
    return normalize(direction + normal * change);
}

// ---------------------------------------------------------------- frames

// Undoes the rotations of `transform_ray`.
vec3 unrotate(vec3 value, Object object) {
    return rotate_z(rotate_x(value, -object.f.x, object.e.w), -object.d.w, object.c.w);
}

// Spatial part of a 4-vector seen from a frame that moves at `velocity`. `time` is multiplied by c.
vec3 boosted(vec3 space, inout float time, vec3 velocity, float c) {
    float speed = length(velocity);
    if (speed < 1.0e-10) return space;
    vec3 axis = velocity / speed;
    float beta = min(speed / c, 0.999999);
    float gamma = inversesqrt(1.0 - beta * beta);
    float along = dot(space, axis);
    float old_time = time;
    time = gamma * (old_time - beta * along);
    return space + axis * ((gamma - 1.0) * along - gamma * beta * old_time);
}

#if LAMPS
// Cone around the place where a lamp is seen from a point: its axis, in the shading frame, and the
// cosine of its angle. It does not need to be exact: it only decides where more rays are sent.
vec4 lamp_cone(vec4 place, vec3 lamp_velocity, vec3 origin, float time, Object object,
               float mode, float ray_speed) {
    vec3 offset = place.xyz + lamp_velocity * time - origin;
    float delay = 0.0;
    if (!is_instantaneous(mode)) {
        // The light left when the lamp was at a distance of c times the delay.
        float a = max(ray_speed * ray_speed - dot(lamp_velocity, lamp_velocity), 1.0e-3);
        float b = dot(offset, lamp_velocity);
        delay = (sqrt(b * b + a * dot(offset, offset)) - b) / a;
        offset -= lamp_velocity * delay;
    }
    float separation = max(length(offset), 1.0e-5);
    vec3 axis = offset / separation;
    float sine = place.w / separation;
    if (mode > 2.5) {
        float back_in_time = -1.0;
        axis = boosted(axis, back_in_time, object.d.xyz, u_render.w);
        // Aberration narrows the cones ahead of the object and widens the ones behind.
        sine /= max(-back_in_time, 1.0e-3);
        axis = normalize(rotate_x(rotate_z(axis, object.d.w, object.c.w), object.f.x, object.e.w));
    }
    return vec4(axis, sine < 1.0 ? sqrt(1.0 - sine * sine) : 0.0);
}

// Direction of a diffuse bounce, and its probability relative to what the surface needs. Half of
// them go to the lamps, which the others would rarely find.
vec4 random_bounce(vec3 normal, vec3 origin, float time, Object object, float mode,
                   float ray_speed, vec2 random, vec2 choice) {
    vec3 direction = random_diffuse(normal, random);
    if (u_lamps[1].w <= 0.0) return vec4(direction, 1.0);
    vec4 cones[4];
    float remaining = choice.x * 2.0;
    for (int i = 0; i < 4; i++) {
        float chance = u_lamps[i * 2 + 1].w;
        if (chance <= 0.0) break;
        cones[i] = lamp_cone(u_lamps[i * 2], u_lamps[i * 2 + 1].xyz, origin, time, object, mode,
                             ray_speed);
        if (remaining >= 0.0 && remaining < chance) {
            float cosine = mix(cones[i].w, 1.0, random.x);
            float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
            float angle = 2.0 * PI * random.y;
            direction = to_frame(vec3(sine * cos(angle), sine * sin(angle), cosine), cones[i].xyz);
        }
        remaining -= chance;
    }
    float needed = max(dot(normal, direction), 0.0) / PI;
    float density = 0.5 * needed;
    for (int i = 0; i < 4; i++) {
        float chance = u_lamps[i * 2 + 1].w;
        if (chance <= 0.0) break;
        if (dot(direction, cones[i].xyz) >= cones[i].w - 1.0e-6) {
            density += 0.5 * chance / (2.0 * PI * max(1.0 - cones[i].w, 1.0e-6));
        }
    }
    return vec4(direction, density / max(needed, 1.0e-6));
}
#endif

// Shading happens where the laws of reflection hold: in the rest frame of the object in Lorentz
// mode with finite light speed, and in the one of the camera in the others.
vec3 to_shading_frame(vec3 normal, Object object, float mode) {
    if (mode > 2.5) return normal;
    vec3 world = unrotate(normal, object);
    if (mode > 1.5) {
        // Normals of objects that are contracted for the camera.
        float time = 0.0;
        world = boosted(world, time, -object.d.xyz, u_render.w);
        world = normalize(boosted(world, time, u_camera_velocity.xyz, u_render.w));
    }
    return world;
}

// ---------------------------------------------------------------- light

// Everything that is not an object. `glow` is 0 for the camera and sharp reflections, which see
// the stars, and 1 for what only sees the ambient light.
vec3 sky_light(vec3 direction, float doppler, float glow) {
    vec3 light = vec3(0.0);
    if (u_ray.z > 1.5) {
        light = linear_from_display(sky_color(direction, doppler));
    } else if (glow < 1.0) {
        light = linear_from_display(sky_color(direction, doppler)) * (1.0 - glow);
    }
#if SUNLIT
    if (glow * u_quality.w > 0.0) {
        light += seen_light(vec3(0.0), vec3(glow * u_quality.w), doppler, u_sun.w, u_sun.w);
    }
#endif
    return light;
}

#if DENOISE
// Smoother surfaces show what they reflect as if it was seen directly.
const float SHARP_ROUGHNESS = 0.05;

// Light that bounces at random is noisy, but changes slowly from one point to the next. The rest
// has the details, such as textures and edges. `trace_path` returns only the first one, without
// the color of the surface where it arrives, and leaves the others here.
struct FirstSurface {
    // Light without noise: the sun, lamps, the sky, and all of them in sharp mirrors.
    vec3 direct;
    // What the noisy light is multiplied by.
    vec3 tint;
    // Normal in the shading frame, distance, and number of the object from 1 plus roughness.
    vec3 normal;
    float depth;
    float object;
    float roughness;
    // Where and when the light left it, in the world frame, and the velocity of the object.
    vec3 position;
    float time;
    vec3 velocity;
    // Distance to what a sharp mirror shows, or 0, and the greatest speed on the way.
    float reflected_depth;
    float reflected_speed;
};
FirstSurface first_surface;
// Whether the path to trace starts with a reflection instead of a diffuse bounce.
bool starts_in_mirror;

// How much light a bounce lets through over what is expected on average, `mean`.
vec3 relative_to(vec3 color, vec3 mean) {
    float overall = max(max(color.r, color.g), color.b)
        / max(max(max(mean.r, mean.g), mean.b), 1.0e-6);
    // In the colors that the surface absorbs, the ratio is the one of the others.
    return (color + 0.002 * overall) / (mean + 0.002);
}
#endif

vec3 trace_path(vec3 view_direction, float mode, float ray_speed, float pixel_angle) {
    float distance_scale = is_instantaneous(mode) ? 1.0 : abs(ray_speed);
    RayData ray = ray_from_camera_frame(u_camera.xyz, u_camera.w, view_direction, mode, ray_speed);
    vec3 light = vec3(0.0);
    vec3 throughput = vec3(1.0);
    // Shift from the start of the current ray to the camera.
    float carried_shift = 1.0;
    float travelled = 0.0;
    float glow = 0.0;
    // Roughest surface the path has left. Details that only a few paths could see, such as the
    // sun reflected on a mirror that lights a wall, are blurred instead of appearing as noise.
    float blur = 0.0;
    vec3 limit = vec3(MAX_INDIRECT);
#if DENOISE
    first_surface.direct = vec3(0.0);
    first_surface.tint = vec3(0.0);
    first_surface.depth = 0.0;
    first_surface.object = 0.0;
    first_surface.reflected_depth = 0.0;
    first_surface.reflected_speed = 0.0;
    // Until the first surface that is not a sharp mirror.
    bool is_direct = true;
#endif

    for (int bounce = 0; bounce <= MAX_BOUNCES; bounce++) {
        bool is_camera = bounce == 0;
        bool is_last = float(bounce) >= u_quality.z;
        Hit hit = trace(ray, mode, distance_scale, false);
        if (hit.color_distance.w < 0.0) {
            float doppler = carried_shift * doppler_factor(ray.time_step, view_direction,
                -u_camera_velocity.xyz, mode, ray_speed);
            vec3 arriving = throughput * sky_light(ray.direction, doppler, glow);
#if DENOISE
            if (is_direct) {
                first_surface.direct += arriving;
                break;
            }
#endif
            light += is_camera ? arriving : min(arriving, limit);
            break;
        }

        Object object = object_at(hit.object);
        RayData delayed = ray;
        delayed.time += object.f.z;
        RayData object_ray = transform_ray(delayed, object.d.xyz, object.c.xyz, object.d.w,
            object.c.w, object.f.x, object.e.w, object.f.w, mode, u_render.w);
        float parameter = hit.color_distance.w / distance_scale;
        travelled += hit.color_distance.w;
        Surface surface = surface_at(object, hit, object_ray, parameter, travelled * pixel_angle);
        vec3 relative_velocity = hit.velocity - u_camera_velocity.xyz;
        float doppler = carried_shift * doppler_factor(hit.time_step, view_direction,
                                                       relative_velocity, mode, ray_speed);
        float sun_shift = sunlight_factor(hit.velocity, u_sun.xyz, mode, ray_speed);

        vec3 origin = ray.origin + ray.displacement * parameter;
        float time = ray.time - ray.time_step * parameter;
#if DENOISE
        if (is_camera) {
            first_surface.position = origin;
            first_surface.time = time;
            first_surface.velocity = hit.velocity;
            first_surface.depth = travelled;
            first_surface.object = hit.object + 1.0;
            first_surface.roughness = surface.roughness;
        }
        if (is_direct) {
            first_surface.reflected_speed = max(first_surface.reflected_speed,
                                                length(hit.velocity));
        }
#endif
        origin += unrotate(surface.normal, object) * 1.0e-4 * (1.0 + hit.color_distance.w);

        vec3 random_first;
        vec2 random_second;
        random_numbers(random_first, random_second);

        vec3 normal = to_shading_frame(surface.normal, object, mode);
        vec3 bumped = to_shading_frame(surface.bumped, object, mode);
        vec3 view = mode > 2.5 ? -object_ray.direction : -view_direction;
        float facing = dot(bumped, view);
        if (facing < 0.02) bumped = normalize(bumped + view * (0.02 - facing));
        facing = max(dot(bumped, view), 1.0e-4);
#if DENOISE
        if (is_camera) first_surface.normal = bumped;
#endif

        vec3 diffuse = surface.color;
        vec3 head_on = vec3(0.0);
        vec3 mirrored = vec3(0.0);
        vec3 recovered = vec3(1.0);
#if SPECULAR
        head_on = mix(vec3(0.04), surface.color, surface.metallic);
        vec2 fraction = reflected_fraction(surface.roughness, facing);
        // The model loses the light that hits several facets of a rough surface. It is returned
        // with the color it would have, as in C. Kulla and A. Conty (2017).
        recovered = 1.0 + head_on * (1.0 / fraction.x - 1.0);
        mirrored = (head_on * (fraction.x - fraction.y) + fraction.y) * recovered;
        diffuse *= (1.0 - surface.metallic)
            * (1.0 - max(max(mirrored.r, mirrored.g), mirrored.b) * (1.0 - surface.metallic));
#endif

        // Light that leaves this surface towards the previous one, without what other objects send.
        vec3 own = vec3(0.0);
#if PBR
        if (surface.emission > 0.0) {
            own += seen_light(surface.color * surface.emission, vec3(0.0), doppler, 1.0, 1.0);
        }
#endif
#if SUNLIT
        vec3 sun_direction = u_sun.xyz;
#if SHADOWS
        sun_direction = normalize(sun_direction
            + to_frame(vec3((random_second * 2.0 - 1.0) * SUN_RADIUS, 0.0), sun_direction));
#endif
        RayData sun_ray = ray_from_camera_frame(origin, time, sun_direction, mode, ray_speed);
        if (!is_instantaneous(mode)) {
            // The sun and its light are at rest in the world frame.
            sun_ray.displacement = sun_direction * ray_speed;
            sun_ray.time_step = 1.0;
            sun_ray.direction = sun_direction;
        }
        vec3 towards_sun = sun_direction;
        if (mode > 2.5) {
            towards_sun = transform_ray(sun_ray, object.d.xyz, object.c.xyz, object.d.w,
                object.c.w, object.f.x, object.e.w, object.f.w, mode, u_render.w).direction;
        }
        float exposure_to_sun = max(dot(bumped, towards_sun), 0.0);
        if (dot(normal, towards_sun) <= 0.0) exposure_to_sun = 0.0;
#if SHADOWS
        if (exposure_to_sun > 0.0
            && trace(sun_ray, mode, distance_scale, true).color_distance.w >= 0.0) {
            exposure_to_sun = 0.0;
        }
#endif
        if (exposure_to_sun > 0.0) {
            vec3 glint = vec3(0.0);
#if PBR
            glint = recovered * highlight(bumped, view, towards_sun, head_on,
                                   max(surface.roughness, blur));
#endif
            // A surface that moves towards the sun sees it smaller.
            float solid_angle = u_ray.w > 1.5 ? 1.0 / (sun_shift * sun_shift) : 1.0;
            own += seen_light(diffuse * exposure_to_sun, glint, doppler, u_sun.w * sun_shift, u_sun.w)
                * solid_angle;
        }

        // Light from every side, for what will not be followed.
        vec3 ambient = !bool(GLOBAL_ILLUMINATION) || is_last ? diffuse : vec3(0.0);
        vec3 ambient_gloss = !bool(REFLECTIONS) || is_last ? mirrored : vec3(0.0);
        if (u_quality.w > 0.0) {
            float mean_shift = mode > 2.5
                ? inversesqrt(1.0 - dot(hit.velocity, hit.velocity) / (u_render.w * u_render.w)) : 1.0;
            own += seen_light(ambient * u_quality.w, ambient_gloss * u_quality.w, doppler, u_sun.w * mean_shift, u_sun.w);
        }
#else
        // The basic shading, which depends on the angle of view.
        float projection = dot(surface.normal, object_ray.direction);
        vec3 shaded = linear_from_display(vec3(sqrt((projection * projection + 0.1) / 1.1)));
        // Without more bounces, metals show their color instead of what they reflect.
        vec3 paint = (is_last ? surface.color : diffuse) * shaded;
        float basic_shift = u_ray.w < 0.5 ? 1.0 : sun_shift;
        float basic_area = u_ray.w > 1.5 ? 1.0 / (basic_shift * basic_shift) : 1.0;
        float basic_source = u_ray.w < 0.5 ? 1.0 : u_sun.w;
        own += seen_light(paint, vec3(0.0), doppler, basic_source * basic_shift, basic_source) * basic_area;
#endif
        own = max(own, vec3(0.0)) * throughput;
#if DENOISE
        if (is_direct) first_surface.direct += own;
        else
#endif
        light += is_camera ? own : min(own, limit);

        if (is_last) break;
#if REFLECTIONS || GLOBAL_ILLUMINATION
        // Choose where the light to add next comes from.
        bool is_mirror = bool(REFLECTIONS);
        float probability = 1.0;
#if REFLECTIONS && GLOBAL_ILLUMINATION
        float mirror_weight = max(max(mirrored.r, mirrored.g), mirrored.b);
        float diffuse_weight = max(max(diffuse.r, diffuse.g), diffuse.b);
        probability = clamp(mirror_weight / max(mirror_weight + diffuse_weight, 1.0e-4), 0.0, 1.0);
        if (probability < 0.999) probability = clamp(probability, 0.1, 0.9);
        is_mirror = random_first.x < probability;
        if (!is_mirror) probability = 1.0 - probability;
#endif
#if DENOISE
        if (is_camera) {
            is_mirror = starts_in_mirror;
            probability = 1.0;
        }
        vec3 mean = vec3(0.0);
        bool ends_direct = is_direct
            && !(is_mirror && probability > 0.999 && surface.roughness < SHARP_ROUGHNESS);
        if (ends_direct) {
            bool has_diffuse = !is_camera || !is_mirror;
            bool has_mirror = bool(REFLECTIONS) && (!is_camera || is_mirror);
            mean = seen_color(has_diffuse && bool(GLOBAL_ILLUMINATION) ? diffuse : vec3(0.0),
                              has_mirror ? mirrored : vec3(0.0), doppler);
            first_surface.tint = throughput * mean;
            if (!is_camera) first_surface.reflected_depth = travelled;
            is_direct = false;
            // The same limit, before multiplying by the color.
            vec3 tint = first_surface.tint;
            limit /= max(max(max(tint.r, tint.g), tint.b), 0.002);
        }
#endif
        vec3 next_direction;
        vec3 weight;
        if (is_mirror) {
            float alpha = surface.roughness * surface.roughness;
            vec3 facet = alpha < 1.0e-3 ? bumped
                : random_facet(view, bumped, alpha, random_first.yz);
            next_direction = mode > 0.5 && mode < 1.5
                ? reflect_on_moving_mirror(-view, facet, relative_velocity, ray_speed)
                : reflect(-view, facet);
            if (dot(next_direction, normal) <= 1.0e-4) {
                // Facets of rough surfaces can send the light inwards, where it is lost. In a
                // mirror this only happens because of the relief.
                if (alpha >= 1.0e-3) break;
                next_direction = reflect(-view, normal);
            }
            float leaving = max(dot(bumped, next_direction), 1.0e-4);
            weight = recovered * fresnel(head_on, dot(view, facet)) * smith(leaving, alpha * alpha);
            glow = max(glow, smoothstep(0.05, 0.4, surface.roughness));
            blur = max(blur, surface.roughness);
        } else {
            weight = diffuse;
#if LAMPS
            vec4 chosen = random_bounce(bumped, origin, time, object, mode, ray_speed,
                                        random_first.yz, random_second);
            next_direction = chosen.xyz;
            weight /= chosen.w;
#else
            next_direction = random_diffuse(bumped, random_first.yz);
#endif
            if (dot(next_direction, normal) <= 0.0) break;
            glow = 1.0;
            blur = 1.0;
        }
        weight /= probability;
        vec3 bounced = seen_color(is_mirror ? vec3(0.0) : weight, is_mirror ? weight : vec3(0.0),
                                  doppler);
        vec3 remaining = throughput * bounced;
        if (max(max(remaining.r, remaining.g), remaining.b) < 0.004) break;
        throughput = remaining;
#if DENOISE
        if (ends_direct) throughput = relative_to(bounced, mean);
#endif

        // The next ray, in the world frame.
        if (mode > 2.5) {
            vec3 displacement = unrotate(next_direction, object);
            // Light travels at c in the object frame too: a null 4-vector going back in time.
            float back_in_time = -1.0;
            displacement = boosted(displacement, back_in_time, -hit.velocity, u_render.w);
            ray.origin = origin;
            ray.time = time;
            ray.direction = normalize(displacement);
            ray.displacement = ray.direction * ray_speed;
            ray.time_step = 1.0;
            view_direction = ray.direction;
            // One second of the object lasts `-back_in_time` seconds of the world.
            carried_shift = doppler / max(-back_in_time, 1.0e-6);
        } else {
            view_direction = next_direction;
            ray = ray_from_camera_frame(origin, time, next_direction, mode, ray_speed);
            carried_shift = doppler / doppler_factor(1.0, next_direction, relative_velocity, mode,
                                                     ray_speed);
        }
#else
        break;
#endif
    }
    return light;
}

// The images have 11 significant bits. Rounding at random keeps the small changes of a long average
// from being lost.
vec3 rounded(vec3 value, float seed) {
    vec3 unit = exp2(floor(log2(max(value, 1.0e-4))) - 10.0);
    return floor(value / unit + hash33(vec3(random_pixel, u_quality.x + seed))) * unit;
}

#if DENOISE
// Unit vector in two numbers from -1 to 1 (an octahedron, unfolded).
vec2 folded_normal(vec3 normal) {
    normal /= abs(normal.x) + abs(normal.y) + abs(normal.z);
    if (normal.z >= 0.0) return normal.xy;
    vec2 side = vec2(normal.x >= 0.0 ? 1.0 : -1.0, normal.y >= 0.0 ? 1.0 : -1.0);
    return (1.0 - abs(normal.yx)) * side;
}

vec3 unfolded_normal(vec2 folded) {
    vec3 normal = vec3(folded, 1.0 - abs(folded.x) - abs(folded.y));
    float excess = max(-normal.z, 0.0);
    normal.x += normal.x >= 0.0 ? -excess : excess;
    normal.y += normal.y >= 0.0 ? -excess : excess;
    return normalize(normal);
}

// Pixel where the previous camera saw a point, and distance to it, which is negative if it did
// not see it. The point was at `position` at `time` and moves at `velocity`. What matters is where
// it was when it sent the light, and aberration, which depends on the velocity of that camera.
vec3 seen_before(vec3 position, float time, vec3 velocity, float mode, float ray_speed) {
    vec3 none = vec3(0.0, 0.0, -1.0);
    vec3 offset = position + velocity * (u_past_camera.w - time) - u_past_camera.xyz;
    vec3 camera_velocity = u_past_velocity.xyz;
    vec3 seen = offset;
    if (is_instantaneous(mode)) {
        if (mode > 1.5) {
            // At the same time as the image, for that camera.
            float c2 = u_render.w * u_render.w;
            float later = dot(camera_velocity, offset) / (c2 - dot(camera_velocity, velocity));
            float scaled = later * u_render.w;
            seen = boosted(offset + velocity * later, scaled, camera_velocity, u_render.w);
        }
    } else {
        vec3 relative = mode > 2.5 ? velocity : velocity - camera_velocity;
        float a = ray_speed * ray_speed - dot(relative, relative);
        if (a < 1.0e-4 * ray_speed * ray_speed) return none;
        float b = dot(offset, relative);
        float delay = (sqrt(b * b + a * dot(offset, offset)) - b) / a;
        seen = offset - relative * delay;
        if (mode > 2.5) {
            float back_in_time = -delay * u_render.w;
            seen = boosted(seen, back_in_time, camera_velocity, u_render.w);
        }
    }
    vec3 normal = cross(u_past_step_x.xyz, u_past_step_y.xyz);
    float scale = dot(u_past_plane.xyz, normal) / dot(seen, normal);
    if (!(scale > 0.0)) return none;
    vec3 inside = seen * scale - u_past_plane.xyz;
    return vec3(dot(inside, u_past_step_x.xyz) / dot(u_past_step_x.xyz, u_past_step_x.xyz),
                dot(inside, u_past_step_y.xyz) / dot(u_past_step_y.xyz, u_past_step_y.xyz),
                length(seen));
}

float squared(float value) {
    return value * value;
}

// Noisy light accumulated in the previous frames where a point was seen, with the number of them,
// and average square of its brightness.
void find_past(vec3 past, bool in_mirror, out vec4 light, out float square) {
    light = vec4(0.0);
    square = 0.0;
    if (past.z < 0.0) return;
    vec2 corner = floor(past.xy);
    vec2 part = past.xy - corner;
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        vec2 side = vec2(mod(float(i), 2.0), floor(float(i) * 0.5));
        vec2 uv = (corner + side + 0.5) / u_render.xy;
        if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) continue;
        vec4 guide = texture2D(u_previous_guide, uv);
        if (floor(guide.w) != first_surface.object
            || dot(unfolded_normal(guide.xy), first_surface.normal) < 0.9) continue;
        float depth = in_mirror ? texture2D(u_previous, uv).a : guide.z;
        if (abs(depth - past.z) > 0.05 * past.z) continue;
        vec2 near = mix(1.0 - part, part, side);
        float weight = near.x * near.y;
        total += weight;
        if (starts_in_mirror) {
            light += weight * texture2D(u_previous_mirror, uv);
            square += weight * squared(texture2D(u_previous_mirror_tint, uv).a);
        } else {
            light += weight * texture2D(u_previous_diffuse, uv);
            square += weight * squared(texture2D(u_previous_diffuse_tint, uv).a);
        }
    }
    if (total < 0.01) {
        light = vec4(0.0);
        square = 0.0;
        return;
    }
    light /= total;
    square /= total;
}

float brightness(vec3 light) {
    return dot(light, vec3(0.2126, 0.7152, 0.0722));
}

// Adds the noisy light of this frame to the one of the previous ones, in `light` and `square`.
void add_light(vec3 added, vec3 tint, vec3 past_tint, inout vec4 light, inout float square) {
    // The pixels at the edges see several surfaces. Each one counts as much as its color.
    vec3 part = (tint + 0.002) / (light.a * (past_tint + 0.002) + tint + 0.002);
    float luminance = brightness(added);
    square = mix(square, luminance * luminance, 1.0 / (light.a + 1.0));
    light = vec4(mix(light.rgb, added, part), light.a + 1.0);
}

void separate_light(vec3 direction, float mode, float ray_speed, float pixel_angle) {
    vec3 direct = vec3(0.0);
    vec3 noisy[2];
    vec3 tints[2];
    noisy[0] = noisy[1] = tints[0] = tints[1] = vec3(0.0);
    for (int i = 0; i < MAX_SAMPLES; i++) {
        if (float(i) >= u_quality.y) break;
        for (int part = 0; part < 2; part++) {
            starts_in_mirror = part == 1;
            if (starts_in_mirror ? !bool(REFLECTIONS) : !bool(GLOBAL_ILLUMINATION)) continue;
            random_sample = mod(u_denoise.x * u_quality.y + float(i), 4096.0);
            random_step = 0.0;
            vec3 light = trace_path(direction, mode, ray_speed, pixel_angle);
            // Comparisons with NaN are false, so this also discards them.
            if (!(light.r >= 0.0 && light.g >= 0.0 && light.b >= 0.0)) light = vec3(0.0);
            vec3 own = first_surface.direct;
            bool is_valid = own.r >= 0.0 && own.g >= 0.0 && own.b >= 0.0;
            // Both paths start with the same light, but only one goes on in the mirrors.
            if (is_valid && (starts_in_mirror || !bool(REFLECTIONS))) {
                direct += min(own, vec3(1000.0));
            }
            vec3 tint = max(first_surface.tint, vec3(0.0));
            if (starts_in_mirror) {
                noisy[1] += light * (tint + 0.002);
                tints[1] += tint;
            } else {
                noisy[0] += light * (tint + 0.002);
                tints[0] += tint;
            }
        }
    }
    float exposure = u_sky_color.w;
    direct *= exposure / u_quality.y;
    noisy[0] *= exposure / (tints[0] + 0.002 * u_quality.y);
    noisy[1] *= exposure / (tints[1] + 0.002 * u_quality.y);
    tints[0] /= u_quality.y;
    tints[1] /= u_quality.y;

    vec4 diffuse = vec4(0.0);
    vec4 mirror = vec4(0.0);
    vec2 squares = vec2(0.0);
    vec3 past_tints[2];
    past_tints[0] = tints[0];
    past_tints[1] = tints[1];
    vec4 guide = vec4(0.0);
    float reflected_depth = first_surface.reflected_depth;
    if (first_surface.object > 0.0) {
        guide = vec4(folded_normal(first_surface.normal), first_surface.depth,
                     first_surface.object + first_surface.roughness * 0.9);
    }
    if (u_quality.x > 0.5) {
        // Nothing moves: everything is an average, and the edges become smooth.
        vec2 uv = gl_FragCoord.xy / u_render.xy;
        vec4 past_direct = texture2D(u_previous, uv);
        vec4 past_diffuse = texture2D(u_previous_diffuse_tint, uv);
        vec4 past_mirror = texture2D(u_previous_mirror_tint, uv);
        float part = 1.0 / (u_quality.x + 1.0);
        direct = mix(past_direct.rgb, direct, part);
        reflected_depth = past_direct.a;
        guide = texture2D(u_previous_guide, uv);
        diffuse = texture2D(u_previous_diffuse, uv);
        mirror = texture2D(u_previous_mirror, uv);
        squares = vec2(squared(past_diffuse.a), squared(past_mirror.a));
        past_tints[0] = past_diffuse.rgb;
        past_tints[1] = past_mirror.rgb;
        add_light(noisy[0], tints[0], past_tints[0], diffuse, squares.x);
        add_light(noisy[1], tints[1], past_tints[1], mirror, squares.y);
        tints[0] = mix(past_tints[0], tints[0], part);
        tints[1] = mix(past_tints[1], tints[1], part);
    } else {
        if (u_denoise.y > 0.0 && first_surface.object > 0.0) {
            float delay = 0.0;
            for (int i = 0; i < 32; i++) {
                if (float(i) + 1.0 == first_surface.object) {
                    vec4 delays = u_past_delays[i / 4];
                    int part = i - (i / 4) * 4;
                    delay = (part == 0 ? delays.x : part == 1 ? delays.y
                        : part == 2 ? delays.z : delays.w) - u_f[i].z;
                    break;
                }
            }
            vec3 past = seen_before(first_surface.position, first_surface.time - delay,
                                    first_surface.velocity, mode, ray_speed);
#if GLOBAL_ILLUMINATION
            starts_in_mirror = false;
            find_past(past, false, diffuse, squares.x);
            diffuse.a = min(diffuse.a, u_denoise.y);
#endif
#if REFLECTIONS
            starts_in_mirror = true;
            if (reflected_depth > 0.0) {
                // What a flat mirror shows is seen behind it, as far as the light has travelled.
                if (first_surface.reflected_speed < 1.0e-4 * u_render.w) {
                    RayData ray = ray_from_camera_frame(u_camera.xyz, u_camera.w, direction, mode,
                                                        ray_speed);
                    float parameter = reflected_depth / (is_instantaneous(mode) ? 1.0 : ray_speed);
                    past = seen_before(ray.origin + ray.displacement * parameter,
                                       ray.time - ray.time_step * parameter, vec3(0.0), mode,
                                       ray_speed);
                    find_past(past, true, mirror, squares.y);
                    mirror.a = min(mirror.a, u_denoise.y);
                }
            } else {
                // When the camera moves, reflections slide on the surfaces. It is more visible in the
                // smooth ones.
                float reused = u_denoise.y;
                if (distance(u_camera.xyz, u_past_camera.xyz) > 0.0) {
                    reused *= smoothstep(0.0, 0.5, first_surface.roughness);
                }
                find_past(past, false, mirror, squares.y);
                mirror.a = min(mirror.a, reused);
            }
#endif
        }
        add_light(noisy[0], tints[0], tints[0], diffuse, squares.x);
        add_light(noisy[1], tints[1], tints[1], mirror, squares.y);
    }
    gl_FragData[0] = vec4(rounded(direct, 7.0), reflected_depth);
    gl_FragData[1] = vec4(rounded(diffuse.rgb, 8.0), diffuse.a);
    gl_FragData[2] = vec4(rounded(mirror.rgb, 9.0), mirror.a);
    gl_FragData[3] = guide;
    gl_FragData[4] = vec4(rounded(tints[0], 10.0), rounded(vec3(sqrt(squares.x)), 12.0).x);
    gl_FragData[5] = vec4(rounded(tints[1], 11.0), rounded(vec3(sqrt(squares.y)), 13.0).x);
}
#endif

void main() {
    random_pixel = floor(gl_FragCoord.xy);
    vec3 pixel_direction = u_ray_plane.xyz + u_step_x.xyz * random_pixel.x
        + u_step_y.xyz * random_pixel.y;
    vec3 direction = normalize(pixel_direction);
    float pixel_angle = length(u_step_x.xyz) / length(pixel_direction);
    float mode = u_render.z;
    float ray_speed = mode > 2.5 ? u_render.w : u_ray.x;
#if DENOISE
    separate_light(direction, mode, ray_speed, pixel_angle);
#else
    vec3 light = vec3(0.0);
    for (int i = 0; i < MAX_SAMPLES; i++) {
        if (float(i) >= u_quality.y) break;
        random_sample = mod(u_quality.x * u_quality.y + float(i), 4096.0);
        random_step = 0.0;
        vec3 path = trace_path(direction, mode, ray_speed, pixel_angle);
        // Comparisons with NaN are false, so this also discards them.
        if (path.r >= 0.0 && path.g >= 0.0 && path.b >= 0.0) light += min(path, vec3(1000.0));
    }
    light *= u_sky_color.w / u_quality.y;
    if (u_quality.x > 0.5) {
        vec3 previous = texture2D(u_previous, gl_FragCoord.xy / u_render.xy).rgb;
        light = mix(previous, light, 1.0 / (u_quality.x + 1.0));
    }
    gl_FragColor = vec4(rounded(light, 7.0), 1.0);
#endif
}
