use crate::bvh::quantize;
use crate::math::{Camera, PhysicsMode, Vec3};
use crate::scene::{MeshObject, SceneObject, MAX_SCENE_OBJECTS};
use crate::spectrum::{
    DopplerMode, SpectrumTable, Sun, TEXTURE_HEIGHT, TEXTURE_WIDTH, WHITE_TEMPERATURE,
};
use macroquad::prelude::*;
use macroquad::window::miniquad::{ShaderSource, UniformDesc, UniformType};
use serde::{Deserialize, Serialize};

const _: [(); MAX_SCENE_OBJECTS] = [(); 32];
const MESH_DATA_WIDTH: usize = 1024;
const MAX_MESH_DATA_BYTES: usize = 64 * 1024 * 1024;
const TEXELS_PER_NODE: usize = 5;
const TEXELS_PER_TRIANGLE: usize = 6;

const VERTEX_GLSL: &str = r#"#version 100
attribute vec3 position;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
}"#;

const FRAGMENT_GLSL: &str = r#"#version 100
precision highp float;
precision highp int;
uniform vec4 u_camera;
uniform vec4 u_camera_velocity;
uniform vec4 u_sky_color;
uniform vec4 u_ray_plane;
uniform vec4 u_step_x;
uniform vec4 u_step_y;
uniform vec4 u_render;
uniform vec4 u_ray;
uniform vec4 u_a[32];
uniform vec4 u_b[32];
uniform vec4 u_c[32];
uniform vec4 u_d[32];
uniform vec4 u_e[32];
uniform vec4 u_f[32];
uniform sampler2D u_mesh_data;
uniform sampler2D u_spectrum;
uniform vec4 u_mesh_info;
uniform vec4 u_sun;
const float PI = 3.14159265358979323846;

struct RayData {
    vec3 origin;
    float time;
    vec3 displacement;
    float time_step;
    vec3 direction;
};

vec3 rotate_z(vec3 value, float sine, float cosine) {
    return vec3(cosine * value.x - sine * value.y,
                sine * value.x + cosine * value.y,
                value.z);
}

vec3 rotate_x(vec3 value, float sine, float cosine) {
    return vec3(value.x,
                cosine * value.y - sine * value.z,
                sine * value.y + cosine * value.z);
}

// `anchor` is the coordinate along the velocity of the point the object contracts around, which
// is at its configured place at t = 0.
RayData transform_ray(RayData ray, vec3 velocity, vec3 pivot,
                      float sin_z, float cos_z, float sin_x, float cos_x,
                      float anchor, float mode, float c) {
    if (mode < 0.5 || (mode > 0.5 && mode < 1.5)) {
        ray.origin -= velocity * ray.time;
        ray.displacement += velocity * ray.time_step;
    } else {
        float speed = length(velocity);
        if (speed > 1.0e-10 && speed < c) {
            vec3 axis = velocity / speed;
            float beta = speed / c;
            float gamma = inversesqrt(1.0 - beta * beta);
            vec3 old_origin = ray.origin;
            float old_time = ray.time;
            ray.origin = old_origin + axis * ((gamma - 1.0) * (dot(old_origin, axis) - anchor))
                         - velocity * (gamma * old_time);
            ray.time = gamma * (old_time - dot(velocity, old_origin) / (c * c));
            vec3 old_displacement = ray.displacement;
            ray.displacement = old_displacement
                + axis * ((gamma - 1.0) * dot(old_displacement, axis))
                + velocity * (gamma * ray.time_step);
            ray.time_step = gamma * (ray.time_step
                + dot(velocity, old_displacement) / (c * c));
        }
    }

    ray.origin = rotate_x(rotate_z(ray.origin - pivot, sin_z, cos_z), sin_x, cos_x) + pivot;
    ray.displacement = rotate_x(rotate_z(ray.displacement, sin_z, cos_z), sin_x, cos_x);
    ray.direction = normalize(ray.displacement);
    return ray;
}

RayData transform_camera_velocity(RayData ray, vec3 camera_velocity, float mode, float c) {
    if (mode > 0.5 && mode < 1.5) {
        ray.displacement -= camera_velocity * ray.time_step;
    } else if (mode > 1.5) {
        vec3 velocity = -camera_velocity;
        float speed = length(velocity);
        if (speed > 1.0e-10 && speed < c) {
            vec3 axis = velocity / speed;
            float beta = speed / c;
            float gamma = inversesqrt(1.0 - beta * beta);
            vec3 old_displacement = ray.displacement;
            ray.displacement = old_displacement
                + axis * ((gamma - 1.0) * dot(old_displacement, axis))
                + velocity * (gamma * ray.time_step);
            ray.time_step = gamma * (ray.time_step
                + dot(velocity, old_displacement) / (c * c));
        }
    }
    ray.direction = normalize(ray.displacement);
    return ray;
}

vec3 basis_u(vec3 normal) {
    if (length(cross(normal, vec3(0.0, 0.0, 1.0))) <= 1.0e-10) {
        return vec3(1.0, 0.0, 0.0);
    }
    return normalize(cross(normal, vec3(0.0, 0.0, 1.0)));
}

vec4 no_hit() {
    return vec4(0.0, 0.0, 0.0, -1.0);
}

vec4 hit_sphere(RayData ray, vec4 shape, vec3 object_color, float distance_scale) {
    vec3 delta = ray.origin - shape.xyz;
    float a = dot(ray.displacement, ray.displacement);
    if (a <= 1.1920929e-7) return no_hit();
    // Solving around the closest approach avoids cancellation for small or distant spheres.
    float closest_approach = -dot(ray.displacement, delta) / a;
    vec3 offset = delta + ray.displacement * closest_approach;
    float remainder = shape.w * shape.w - dot(offset, offset);
    if (remainder < 0.0) return no_hit();
    float root = sqrt(remainder / a);
    float t1 = closest_approach - root;
    float t2 = closest_approach + root;
    float parameter = t1 > 0.0 ? t1 : (t2 > 0.0 ? t2 : -1.0);
    if (parameter <= 0.0) return no_hit();
    vec3 normal = normalize(ray.origin + ray.displacement * parameter - shape.xyz);
    float theta = acos(clamp(normal.z, -1.0, 1.0));
    float phi = atan(normal.y, normal.x);
    float projection = dot(normal, ray.direction);
    float lighting = sqrt((projection * projection + 0.1) / 1.1);
    float checker = sin(6.0 * theta) * cos(6.0 * phi) > 0.0 ? 1.0 : 0.6;
    return vec4(object_color * lighting * checker, parameter * distance_scale);
}

vec4 hit_plane(RayData ray, vec4 shape, vec3 object_color, float distance_scale) {
    vec3 normal = normalize(shape.xyz);
    float displacement_normal = dot(ray.displacement, normal);
    if (abs(displacement_normal) <= 1.1920929e-7) return no_hit();
    float parameter = (shape.w - dot(ray.origin, normal)) / displacement_normal;
    if (parameter <= 0.0) return no_hit();
    vec3 position = ray.origin + ray.displacement * parameter;
    vec3 e2 = basis_u(normal);
    vec3 e3 = normalize(cross(e2, normal));
    float pattern = cos(2.0 * PI * dot(position, e2))
                 * sin(2.0 * PI * dot(position, e3)) > 0.0 ? 0.66 : 1.0;
    float denominator = dot(ray.direction, normal);
    float lighting = sqrt((denominator * denominator + 0.1) / 1.1);
    return vec4(object_color * pattern * lighting, parameter * distance_scale);
}

vec4 hit_rectangle(RayData ray, vec4 position_width, vec4 normal_height,
                   vec3 object_color, float distance_scale) {
    vec3 normal = normalize(normal_height.xyz);
    float displacement_normal = dot(ray.displacement, normal);
    if (abs(displacement_normal) <= 1.1920929e-7) return no_hit();
    float parameter = dot(position_width.xyz - ray.origin, normal) / displacement_normal;
    if (parameter <= 0.0) return no_hit();
    vec3 position = ray.origin + ray.displacement * parameter;
    vec3 e2 = basis_u(normal);
    vec3 e3 = normalize(cross(e2, normal));
    vec3 relative = position - position_width.xyz;
    float pu = dot(relative, e2);
    float pv = dot(relative, e3);
    if (abs(pu) > position_width.w * 0.5 || abs(pv) > normal_height.w * 0.5) {
        return no_hit();
    }
    float scale = 2.0 * PI * 4.0 / position_width.w;
    float pattern = cos(scale * pu) * sin(scale * pv) > 0.0 ? 0.66 : 1.0;
    float denominator = dot(ray.direction, normal);
    float lighting = sqrt((denominator * denominator + 0.1) / 1.1);
    return vec4(object_color * pattern * lighting, parameter * distance_scale);
}

vec4 hit_triangle(RayData ray, vec3 a, vec3 b, vec3 c, vec3 object_color, float distance_scale) {
    vec3 edge1 = b - a;
    vec3 edge2 = c - a;
    vec3 p = cross(ray.displacement, edge2);
    float determinant = dot(edge1, p);
    if (abs(determinant) <= 1.0e-20) return no_hit();
    float inverse = 1.0 / determinant;
    vec3 from_a = ray.origin - a;
    float u = dot(from_a, p) * inverse;
    if (u < 0.0 || u > 1.0) return no_hit();
    vec3 q = cross(from_a, edge1);
    float v = dot(ray.displacement, q) * inverse;
    if (v < 0.0 || u + v > 1.0) return no_hit();
    float parameter = dot(edge2, q) * inverse;
    if (parameter <= 0.0) return no_hit();
    vec3 normal = normalize(cross(edge1, edge2));
    float projection = dot(normal, ray.direction);
    float lighting = sqrt((projection * projection + 0.1) / 1.1);
    return vec4(object_color * lighting, parameter * distance_scale);
}

vec2 mesh_data_uv(float texel_index) {
    float width = u_mesh_info.x;
    return vec2(
        (mod(texel_index, width) + 0.5) / width,
        (floor(texel_index / width) + 0.5) / u_mesh_info.y
    );
}

vec4 mesh_bytes(float texel_index) {
    return floor(texture2D(u_mesh_data, mesh_data_uv(texel_index)) * 255.0 + 0.5);
}

vec2 mesh_coordinates(vec4 bytes) {
    return (bytes.rb * 256.0 + bytes.ga) / 32767.5 - 1.0;
}

float mesh_index(vec4 bytes) {
    return bytes.r * 65536.0 + bytes.g * 256.0 + bytes.b;
}

vec3 mesh_vertex(float texel) {
    return vec3(mesh_coordinates(mesh_bytes(texel)), mesh_coordinates(mesh_bytes(texel + 1.0)).x);
}

vec4 nearer(vec4 current, vec4 candidate) {
    return candidate.w >= 0.0 && (current.w < 0.0 || candidate.w < current.w)
        ? candidate : current;
}

bool hits_box(RayData ray, vec3 inverse_displacement, vec3 minimum, vec3 maximum, float limit) {
    vec3 first = (minimum - ray.origin) * inverse_displacement;
    vec3 second = (maximum - ray.origin) * inverse_displacement;
    vec3 entries = min(first, second);
    vec3 exits = max(first, second);
    float entry = max(max(entries.x, entries.y), entries.z);
    float leave = min(min(exits.x, exits.y), exits.z);
    return leave > 0.0 && entry <= leave && (limit < 0.0 || entry < limit);
}

float safe_inverse(float value) {
    return 1.0 / (abs(value) > 1.0e-12 ? value : 1.0e-12);
}

// Stackless traversal: nodes are in depth-first order and store where to continue on a miss.
vec4 hit_mesh(RayData ray, vec4 mesh_range, vec3 object_color, float distance_scale, vec4 closest) {
    vec3 inverse_displacement = vec3(safe_inverse(ray.displacement.x),
                                     safe_inverse(ray.displacement.y),
                                     safe_inverse(ray.displacement.z));
    float node = 0.0;
    for (int visited = 0; float(visited) < mesh_range.y; visited++) {
        if (node >= mesh_range.y) break;
        float texel = mesh_range.x + node * 5.0;
        vec2 bounds_a = mesh_coordinates(mesh_bytes(texel));
        vec2 bounds_b = mesh_coordinates(mesh_bytes(texel + 1.0));
        vec2 bounds_c = mesh_coordinates(mesh_bytes(texel + 2.0));
        if (!hits_box(ray, inverse_displacement, vec3(bounds_a, bounds_b.x),
                      vec3(bounds_b.y, bounds_c), closest.w / distance_scale)) {
            node = mesh_index(mesh_bytes(texel + 3.0));
            continue;
        }
        vec4 leaf = mesh_bytes(texel + 4.0);
        float triangle = mesh_range.z + mesh_index(leaf) * 6.0;
        for (int i = 0; i < 4; i++) {
            if (float(i) >= leaf.a) break;
            vec4 candidate = hit_triangle(ray, mesh_vertex(triangle),
                mesh_vertex(triangle + 2.0), mesh_vertex(triangle + 4.0),
                object_color, distance_scale);
            if (candidate.w >= 0.0 && (closest.w < 0.0 || candidate.w < closest.w)) {
                vec3 material = vec3(mesh_bytes(triangle + 1.0).ba, mesh_bytes(triangle + 3.0).b);
                closest = vec4(candidate.rgb * material / 255.0, candidate.w);
            }
            triangle += 6.0;
        }
        node += 1.0;
    }
    return closest;
}

// Both axes of the spectral table are spaced evenly in log2; see spectrum.rs.
vec4 spectrum_cell(float column, vec2 cell) {
    vec2 texel = vec2(cell.x * 10.0 + column * 2.0, cell.y);
    vec4 first = texture2D(u_spectrum, (texel + 0.5) / vec2(1610.0, 193.0));
    vec4 second = texture2D(u_spectrum, (texel + vec2(1.5, 0.5)) / vec2(1610.0, 193.0));
    vec4 high = floor(vec4(first.rb, second.rb) * 255.0 + 0.5);
    vec4 low = floor(vec4(first.ga, second.ga) * 255.0 + 0.5);
    return (high * 256.0 + low) / 65535.0 * vec4(10.0, 10.0, 10.0, 80.0)
        - vec4(2.0, 2.0, 2.0, 64.0);
}

// `ratios` are the shift from surface to camera and the light temperature over 6500 K.
vec4 spectrum_column(float column, vec2 ratios) {
    vec2 position = clamp((log2(ratios) + 4.0) * 16.0, vec2(0.0), vec2(160.0, 192.0));
    vec2 cell = min(floor(position), vec2(159.0, 191.0));
    vec2 part = position - cell;
    return mix(
        mix(spectrum_cell(column, cell),
            spectrum_cell(column, cell + vec2(1.0, 0.0)), part.x),
        mix(spectrum_cell(column, cell + vec2(0.0, 1.0)),
            spectrum_cell(column, cell + vec2(1.0, 1.0)), part.x),
        part.y);
}

vec3 linear_from_display(vec3 color) {
    vec3 value = clamp(color, 0.0, 1.0);
    return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}

// Colors outside the sRGB gamut are desaturated and overexposed ones are dimmed.
vec3 display_from_linear(vec3 color) {
    float brightness = max(dot(color, vec3(0.2126, 0.7152, 0.0722)), 0.0);
    float lowest = min(min(color.r, color.g), color.b);
    if (lowest < 0.0) {
        color = brightness + (color - brightness) * (brightness / (brightness - lowest));
    }
    color = clamp(color / max(max(color.r, color.g), max(color.b, 1.0)), 0.0, 1.0);
    return mix(color * 12.92, 1.055 * pow(max(color, 1.0e-6), vec3(1.0 / 2.4)) - 0.055,
               step(vec3(0.0031308), color));
}

// Surface lit by the sun and seen by the camera. `doppler` is the shift from surface to camera,
// `sunlight` the shift from sun to surface, and `sun_ratio` the sun temperature over 6500 K.
vec3 doppler_shift(vec3 color, float doppler, float sunlight, float sun_ratio, float style,
                   float exposure) {
    if (style < 0.5) return color;
    vec3 paint = linear_from_display(color);
    vec2 ratios = vec2(doppler, sun_ratio * sunlight * doppler);
    vec3 shifted = spectrum_column(0.0, ratios).rgb * paint.r
        + spectrum_column(1.0, ratios).rgb * paint.g
        + spectrum_column(2.0, ratios).rgb * paint.b
        + spectrum_column(3.0, ratios).rgb * max(max(paint.r, paint.g), paint.b);
    if (style > 1.5) {
        // The surface sees the sun as a hotter disk that aberration makes sunlight^2 smaller.
        float brightness = spectrum_column(4.0, ratios).w
            - spectrum_column(4.0, vec2(1.0, sun_ratio)).w;
        shifted *= exposure * exp(brightness) / (sunlight * sunlight);
    }
    return display_from_linear(shifted);
}

// A star is a blackbody, so shifting its light is the same as changing its temperature.
vec3 star_light(float temperature, float brightness, float doppler, float style, float exposure) {
    float rest_ratio = temperature / 6500.0;
    vec4 rest = spectrum_column(4.0, vec2(1.0, rest_ratio));
    vec4 seen = style < 0.5 ? rest : spectrum_column(4.0, vec2(1.0, rest_ratio * doppler));
    float gain = style < 1.5 ? 1.0 : exposure * exp(seen.w - rest.w);
    gain *= linear_from_display(vec3(brightness)).r / max(max(rest.r, rest.g), rest.b);
    return display_from_linear(seen.rgb * gain);
}

float star_hash(vec2 value) {
    value = fract(value * vec2(123.34, 456.21));
    value += dot(value, value + 34.345);
    return fract(value.x * value.y);
}

vec3 star_in_cell(vec2 cell, vec3 direction, float doppler, float style, float exposure) {
    if (cell.y < 0.0 || cell.y > 127.0 || star_hash(cell) > 0.08) return vec3(0.0);

    vec2 center = 0.1 + 0.8 * vec2(
        star_hash(cell + vec2(17.0, 31.0)),
        star_hash(cell + vec2(53.0, 91.0))
    );
    float star_z = 2.0 * ((cell.y + center.y) / 128.0) - 1.0;
    float star_longitude = 2.0 * PI * ((cell.x + center.x) / 256.0 - 0.5);
    float star_radial = sqrt(max(0.0, 1.0 - star_z * star_z));
    vec3 star_direction = vec3(
        star_radial * cos(star_longitude),
        star_radial * sin(star_longitude),
        star_z
    );
    // The chord equals the angle for such small stars and, unlike acos, keeps its precision.
    float angular_distance = length(direction - star_direction);
    float radius = mix(0.0015, 0.0060, star_hash(cell + vec2(19.0, 47.0)));
    float intensity = 1.0 - smoothstep(radius * 0.25, radius, angular_distance);
    if (intensity <= 0.0) return vec3(0.0);
    float brightness = intensity * mix(0.45, 1.0, star_hash(cell + vec2(101.0, 7.0)));
    // From 3200 K to 12000 K, evenly in inverse temperature.
    float temperature = 1.0 / mix(1.0 / 12000.0, 1.0 / 3200.0,
                                  star_hash(cell + vec2(71.0, 13.0)));
    return star_light(temperature, brightness, doppler, style, exposure);
}

vec3 procedural_sky(vec3 direction, float doppler, float style, float exposure) {
    float longitude = atan(direction.y, direction.x);
    float sky_z = clamp(direction.z, -1.0, 1.0);
    // Uniform longitude/z cells have equal solid angle because dOmega = dLongitude * dz.
    vec2 uv = vec2(longitude / (2.0 * PI) + 0.5, sky_z * 0.5 + 0.5);
    vec2 cell = floor(uv * vec2(256.0, 128.0));
    // Stars can overflow their cell, so the neighbors are evaluated too.
    vec3 color = vec3(0.0);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 neighbor = vec2(mod(cell.x + float(x) + 256.0, 256.0), cell.y + float(y));
            color = max(color, star_in_cell(neighbor, direction, doppler, style, exposure));
        }
    }
    return color;
}

// Frequency of the sunlight received by a moving surface over the emitted one. The sun is at rest
// in the world frame.
float sunlight_factor(vec3 velocity, vec3 sun_direction, float mode, float ray_speed) {
    float approach = 1.0 + dot(velocity, sun_direction) / ray_speed;
    if (mode > 2.5) return approach * inversesqrt(1.0 - dot(velocity, velocity) / (ray_speed * ray_speed));
    if (mode > 0.5 && mode < 1.5) return max(abs(approach), 1.0e-3);
    return 1.0;
}

// Observed over emitted frequency. The camera ray advances one unit of time per parameter, so in
// Lorentz mode the ratio is the inverse of the time step in the emitter frame.
float doppler_factor(float emitter_time_step, vec3 direction, vec3 relative_velocity,
                     float mode, float ray_speed) {
    if (mode > 2.5) return 1.0 / emitter_time_step;
    if (mode > 0.5 && mode < 1.5) {
        return 1.0 / max(abs(1.0 + dot(direction, relative_velocity) / ray_speed), 1.0e-6);
    }
    return 1.0;
}

void main() {
    float x = floor(gl_FragCoord.x);
    float y = floor(gl_FragCoord.y);
    vec3 direction = normalize(u_ray_plane.xyz
        + u_step_x.xyz * x + u_step_y.xyz * y);
    float mode = u_render.z;
    float ray_speed = mode > 2.5 ? u_render.w : u_ray.x;
    RayData ray;
    ray.origin = u_camera.xyz;
    ray.time = u_camera.w;
    ray.direction = direction;
    ray.time_step = (mode < 0.5 || (mode > 1.5 && mode < 2.5)) ? 0.0 : 1.0;
    ray.displacement = direction * ((mode < 0.5 || (mode > 1.5 && mode < 2.5))
        ? 1.0 : ray_speed);
    ray = transform_camera_velocity(ray, u_camera_velocity.xyz, mode, u_render.w);
    float distance_scale = (mode < 0.5 || (mode > 1.5 && mode < 2.5))
        ? 1.0 : abs(ray_speed);
    vec4 closest = no_hit();
    float doppler = 1.0;
    float sunlight = 1.0;
    for (int i = 0; i < 32; i++) {
        if (float(i) >= u_ray.y) break;
        vec4 a = u_a[i];
        vec4 b = u_b[i];
        vec4 c = u_c[i];
        vec4 d = u_d[i];
        vec4 e = u_e[i];
        vec4 f = u_f[i];
        float kind = f.y;
        RayData object_input_ray = ray;
        object_input_ray.time += f.z;
        RayData object_ray = transform_ray(object_input_ray, d.xyz, c.xyz, d.w, c.w,
                                           f.x, e.w, f.w, mode, u_render.w);
        vec4 candidate = no_hit();
        if (kind < 1.5) {
            candidate = hit_sphere(object_ray, a, e.xyz, distance_scale);
        } else if (kind < 2.5) {
            candidate = hit_plane(object_ray, a, e.xyz, distance_scale);
        } else if (kind < 3.5) {
            candidate = hit_rectangle(object_ray, a, b, e.xyz, distance_scale);
        } else if (kind < 4.5) {
            float sx = b.x;
            float sy = b.y;
            float sz = b.z;
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(-sx * 0.5, 0.0, 0.0), sy),
                vec4(1.0, 0.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(0.0, -sy * 0.5, 0.0), sx),
                vec4(0.0, 1.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(0.0, 0.0, -sz * 0.5), sx),
                vec4(0.0, 0.0, 1.0, sy), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(sx * 0.5, 0.0, 0.0), sy),
                vec4(1.0, 0.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(0.0, sy * 0.5, 0.0), sx),
                vec4(0.0, 1.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                vec4(a.xyz + vec3(0.0, 0.0, sz * 0.5), sx),
                vec4(0.0, 0.0, 1.0, sy), e.xyz, distance_scale));
        } else {
            float scale = max(a.w, 1.0e-6);
            RayData mesh_ray = object_ray;
            mesh_ray.origin = (object_ray.origin - a.xyz) / scale;
            mesh_ray.displacement = object_ray.displacement / scale;
            mesh_ray.direction = normalize(mesh_ray.displacement);
            candidate = hit_mesh(mesh_ray, b, e.xyz, distance_scale, closest);
        }
        if (candidate.w >= 0.0 && (closest.w < 0.0 || candidate.w < closest.w)) {
            closest = candidate;
            doppler = doppler_factor(object_ray.time_step, direction,
                                     d.xyz - u_camera_velocity.xyz, mode, ray_speed);
            sunlight = sunlight_factor(d.xyz, u_sun.xyz, mode, ray_speed);
        }
    }
    vec3 pixel_color = max(doppler_shift(closest.rgb, doppler, sunlight, u_sun.w,
                                         u_ray.w, u_camera_velocity.w), vec3(0.0));
    if (closest.w < 0.0) {
        // The sky is at rest in the world frame, so only the camera velocity shifts it.
        doppler = doppler_factor(ray.time_step, direction, -u_camera_velocity.xyz,
                                 mode, ray_speed);
        if (u_ray.z > 1.5) {
            // Seen in white light, so that at rest it keeps the chosen color under any sun.
            pixel_color = doppler_shift(u_sky_color.rgb, doppler, 1.0, 1.0,
                                        u_ray.w, u_camera_velocity.w);
        } else {
            pixel_color = procedural_sky(ray.direction, doppler, u_ray.w,
                                         u_camera_velocity.w);
        }
    }
    gl_FragColor = vec4(pixel_color, 1.0);
}"#;

/// Uniforms uploaded to the shader. macroquad sets its own matrices.
fn uniform_layout() -> Vec<UniformDesc> {
    let scalar = |name: &str| UniformDesc::new(name, UniformType::Float4);
    let array = |name: &str| UniformDesc::array(scalar(name), MAX_SCENE_OBJECTS);
    vec![
        scalar("u_camera"),
        scalar("u_camera_velocity"),
        scalar("u_sky_color"),
        scalar("u_ray_plane"),
        scalar("u_step_x"),
        scalar("u_step_y"),
        scalar("u_render"),
        scalar("u_ray"),
        array("u_a"),
        array("u_b"),
        array("u_c"),
        array("u_d"),
        array("u_e"),
        array("u_f"),
        scalar("u_mesh_info"),
        scalar("u_sun"),
    ]
}

pub struct GpuRenderer {
    material: Material,
    mesh_data: Texture2D,
    /// The material only keeps the id of its textures, so dropping this would free the table.
    _spectrum: Texture2D,
    mesh_data_width: u16,
    mesh_data_height: u16,
    /// Geometry currently stored in `mesh_data`, in packing order.
    uploaded_meshes: Vec<u64>,
    target: RenderTarget,
    width: usize,
    height: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkyboxMode {
    Stars,
    Solid,
}

/// Display options that do not change the ray geometry.
#[derive(Clone, Copy)]
pub struct Appearance {
    pub skybox_mode: SkyboxMode,
    pub skybox_color: Vec3,
    pub doppler_mode: DopplerMode,
    /// Light that surfaces reflect; it only matters while the Doppler shift is enabled.
    pub sun: Sun,
    /// Linear gain applied when beaming is enabled.
    pub exposure: f64,
}

fn doppler_code(mode: DopplerMode) -> f32 {
    match mode {
        DopplerMode::Off => 0.0,
        DopplerMode::Color => 1.0,
        DopplerMode::ColorAndBeaming => 2.0,
    }
}

impl SkyboxMode {
    fn code(self) -> f32 {
        match self {
            Self::Stars => 1.0,
            Self::Solid => 2.0,
        }
    }
}

impl GpuRenderer {
    pub fn new(width: usize, height: usize) -> Result<Self, macroquad::Error> {
        let mesh_data = Texture2D::from_rgba8(1, 1, &[0; 4]);
        mesh_data.set_filter(FilterMode::Nearest);
        let material = load_material(
            ShaderSource::Glsl {
                vertex: VERTEX_GLSL,
                fragment: FRAGMENT_GLSL,
            },
            MaterialParams {
                uniforms: uniform_layout(),
                textures: vec!["u_mesh_data".to_owned(), "u_spectrum".to_owned()],
                ..Default::default()
            },
        )?;
        material.set_texture("u_mesh_data", mesh_data.clone());
        let spectrum = Texture2D::from_rgba8(
            TEXTURE_WIDTH,
            TEXTURE_HEIGHT,
            &SpectrumTable::new().encode(),
        );
        spectrum.set_filter(FilterMode::Nearest);
        material.set_texture("u_spectrum", spectrum.clone());
        let target = render_target(width as u32, height as u32);
        target.texture.set_filter(FilterMode::Nearest);
        Ok(Self {
            material,
            mesh_data,
            _spectrum: spectrum,
            mesh_data_width: 1,
            mesh_data_height: 1,
            uploaded_meshes: Vec::new(),
            target,
            width,
            height,
        })
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.target = render_target(width as u32, height as u32);
        self.target.texture.set_filter(FilterMode::Nearest);
    }

    pub fn render<'a>(
        &mut self,
        camera: &Camera,
        objects: impl IntoIterator<Item = &'a SceneObject>,
        mode: PhysicsMode,
        light_speed: f64,
        ray_speed: f64,
        time: f64,
        compensate_center_delay: bool,
        camera_velocity: Vec3,
        appearance: Appearance,
    ) {
        let (position, ray_plane, step_x, step_y) = camera.gpu_ray_parameters();
        let (a, b, c, d, e, f, object_count, meshes) = pack_scene(
            objects,
            mode,
            light_speed,
            position,
            time,
            ray_speed,
            compensate_center_delay,
        );
        let mesh_ids: Vec<u64> = meshes.iter().map(|mesh| mesh.geometry_id).collect();
        if !meshes.is_empty() && mesh_ids != self.uploaded_meshes {
            self.upload_meshes(&meshes);
            self.uploaded_meshes = mesh_ids;
        }
        self.material.set_uniform(
            "u_camera",
            vec4(
                position.x as f32,
                position.y as f32,
                position.z as f32,
                time as f32,
            ),
        );
        self.material.set_uniform(
            "u_camera_velocity",
            vec4(
                camera_velocity.x as f32,
                camera_velocity.y as f32,
                camera_velocity.z as f32,
                appearance.exposure as f32,
            ),
        );
        self.material.set_uniform(
            "u_ray_plane",
            vec4(
                ray_plane.x as f32,
                ray_plane.y as f32,
                ray_plane.z as f32,
                0.0,
            ),
        );
        self.material.set_uniform(
            "u_step_x",
            vec4(step_x.x as f32, step_x.y as f32, step_x.z as f32, 0.0),
        );
        self.material.set_uniform(
            "u_step_y",
            vec4(step_y.x as f32, step_y.y as f32, step_y.z as f32, 0.0),
        );
        self.material.set_uniform(
            "u_render",
            vec4(
                self.width as f32,
                self.height as f32,
                mode_code(mode),
                light_speed as f32,
            ),
        );
        self.material.set_uniform(
            "u_ray",
            vec4(
                ray_speed as f32,
                object_count as f32,
                appearance.skybox_mode.code(),
                doppler_code(appearance.doppler_mode),
            ),
        );
        self.material.set_uniform(
            "u_sky_color",
            vec4(
                appearance.skybox_color.x as f32,
                appearance.skybox_color.y as f32,
                appearance.skybox_color.z as f32,
                1.0,
            ),
        );
        self.material.set_uniform(
            "u_sun",
            gpu_vec4(
                appearance.sun.direction.x,
                appearance.sun.direction.y,
                appearance.sun.direction.z,
                appearance.sun.temperature / WHITE_TEMPERATURE,
            ),
        );
        self.material.set_uniform(
            "u_mesh_info",
            vec4(
                self.mesh_data_width as f32,
                self.mesh_data_height as f32,
                0.0,
                0.0,
            ),
        );
        self.material.set_uniform_array("u_a", &a);
        self.material.set_uniform_array("u_b", &b);
        self.material.set_uniform_array("u_c", &c);
        self.material.set_uniform_array("u_d", &d);
        self.material.set_uniform_array("u_e", &e);
        self.material.set_uniform_array("u_f", &f);

        let mut target_camera =
            Camera2D::from_display_rect(Rect::new(0.0, 0.0, self.width as f32, self.height as f32));
        target_camera.render_target = Some(self.target.clone());
        target_camera.viewport = Some((0, 0, self.width as i32, self.height as i32));
        set_camera(&target_camera);
        clear_background(BLACK);
        gl_use_material(&self.material);
        draw_rectangle(0.0, 0.0, self.width as f32, self.height as f32, WHITE);
        gl_use_default_material();
        set_default_camera();
    }

    fn upload_meshes(&mut self, meshes: &[&MeshObject]) {
        let texel_count = meshes.iter().map(|mesh| mesh_texel_count(mesh)).sum();
        let (width, height) = mesh_data_dimensions(texel_count)
            .expect("OBJ scene exceeds the GPU mesh texture capacity");
        let bytes = encode_mesh_data(meshes, width, height);
        if width == self.mesh_data_width && height == self.mesh_data_height {
            self.mesh_data
                .update_from_bytes(width as u32, height as u32, &bytes);
            return;
        }
        self.mesh_data = Texture2D::from_rgba8(width, height, &bytes);
        self.mesh_data.set_filter(FilterMode::Nearest);
        self.material
            .set_texture("u_mesh_data", self.mesh_data.clone());
        self.mesh_data_width = width;
        self.mesh_data_height = height;
    }

    /// Draws the last image over an area of the window.
    pub fn draw(&self, area: Rect) {
        // Averaging texels antialiases a supersampled image; upscaled pixels stay sharp.
        self.target
            .texture
            .set_filter(if self.width as f32 > area.w {
                FilterMode::Linear
            } else {
                FilterMode::Nearest
            });
        draw_texture_ex(
            &self.target.texture,
            area.x,
            area.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(area.size()),
                // OpenGL stores render targets from bottom to top.
                flip_y: true,
                ..Default::default()
            },
        );
    }
}

fn mode_code(mode: PhysicsMode) -> f32 {
    match mode {
        PhysicsMode::Instantaneous => 0.0,
        PhysicsMode::Galilean => 1.0,
        PhysicsMode::RelativisticInstantaneous => 2.0,
        PhysicsMode::Relativistic => 3.0,
    }
}

fn gpu_vec4(x: f64, y: f64, z: f64, w: f64) -> Vec4 {
    vec4(x as f32, y as f32, z as f32, w as f32)
}

fn pack_scene<'a>(
    objects: impl IntoIterator<Item = &'a SceneObject>,
    mode: PhysicsMode,
    light_speed: f64,
    camera_position: Vec3,
    time: f64,
    ray_speed: f64,
    compensate_center_delay: bool,
) -> (
    Vec<Vec4>,
    Vec<Vec4>,
    Vec<Vec4>,
    Vec<Vec4>,
    Vec<Vec4>,
    Vec<Vec4>,
    usize,
    Vec<&'a MeshObject>,
) {
    let mut a = vec![vec4(0.0, 0.0, 0.0, 0.0); MAX_SCENE_OBJECTS];
    let mut b = a.clone();
    let mut c = a.clone();
    let mut d = a.clone();
    let mut e = a.clone();
    let mut f = a.clone();
    let mut meshes = Vec::new();
    let mut mesh_texels = 0;
    let mut object_count = 0;
    for object in objects
        .into_iter()
        .filter(|object| object.is_valid_for_mode(mode, light_speed))
    {
        assert!(
            object_count < MAX_SCENE_OBJECTS,
            "GPU scene supports at most {MAX_SCENE_OBJECTS} objects"
        );
        let index = object_count;
        object_count += 1;
        let (shape, second, pivot, velocity, color, omega1, omega2, kind) = match object {
            SceneObject::Sphere(sphere) => (
                gpu_vec4(
                    sphere.position.x,
                    sphere.position.y,
                    sphere.position.z,
                    sphere.radius,
                ),
                vec4(0.0, 0.0, 0.0, 0.0),
                sphere.position,
                sphere.speed,
                sphere.color,
                sphere.omega1,
                sphere.omega2,
                1.0,
            ),
            SceneObject::Plane(plane) => (
                gpu_vec4(
                    plane.normal.x,
                    plane.normal.y,
                    plane.normal.z,
                    plane.constant,
                ),
                vec4(0.0, 0.0, 0.0, 0.0),
                plane.rotation_position,
                plane.speed,
                plane.color,
                plane.omega1,
                plane.omega2,
                2.0,
            ),
            SceneObject::Rectangle(rectangle) => (
                gpu_vec4(
                    rectangle.position.x,
                    rectangle.position.y,
                    rectangle.position.z,
                    rectangle.width,
                ),
                gpu_vec4(
                    rectangle.normal.x,
                    rectangle.normal.y,
                    rectangle.normal.z,
                    rectangle.height,
                ),
                rectangle.rotation_position,
                rectangle.speed,
                rectangle.color,
                rectangle.omega1,
                rectangle.omega2,
                3.0,
            ),
            SceneObject::Cube(cube) => (
                gpu_vec4(cube.position.x, cube.position.y, cube.position.z, 0.0),
                gpu_vec4(cube.size.x, cube.size.y, cube.size.z, 0.0),
                cube.position,
                cube.speed,
                cube.color,
                cube.theta,
                cube.phi,
                4.0,
            ),
            SceneObject::Mesh(mesh) => {
                let first_node = mesh_texels;
                let first_triangle = first_node + mesh.nodes.len() * TEXELS_PER_NODE;
                mesh_texels += mesh_texel_count(mesh);
                meshes.push(mesh);
                (
                    gpu_vec4(
                        mesh.position.x,
                        mesh.position.y,
                        mesh.position.z,
                        mesh.scale,
                    ),
                    vec4(
                        first_node as f32,
                        mesh.nodes.len() as f32,
                        first_triangle as f32,
                        0.0,
                    ),
                    mesh.position,
                    mesh.speed,
                    mesh.color,
                    mesh.omega1,
                    mesh.omega2,
                    5.0,
                )
            }
        };
        a[index] = shape;
        b[index] = second;
        c[index] = gpu_vec4(pivot.x, pivot.y, pivot.z, (-omega1).cos());
        d[index] = gpu_vec4(velocity.x, velocity.y, velocity.z, (-omega1).sin());
        e[index] = gpu_vec4(color.x, color.y, color.z, (-omega2).cos());
        let center_delay = if compensate_center_delay && !mode.is_instantaneous() {
            object
                .center_at_time(mode, light_speed, time)
                .map(|center| (center - camera_position).norm() / ray_speed.abs().max(1.0e-10))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        f[index] = vec4(
            (-omega2).sin() as f32,
            kind as f32,
            center_delay as f32,
            object.anchor().dot(velocity.normalized()) as f32,
        );
    }
    (a, b, c, d, e, f, object_count, meshes)
}

/// Texels a mesh occupies in the shared data texture: its hierarchy followed by its triangles.
pub fn mesh_texel_count(mesh: &MeshObject) -> usize {
    mesh.nodes.len() * TEXELS_PER_NODE + mesh.triangles.len() * TEXELS_PER_TRIANGLE
}

pub fn mesh_data_dimensions(texel_count: usize) -> Result<(u16, u16), String> {
    if texel_count == 0 {
        return Ok((1, 1));
    }
    let height = texel_count.div_ceil(MESH_DATA_WIDTH);
    let byte_count = MESH_DATA_WIDTH
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "OBJ mesh data size overflow".to_owned())?;
    if height > u16::MAX as usize || byte_count > MAX_MESH_DATA_BYTES {
        return Err(format!(
            "OBJ mesh data exceeds GPU storage capacity ({} MiB)",
            MAX_MESH_DATA_BYTES / (1024 * 1024)
        ));
    }
    Ok((MESH_DATA_WIDTH as u16, height as u16))
}

fn encode_mesh_data(meshes: &[&MeshObject], width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
    for mesh in meshes {
        for node in &mesh.nodes {
            for bound in node.minimum.iter().chain(&node.maximum) {
                bytes.extend(bound.to_be_bytes());
            }
            // Indices use the low 24 bits; the mesh storage limit keeps them well below that.
            bytes.extend(&node.skip.to_be_bytes()[1..]);
            bytes.push(0);
            bytes.extend(&node.first_triangle.to_be_bytes()[1..]);
            bytes.push(node.triangle_count);
        }
        for triangle in &mesh.triangles {
            // Each vertex leaves two bytes free, which hold the material color.
            let [red, green, blue, _] = triangle.color.clamp_color();
            for (vertex, material) in [
                (triangle.a, [red, green]),
                (triangle.b, [blue, 0]),
                (triangle.c, [0, 0]),
            ] {
                for component in [vertex.x, vertex.y, vertex.z] {
                    bytes.extend(quantize(component).to_be_bytes());
                }
                bytes.extend(material);
            }
        }
    }
    bytes.resize(width as usize * height as usize * 4, 0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::{
        encode_mesh_data, mesh_data_dimensions, mesh_texel_count, mode_code, pack_scene,
        uniform_layout, SkyboxMode, FRAGMENT_GLSL,
    };
    use crate::math::{Camera, PhysicsMode, Vec3, C};
    use crate::scene::{
        Cube, MeshObject, MeshTriangle, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS,
    };
    use macroquad::prelude::{vec3, vec4};

    #[test]
    fn uploaded_uniforms_match_the_ones_the_shader_declares() {
        let mut declared: Vec<_> = FRAGMENT_GLSL
            .lines()
            .filter_map(|line| line.strip_prefix("uniform vec4 "))
            .map(|rest| rest.split([';', '[']).next().unwrap())
            .collect();
        let layout = uniform_layout();
        let mut uploaded: Vec<_> = layout.iter().map(|uniform| uniform.name.as_str()).collect();
        declared.sort_unstable();
        uploaded.sort_unstable();
        assert_eq!(declared, uploaded);
    }

    #[test]
    fn physics_modes_have_stable_shader_codes() {
        assert_eq!(mode_code(PhysicsMode::Instantaneous), 0.0);
        assert_eq!(mode_code(PhysicsMode::Galilean), 1.0);
        assert_eq!(mode_code(PhysicsMode::RelativisticInstantaneous), 2.0);
        assert_eq!(mode_code(PhysicsMode::Relativistic), 3.0);
    }

    #[test]
    fn skybox_modes_have_distinct_shader_codes() {
        assert_eq!(SkyboxMode::Stars.code(), 1.0);
        assert_eq!(SkyboxMode::Solid.code(), 2.0);
    }

    #[test]
    fn mesh_texture_storage_accepts_more_than_256_triangles() {
        let (width, height) = mesh_data_dimensions(257 * 6).unwrap();
        assert_eq!(width, 1024);
        assert!(height > 1);
        assert!(mesh_data_dimensions(10_000 * 6).is_ok());
        assert!(mesh_data_dimensions(usize::MAX).is_err());
    }

    #[test]
    fn procedural_star_grid_cells_have_uniform_solid_angle() {
        let solid_angle_for_row = |row: usize| {
            let z_min = -1.0 + 2.0 * row as f64 / 128.0;
            let z_max = -1.0 + 2.0 * (row + 1) as f64 / 128.0;
            (2.0 * std::f64::consts::PI / 256.0) * (z_max - z_min)
        };
        let expected = 4.0 * std::f64::consts::PI / (256.0 * 128.0);

        for row in [0, 1, 31, 63, 95, 126, 127] {
            assert!((solid_angle_for_row(row) - expected).abs() < 1.0e-14);
        }
    }

    #[test]
    fn camera_uniforms_reconstruct_the_cpu_ray_for_fragment_coordinates() {
        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, 0.0, 0.0),
            0.0,
            120.0,
            240,
            560.0 / 240.0,
        );
        let (position, plane, step_x, step_y) = camera.gpu_ray_parameters();
        for (x, y) in [(0, 0), (279, 119), (559, 239)] {
            let direction = (plane + step_x * x as f64 + step_y * y as f64).normalized();
            let cpu_ray = camera.ray(x, y, -1.0, C);
            assert!((position - cpu_ray.origin.spatial()).norm() < 1.0e-10);
            assert!((direction - cpu_ray.direction).norm() < 1.0e-10);
        }
    }

    #[test]
    fn scene_packing_preserves_each_supported_geometry_and_type() {
        let objects = vec![
            SceneObject::Sphere(Sphere::new(
                Vec3::new(1.0, 2.0, 3.0),
                4.0,
                0.25,
                -0.5,
                Vec3::new(0.1, 0.2, 0.3),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Plane(Plane::new(
                Vec3::new(0.0, 0.0, 1.0),
                -2.0,
                Vec3::new(3.0, 2.0, 1.0),
                0.25,
                -0.5,
                Vec3::new(0.1, 0.2, 0.3),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Rectangle(Rectangle::new(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.0, 0.0, 1.0),
                4.0,
                5.0,
                Vec3::default(),
                0.25,
                -0.5,
                Vec3::default(),
                Vec3::new(0.4, 0.5, 0.6),
            )),
            SceneObject::Cube(Cube::new(
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(0.1, 0.2, 0.3),
                0.25,
                -0.5,
                Vec3::new(4.0, 5.0, 6.0),
                Vec3::new(0.4, 0.5, 0.6),
            )),
        ];
        let (a, b, c, d, e, f, object_count, _) = pack_scene(
            &objects,
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        );

        assert_eq!(a[0], vec4(1.0, 2.0, 3.0, 4.0));
        assert_eq!(a[1], vec4(0.0, 0.0, 1.0, -2.0));
        assert_eq!(a[2].w, 4.0);
        assert_eq!(b[2].w, 5.0);
        assert_eq!(b[3], vec4(4.0, 5.0, 6.0, 0.0));
        assert_eq!(c[0].truncate(), vec3(1.0, 2.0, 3.0));
        assert_eq!(d[0].truncate(), vec3(0.1, 0.2, 0.3));
        assert_eq!(e[0].truncate(), vec3(0.4, 0.5, 0.6));
        assert_eq!(
            f.iter().take(4).map(|item| item.y).collect::<Vec<_>>(),
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(a.len(), MAX_SCENE_OBJECTS);
        assert_eq!(object_count, objects.len());
    }

    #[test]
    fn obj_mesh_triangle_is_stored_in_gpu_arrays() {
        let mesh = MeshObject::from_triangles(
            "single-triangle".to_owned(),
            Vec3::new(4.0, 0.0, 1.0),
            vec![MeshTriangle {
                a: Vec3::new(-1.0, -1.0, 0.0),
                b: Vec3::new(1.0, -1.0, 0.0),
                c: Vec3::new(0.0, 1.0, 0.0),
                color: Vec3::new(1.0, 0.2, 0.6),
            }],
            Vec3::new(0.7, 0.8, 0.9),
        )
        .unwrap();
        let objects = [SceneObject::Mesh(mesh)];
        let packed = pack_scene(
            &objects,
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        );

        assert_eq!(packed.0[0].w, 1.0);
        assert_eq!(packed.1[0], vec4(0.0, 1.0, 5.0, 0.0));
        assert!((packed.7[0].triangles[0].a - Vec3::new(-1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.7[0].triangles[0].b - Vec3::new(1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.7[0].triangles[0].c - Vec3::new(0.0, 1.0, 0.0)).norm() < 1.0e-10);
    }

    #[test]
    fn mesh_texture_stores_nodes_before_triangles() {
        let mesh = MeshObject::from_triangles(
            "single-triangle".to_owned(),
            Vec3::default(),
            vec![MeshTriangle {
                a: Vec3::new(-1.0, -1.0, 0.0),
                b: Vec3::new(1.0, -1.0, 0.0),
                c: Vec3::new(0.0, 1.0, 0.0),
                color: Vec3::new(1.0, 0.2, 0.6),
            }],
            Vec3::default(),
        )
        .unwrap();
        assert_eq!(mesh_texel_count(&mesh), 11);
        let bytes = encode_mesh_data(&[&mesh], 1024, 1);

        assert_eq!(bytes.len(), 4096);
        assert_eq!(bytes[..4], [0, 0, 0, 0]);
        assert_eq!(bytes[12..20], [0, 0, 1, 0, 0, 0, 0, 1]);
        // Second vertex: x = 1, y = -1.
        assert_eq!(bytes[28..32], [255, 255, 0, 0]);
        assert_eq!(bytes[26..28], [255, 51]);
        assert_eq!(bytes[34..36], [153, 0]);
    }

    #[test]
    fn superluminal_objects_are_omitted_from_lorentz_scene_packing() {
        let objects = [SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(2.0 * C, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ))];

        let galilean_count = pack_scene(
            &objects,
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        )
        .6;
        let lorentz_count = pack_scene(
            &objects,
            PhysicsMode::Relativistic,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        )
        .6;

        assert_eq!(galilean_count, 1);
        assert_eq!(lorentz_count, 0);
    }

    #[test]
    fn finite_mode_packs_center_delay_only_when_enabled() {
        let objects = [SceneObject::Sphere(Sphere::new(
            Vec3::new(5.0, 0.0, 0.0),
            1.0,
            0.0,
            0.0,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ))];
        let enabled = pack_scene(
            &objects,
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            2.0,
            5.0,
            true,
        );
        let disabled = pack_scene(
            &objects,
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            2.0,
            5.0,
            false,
        );
        let instantaneous = pack_scene(
            &objects,
            PhysicsMode::Instantaneous,
            C,
            Vec3::default(),
            2.0,
            5.0,
            true,
        );
        let lorentz = pack_scene(
            &objects,
            PhysicsMode::Relativistic,
            C,
            Vec3::default(),
            2.0,
            C,
            true,
        );

        assert!((enabled.5[0].z - 1.4).abs() < 1.0e-6);
        assert_eq!(disabled.5[0].z, 0.0);
        assert_eq!(instantaneous.5[0].z, 0.0);
        assert!((lorentz.5[0].z - 1.4).abs() < 1.0e-6);
        assert_eq!(lorentz.5[0].w, 5.0);
    }
}
