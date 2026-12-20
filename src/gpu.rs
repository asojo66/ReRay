use crate::math::{Camera, PhysicsMode, Vec3};
use crate::scene::{MeshTriangle, SceneObject, MAX_SCENE_OBJECTS};
use macroquad::prelude::*;
use macroquad::window::miniquad::{graphics::Backend, ShaderSource, UniformDesc, UniformType};

const _: [(); MAX_SCENE_OBJECTS] = [(); 32];
const MESH_DATA_WIDTH: usize = 1024;
const MAX_MESH_DATA_BYTES: usize = 64 * 1024 * 1024;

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
uniform vec4 u_mesh_info;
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

RayData transform_ray(RayData ray, vec3 velocity, vec3 pivot,
                      float sin_z, float cos_z, float sin_x, float cos_x,
                      float mode, float c) {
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
            ray.origin = old_origin + axis * ((gamma - 1.0) * dot(old_origin, axis))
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
    float b = 2.0 * dot(ray.displacement, delta);
    float c = dot(delta, delta) - shape.w * shape.w;
    float discriminant = b * b - 4.0 * a * c;
    if (discriminant < 0.0) return no_hit();
    float root = sqrt(discriminant);
    float t1 = (-b - root) / (2.0 * a);
    float t2 = (-b + root) / (2.0 * a);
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
    if (abs(determinant) <= 1.1920929e-7) return no_hit();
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

vec3 mesh_vertex(float vertex_index) {
    float texel = vertex_index * 2.0;
    vec4 xy = texture2D(u_mesh_data, mesh_data_uv(texel));
    vec4 z = texture2D(u_mesh_data, mesh_data_uv(texel + 1.0));
    float x = ((xy.r * 255.0 * 256.0 + xy.g * 255.0) / 65535.0) * 2.0 - 1.0;
    float y = ((xy.b * 255.0 * 256.0 + xy.a * 255.0) / 65535.0) * 2.0 - 1.0;
    float z_value = ((z.r * 255.0 * 256.0 + z.g * 255.0) / 65535.0) * 2.0 - 1.0;
    return vec3(x, y, z_value);
}

vec4 nearer(vec4 current, vec4 candidate) {
    return candidate.w >= 0.0 && (current.w < 0.0 || candidate.w < current.w)
        ? candidate : current;
}

float star_hash(vec2 value) {
    value = fract(value * vec2(123.34, 456.21));
    value += dot(value, value + 34.345);
    return fract(value.x * value.y);
}

vec3 procedural_sky(vec3 direction) {
    float longitude = atan(direction.y, direction.x);
    float sky_z = clamp(direction.z, -1.0, 1.0);
    // Uniform longitude/z cells have equal solid angle because dOmega = dLongitude * dz.
    vec2 uv = vec2(longitude / (2.0 * PI) + 0.5, sky_z * 0.5 + 0.5);
    vec2 grid = uv * vec2(256.0, 128.0);
    vec2 cell = floor(grid);
    if (star_hash(cell) > 0.08) return vec3(0.0);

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
    float angular_distance = acos(clamp(dot(normalize(direction), star_direction), -1.0, 1.0));
    float radius = mix(0.0015, 0.0060, star_hash(cell + vec2(19.0, 47.0)));
    float intensity = 1.0 - smoothstep(radius * 0.25, radius, angular_distance);
    float temperature = star_hash(cell + vec2(71.0, 13.0));
    vec3 color = mix(vec3(0.68, 0.82, 1.0), vec3(1.0, 0.78, 0.58), temperature);
    return color * intensity * mix(0.45, 1.0, star_hash(cell + vec2(101.0, 7.0)));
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
                                           f.x, e.w, mode, u_render.w);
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
            int triangle_start = int(b.x);
            for (int triangle = 0; float(triangle) < b.y; triangle++) {
                int triangle_index = triangle_start + triangle;
                candidate = nearer(candidate, hit_triangle(
                    mesh_ray,
                    mesh_vertex(float(triangle_index) * 3.0),
                    mesh_vertex(float(triangle_index) * 3.0 + 1.0),
                    mesh_vertex(float(triangle_index) * 3.0 + 2.0),
                    e.xyz,
                    distance_scale
                ));
            }
        }
        closest = nearer(closest, candidate);
    }
    vec3 pixel_color = max(closest.rgb, vec3(0.0));
    if (closest.w < 0.0) {
        pixel_color = u_ray.z > 1.5 ? u_sky_color.rgb : procedural_sky(ray.direction);
    }
    gl_FragColor = vec4(pixel_color, 1.0);
}"#;

const SHADER_METAL: &str = r#"
#include <metal_stdlib>
using namespace metal;

struct Vertex {
    float3 position [[attribute(0)]];
};
struct RasterizerData {
    float4 position [[position]];
};
struct Uniforms {
    float4x4 Model;
    float4x4 Projection;
    float4 _Time;
    float4 u_camera;
    float4 u_camera_velocity;
    float4 u_sky_color;
    float4 u_ray_plane;
    float4 u_step_x;
    float4 u_step_y;
    float4 u_render;
    float4 u_ray;
    float4 u_a[32];
    float4 u_b[32];
    float4 u_c[32];
    float4 u_d[32];
    float4 u_e[32];
    float4 u_f[32];
    float4 u_mesh_info;
};
vertex RasterizerData vertexShader(Vertex v [[stage_in]], constant Uniforms& u [[buffer(0)]]) {
    RasterizerData out;
    out.position = u.Projection * u.Model * float4(v.position, 1.0);
    return out;
}

struct RayData {
    float3 origin;
    float time;
    float3 displacement;
    float time_step;
    float3 direction;
};
struct HitData {
    float3 color;
    float distance;
};
constant float PI = 3.14159265358979323846;

float3 rotate_z(float3 value, float sine, float cosine) {
    return float3(cosine * value.x - sine * value.y,
                  sine * value.x + cosine * value.y, value.z);
}
float3 rotate_x(float3 value, float sine, float cosine) {
    return float3(value.x, cosine * value.y - sine * value.z,
                  sine * value.y + cosine * value.z);
}
RayData transform_ray(RayData ray, float3 velocity, float3 pivot,
                      float sin_z, float cos_z, float sin_x, float cos_x,
                      float mode, float c) {
    if (mode < 0.5 || (mode > 0.5 && mode < 1.5)) {
        ray.origin -= velocity * ray.time;
        ray.displacement += velocity * ray.time_step;
    } else {
        float speed = length(velocity);
        if (speed > 1.0e-10 && speed < c) {
            float3 axis = velocity / speed;
            float beta = speed / c;
            float gamma = rsqrt(1.0 - beta * beta);
            float3 old_origin = ray.origin;
            float old_time = ray.time;
            ray.origin = old_origin + axis * ((gamma - 1.0) * dot(old_origin, axis))
                         - velocity * (gamma * old_time);
            ray.time = gamma * (old_time - dot(velocity, old_origin) / (c * c));
            float3 old_displacement = ray.displacement;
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
RayData transform_camera_velocity(RayData ray, float3 camera_velocity, float mode, float c) {
    if (mode > 0.5 && mode < 1.5) {
        ray.displacement -= camera_velocity * ray.time_step;
    } else if (mode > 1.5) {
        float3 velocity = -camera_velocity;
        float speed = length(velocity);
        if (speed > 1.0e-10 && speed < c) {
            float3 axis = velocity / speed;
            float beta = speed / c;
            float gamma = rsqrt(1.0 - beta * beta);
            float3 old_displacement = ray.displacement;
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
float3 basis_u(float3 normal) {
    float3 cross_value = cross(normal, float3(0.0, 0.0, 1.0));
    return length(cross_value) <= 1.0e-10 ? float3(1.0, 0.0, 0.0) : normalize(cross_value);
}
HitData no_hit() {
    return HitData { float3(0.0), -1.0 };
}
HitData hit_sphere(RayData ray, float4 shape, float3 object_color, float distance_scale) {
    float3 delta = ray.origin - shape.xyz;
    float a = dot(ray.displacement, ray.displacement);
    if (a <= 1.1920929e-7) return no_hit();
    float b = 2.0 * dot(ray.displacement, delta);
    float c = dot(delta, delta) - shape.w * shape.w;
    float discriminant = b * b - 4.0 * a * c;
    if (discriminant < 0.0) return no_hit();
    float root = sqrt(discriminant);
    float t1 = (-b - root) / (2.0 * a);
    float t2 = (-b + root) / (2.0 * a);
    float parameter = t1 > 0.0 ? t1 : (t2 > 0.0 ? t2 : -1.0);
    if (parameter <= 0.0) return no_hit();
    float3 normal = normalize(ray.origin + ray.displacement * parameter - shape.xyz);
    float theta = acos(clamp(normal.z, -1.0, 1.0));
    float phi = atan2(normal.y, normal.x);
    float projection = dot(normal, ray.direction);
    float lighting = sqrt((projection * projection + 0.1) / 1.1);
    float checker = sin(6.0 * theta) * cos(6.0 * phi) > 0.0 ? 1.0 : 0.6;
    return HitData { object_color * lighting * checker, parameter * distance_scale };
}
HitData hit_plane(RayData ray, float4 shape, float3 object_color, float distance_scale) {
    float3 normal = normalize(shape.xyz);
    float dn = dot(ray.displacement, normal);
    if (abs(dn) <= 1.1920929e-7) return no_hit();
    float parameter = (shape.w - dot(ray.origin, normal)) / dn;
    if (parameter <= 0.0) return no_hit();
    float3 position = ray.origin + ray.displacement * parameter;
    float3 e2 = basis_u(normal);
    float3 e3 = normalize(cross(e2, normal));
    float pattern = cos(2.0 * PI * dot(position, e2))
                  * sin(2.0 * PI * dot(position, e3)) > 0.0 ? 0.66 : 1.0;
    float denominator = dot(ray.direction, normal);
    float lighting = sqrt((denominator * denominator + 0.1) / 1.1);
    return HitData { object_color * pattern * lighting, parameter * distance_scale };
}
HitData hit_rectangle(RayData ray, float4 position_width, float4 normal_height,
                      float3 object_color, float distance_scale) {
    float3 normal = normalize(normal_height.xyz);
    float dn = dot(ray.displacement, normal);
    if (abs(dn) <= 1.1920929e-7) return no_hit();
    float parameter = dot(position_width.xyz - ray.origin, normal) / dn;
    if (parameter <= 0.0) return no_hit();
    float3 position = ray.origin + ray.displacement * parameter;
    float3 e2 = basis_u(normal);
    float3 e3 = normalize(cross(e2, normal));
    float3 relative = position - position_width.xyz;
    float pu = dot(relative, e2);
    float pv = dot(relative, e3);
    if (abs(pu) > position_width.w * 0.5 || abs(pv) > normal_height.w * 0.5) return no_hit();
    float scale = 2.0 * PI * 4.0 / position_width.w;
    float pattern = cos(scale * pu) * sin(scale * pv) > 0.0 ? 0.66 : 1.0;
    float denominator = dot(ray.direction, normal);
    float lighting = sqrt((denominator * denominator + 0.1) / 1.1);
    return HitData { object_color * pattern * lighting, parameter * distance_scale };
}
HitData hit_triangle(RayData ray, float3 a, float3 b, float3 c,
                     float3 object_color, float distance_scale) {
    float3 edge1 = b - a;
    float3 edge2 = c - a;
    float3 p = cross(ray.displacement, edge2);
    float determinant = dot(edge1, p);
    if (abs(determinant) <= 1.1920929e-7) return no_hit();
    float inverse = 1.0 / determinant;
    float3 from_a = ray.origin - a;
    float u = dot(from_a, p) * inverse;
    if (u < 0.0 || u > 1.0) return no_hit();
    float3 q = cross(from_a, edge1);
    float v = dot(ray.displacement, q) * inverse;
    if (v < 0.0 || u + v > 1.0) return no_hit();
    float parameter = dot(edge2, q) * inverse;
    if (parameter <= 0.0) return no_hit();
    float3 normal = normalize(cross(edge1, edge2));
    float projection = dot(normal, ray.direction);
    float lighting = sqrt((projection * projection + 0.1) / 1.1);
    return HitData { object_color * lighting, parameter * distance_scale };
}
float2 mesh_data_uv(float texel_index, float2 dimensions) {
    return float2(
        (fmod(texel_index, dimensions.x) + 0.5) / dimensions.x,
        (floor(texel_index / dimensions.x) + 0.5) / dimensions.y
    );
}
float3 mesh_vertex(float vertex_index, texture2d<float> mesh_data,
                   sampler mesh_sampler, float2 dimensions) {
    float texel_index = vertex_index * 2.0;
    float4 xy = mesh_data.sample(mesh_sampler, mesh_data_uv(texel_index, dimensions));
    float4 z = mesh_data.sample(mesh_sampler, mesh_data_uv(texel_index + 1.0, dimensions));
    float x_value = ((xy.r * 255.0 * 256.0 + xy.g * 255.0) / 65535.0) * 2.0 - 1.0;
    float y_value = ((xy.b * 255.0 * 256.0 + xy.a * 255.0) / 65535.0) * 2.0 - 1.0;
    float z_value = ((z.r * 255.0 * 256.0 + z.g * 255.0) / 65535.0) * 2.0 - 1.0;
    return float3(x_value, y_value, z_value);
}
HitData nearer(HitData current, HitData candidate) {
    return candidate.distance >= 0.0
        && (current.distance < 0.0 || candidate.distance < current.distance)
        ? candidate : current;
}

float star_hash(float2 value) {
    value = fract(value * float2(123.34, 456.21));
    value += dot(value, value + 34.345);
    return fract(value.x * value.y);
}

float3 procedural_sky(float3 direction) {
    float longitude = atan2(direction.y, direction.x);
    float sky_z = clamp(direction.z, -1.0, 1.0);
    // Uniform longitude/z cells have equal solid angle because dOmega = dLongitude * dz.
    float2 uv = float2(longitude / (2.0 * PI) + 0.5, sky_z * 0.5 + 0.5);
    float2 grid = uv * float2(256.0, 128.0);
    float2 cell = floor(grid);
    if (star_hash(cell) > 0.08) return float3(0.0);

    float2 center = 0.1 + 0.8 * float2(
        star_hash(cell + float2(17.0, 31.0)),
        star_hash(cell + float2(53.0, 91.0))
    );
    float star_z = 2.0 * ((cell.y + center.y) / 128.0) - 1.0;
    float star_longitude = 2.0 * PI * ((cell.x + center.x) / 256.0 - 0.5);
    float star_radial = sqrt(max(0.0, 1.0 - star_z * star_z));
    float3 star_direction = float3(
        star_radial * cos(star_longitude),
        star_radial * sin(star_longitude),
        star_z
    );
    float angular_distance = acos(clamp(dot(normalize(direction), star_direction), -1.0, 1.0));
    float radius = mix(0.0015, 0.0060, star_hash(cell + float2(19.0, 47.0)));
    float intensity = 1.0 - smoothstep(radius * 0.25, radius, angular_distance);
    float temperature = star_hash(cell + float2(71.0, 13.0));
    float3 color = mix(float3(0.68, 0.82, 1.0), float3(1.0, 0.78, 0.58), temperature);
    return color * intensity * mix(0.45, 1.0, star_hash(cell + float2(101.0, 7.0)));
}

fragment float4 fragmentShader(RasterizerData in [[stage_in]], constant Uniforms& u [[buffer(0)]],
                               texture2d<float> u_mesh_data [[texture(0)]],
                               sampler u_mesh_sampler [[sampler(0)]]) {
    float x = floor(in.position.x);
    float y = u.u_render.y - 1.0 - floor(in.position.y);
    float3 direction = normalize(u.u_ray_plane.xyz + u.u_step_x.xyz * x + u.u_step_y.xyz * y);
    float mode = u.u_render.z;
    float ray_speed = mode > 2.5 ? u.u_render.w : u.u_ray.x;
    RayData ray;
    ray.origin = u.u_camera.xyz;
    ray.time = u.u_camera.w;
    ray.direction = direction;
    ray.time_step = (mode < 0.5 || (mode > 1.5 && mode < 2.5)) ? 0.0 : 1.0;
    ray.displacement = direction * ((mode < 0.5 || (mode > 1.5 && mode < 2.5))
        ? 1.0 : ray_speed);
    ray = transform_camera_velocity(ray, u.u_camera_velocity.xyz, mode, u.u_render.w);
    float distance_scale = (mode < 0.5 || (mode > 1.5 && mode < 2.5))
        ? 1.0 : abs(ray_speed);
    HitData closest = no_hit();
    for (int i = 0; i < 32; i++) {
        if (float(i) >= u.u_ray.y) break;
        float4 a = u.u_a[i];
        float4 b = u.u_b[i];
        float4 c = u.u_c[i];
        float4 d = u.u_d[i];
        float4 e = u.u_e[i];
        float4 f = u.u_f[i];
        RayData object_input_ray = ray;
        object_input_ray.time += f.z;
        RayData object_ray = transform_ray(object_input_ray, d.xyz, c.xyz, d.w, c.w, f.x, e.w, mode, u.u_render.w);
        HitData candidate = no_hit();
        if (f.y < 1.5) {
            candidate = hit_sphere(object_ray, a, e.xyz, distance_scale);
        } else if (f.y < 2.5) {
            candidate = hit_plane(object_ray, a, e.xyz, distance_scale);
        } else if (f.y < 3.5) {
            candidate = hit_rectangle(object_ray, a, b, e.xyz, distance_scale);
        } else if (f.y < 4.5) {
            float sx = b.x;
            float sy = b.y;
            float sz = b.z;
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(-sx * 0.5, 0.0, 0.0), sy),
                float4(1.0, 0.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(0.0, -sy * 0.5, 0.0), sx),
                float4(0.0, 1.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(0.0, 0.0, -sz * 0.5), sx),
                float4(0.0, 0.0, 1.0, sy), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(sx * 0.5, 0.0, 0.0), sy),
                float4(1.0, 0.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(0.0, sy * 0.5, 0.0), sx),
                float4(0.0, 1.0, 0.0, sz), e.xyz, distance_scale));
            candidate = nearer(candidate, hit_rectangle(object_ray,
                float4(a.xyz + float3(0.0, 0.0, sz * 0.5), sx),
                float4(0.0, 0.0, 1.0, sy), e.xyz, distance_scale));
        } else {
            float scale = max(a.w, 1.0e-6);
            RayData mesh_ray = object_ray;
            mesh_ray.origin = (object_ray.origin - a.xyz) / scale;
            mesh_ray.displacement = object_ray.displacement / scale;
            mesh_ray.direction = normalize(mesh_ray.displacement);
            int triangle_start = int(b.x);
            int triangle_end = triangle_start + int(b.y);
            float2 mesh_dimensions = u.u_mesh_info.xy;
            for (int triangle_index = triangle_start; triangle_index < triangle_end; triangle_index++) {
                candidate = nearer(candidate, hit_triangle(
                    mesh_ray,
                    mesh_vertex(float(triangle_index * 3), u_mesh_data, u_mesh_sampler, mesh_dimensions),
                    mesh_vertex(float(triangle_index * 3 + 1), u_mesh_data, u_mesh_sampler, mesh_dimensions),
                    mesh_vertex(float(triangle_index * 3 + 2), u_mesh_data, u_mesh_sampler, mesh_dimensions),
                    e.xyz,
                    distance_scale
                ));
            }
        }
        closest = nearer(closest, candidate);
    }
    float3 pixel_color = max(closest.color, float3(0.0));
    if (closest.distance < 0.0) {
        pixel_color = u.u_ray.z > 1.5 ? u.u_sky_color.rgb : procedural_sky(ray.direction);
    }
    return float4(pixel_color, 1.0);
}
"#;

pub struct GpuRenderer {
    material: Material,
    mesh_data: Texture2D,
    mesh_data_width: u16,
    mesh_data_height: u16,
    mesh_data_bytes: Vec<u8>,
    target: RenderTarget,
    width: usize,
    height: usize,
    flip_y: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyboxMode {
    Stars,
    Solid,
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
        let uniforms = vec![
            UniformDesc::new("u_camera", UniformType::Float4),
            UniformDesc::new("u_camera_velocity", UniformType::Float4),
            UniformDesc::new("u_sky_color", UniformType::Float4),
            UniformDesc::new("u_mesh_info", UniformType::Float4),
            UniformDesc::new("u_ray_plane", UniformType::Float4),
            UniformDesc::new("u_step_x", UniformType::Float4),
            UniformDesc::new("u_step_y", UniformType::Float4),
            UniformDesc::new("u_render", UniformType::Float4),
            UniformDesc::new("u_ray", UniformType::Float4),
            UniformDesc::array(
                UniformDesc::new("u_a", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
            UniformDesc::array(
                UniformDesc::new("u_b", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
            UniformDesc::array(
                UniformDesc::new("u_c", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
            UniformDesc::array(
                UniformDesc::new("u_d", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
            UniformDesc::array(
                UniformDesc::new("u_e", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
            UniformDesc::array(
                UniformDesc::new("u_f", UniformType::Float4),
                MAX_SCENE_OBJECTS,
            ),
        ];
        let backend = unsafe { get_internal_gl() }.quad_context.info().backend;
        let flip_y = backend == Backend::OpenGl;
        let shader = match backend {
            Backend::OpenGl => ShaderSource::Glsl {
                vertex: VERTEX_GLSL,
                fragment: FRAGMENT_GLSL,
            },
            Backend::Metal => ShaderSource::Msl {
                program: SHADER_METAL,
            },
        };
        let mesh_data_bytes = vec![0_u8; 4];
        let mesh_data = Texture2D::from_rgba8(1, 1, &mesh_data_bytes);
        mesh_data.set_filter(FilterMode::Nearest);
        let material = load_material(
            shader,
            MaterialParams {
                uniforms,
                textures: vec!["u_mesh_data".to_owned()],
                ..Default::default()
            },
        )?;
        material.set_texture("u_mesh_data", mesh_data.clone());
        let target = render_target(width as u32, height as u32);
        target.texture.set_filter(FilterMode::Nearest);
        Ok(Self {
            material,
            mesh_data,
            mesh_data_width: 1,
            mesh_data_height: 1,
            mesh_data_bytes,
            target,
            width,
            height,
            flip_y,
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

    pub fn render(
        &mut self,
        camera: &Camera,
        objects: &[SceneObject],
        mode: PhysicsMode,
        light_speed: f64,
        ray_speed: f64,
        time: f64,
        compensate_center_delay: bool,
        camera_velocity: Vec3,
        skybox_mode: SkyboxMode,
        skybox_color: Vec3,
    ) {
        let (position, ray_plane, step_x, step_y) = camera.gpu_ray_parameters();
        let (a, b, c, d, e, f, object_count, mesh_triangles) = pack_scene(
            objects,
            mode,
            light_speed,
            position,
            time,
            ray_speed,
            compensate_center_delay,
        );
        let (mesh_width, mesh_height) = mesh_data_dimensions(mesh_triangles.len())
            .expect("OBJ scene exceeds the GPU mesh texture capacity");
        let mesh_data_bytes = encode_mesh_data(&mesh_triangles, mesh_width, mesh_height);
        if mesh_width != self.mesh_data_width
            || mesh_height != self.mesh_data_height
            || mesh_data_bytes != self.mesh_data_bytes
        {
            if mesh_width == self.mesh_data_width && mesh_height == self.mesh_data_height {
                self.mesh_data.update_from_bytes(
                    mesh_width as u32,
                    mesh_height as u32,
                    &mesh_data_bytes,
                );
            } else {
                self.mesh_data = Texture2D::from_rgba8(mesh_width, mesh_height, &mesh_data_bytes);
                self.mesh_data.set_filter(FilterMode::Nearest);
                self.material
                    .set_texture("u_mesh_data", self.mesh_data.clone());
                self.mesh_data_width = mesh_width;
                self.mesh_data_height = mesh_height;
            }
            self.mesh_data_bytes = mesh_data_bytes;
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
                0.0,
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
                skybox_mode.code(),
                0.0,
            ),
        );
        self.material.set_uniform(
            "u_sky_color",
            vec4(
                skybox_color.x as f32,
                skybox_color.y as f32,
                skybox_color.z as f32,
                1.0,
            ),
        );
        self.material.set_uniform(
            "u_mesh_info",
            vec4(
                mesh_width as f32,
                mesh_height as f32,
                mesh_triangles.len() as f32,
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

    pub fn draw(&self, width: f32, height: f32) {
        draw_texture_ex(
            &self.target.texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(width, height)),
                flip_y: self.flip_y,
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

fn pack_scene(
    objects: &[SceneObject],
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
    Vec<MeshTriangle>,
) {
    assert!(
        objects.len() <= MAX_SCENE_OBJECTS,
        "GPU scene supports at most {MAX_SCENE_OBJECTS} objects"
    );
    let mut a = vec![vec4(0.0, 0.0, 0.0, 0.0); MAX_SCENE_OBJECTS];
    let mut b = a.clone();
    let mut c = a.clone();
    let mut d = a.clone();
    let mut e = a.clone();
    let mut f = a.clone();
    let mut mesh_triangles = Vec::new();
    let mut object_count = 0;
    for object in objects
        .iter()
        .filter(|object| object.is_valid_for_mode(mode, light_speed))
    {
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
                let start = mesh_triangles.len();
                mesh_triangles.extend(mesh.triangles.iter().copied());
                (
                    gpu_vec4(
                        mesh.position.x,
                        mesh.position.y,
                        mesh.position.z,
                        mesh.scale,
                    ),
                    vec4(start as f32, mesh.triangles.len() as f32, 0.0, 0.0),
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
            0.0,
        );
    }
    (a, b, c, d, e, f, object_count, mesh_triangles)
}

pub fn mesh_data_dimensions(triangle_count: usize) -> Result<(u16, u16), String> {
    if triangle_count == 0 {
        return Ok((1, 1));
    }
    let texel_count = triangle_count
        .checked_mul(6)
        .ok_or_else(|| "OBJ mesh data size overflow".to_owned())?;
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

fn encode_mesh_data(triangles: &[MeshTriangle], width: u16, height: u16) -> Vec<u8> {
    let mut bytes = vec![0_u8; width as usize * height as usize * 4];
    for (triangle_index, triangle) in triangles.iter().enumerate() {
        for (vertex_index, vertex) in [triangle.a, triangle.b, triangle.c].into_iter().enumerate() {
            let quantize =
                |component: f64| ((component.clamp(-1.0, 1.0) + 1.0) * 32767.5).round() as u16;
            let x = quantize(vertex.x);
            let y = quantize(vertex.y);
            let z = quantize(vertex.z);
            let first_texel = triangle_index * 6 + vertex_index * 2;
            let first_offset = first_texel * 4;
            let second_offset = first_offset + 4;
            bytes[first_offset] = (x >> 8) as u8;
            bytes[first_offset + 1] = x as u8;
            bytes[first_offset + 2] = (y >> 8) as u8;
            bytes[first_offset + 3] = y as u8;
            bytes[second_offset] = (z >> 8) as u8;
            bytes[second_offset + 1] = z as u8;
            bytes[second_offset + 3] = 255;
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::{mesh_data_dimensions, mode_code, pack_scene, SkyboxMode};
    use crate::math::{Camera, PhysicsMode, Vec3, C};
    use crate::scene::{
        Cube, MeshObject, MeshTriangle, Plane, Rectangle, SceneObject, Sphere, MAX_SCENE_OBJECTS,
    };
    use macroquad::prelude::{vec3, vec4};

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
        let (width, height) = mesh_data_dimensions(257).unwrap();
        assert_eq!(width, 1024);
        assert!(height > 1);
        assert!(mesh_data_dimensions(10_000).is_ok());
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
            }],
            Vec3::new(0.7, 0.8, 0.9),
        )
        .unwrap();
        let packed = pack_scene(
            &[SceneObject::Mesh(mesh)],
            PhysicsMode::Galilean,
            C,
            Vec3::default(),
            0.0,
            C,
            false,
        );

        assert_eq!(packed.0[0].w, 1.0);
        assert_eq!(packed.1[0].x, 0.0);
        assert_eq!(packed.1[0].y, 1.0);
        assert!((packed.7[0].a - Vec3::new(-1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.7[0].b - Vec3::new(1.0, -1.0, 0.0)).norm() < 1.0e-10);
        assert!((packed.7[0].c - Vec3::new(0.0, 1.0, 0.0)).norm() < 1.0e-10);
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
        let gamma = 1.0 / (1.0_f64 - (1.0_f64 / C).powi(2)).sqrt();
        assert!((lorentz.5[0].z as f64 - (5.0 / gamma + 2.0) / C).abs() < 1.0e-6);
    }
}
