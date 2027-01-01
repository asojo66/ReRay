#version 100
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
vec4 hit_mesh(RayData ray, vec4 mesh_range, vec3 object_color, float distance_scale, vec4 closest,
              out float triangle_hit) {
    triangle_hit = -1.0;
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
                triangle_hit = triangle;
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

// Display color of the sky, which is at rest in the world frame.
vec3 sky_color(vec3 direction, float doppler) {
    if (u_ray.z > 1.5) {
        // Seen in white light, so that at rest it keeps the chosen color under any sun.
        return doppler_shift(u_sky_color.rgb, doppler, 1.0, 1.0, u_ray.w, u_camera_velocity.w);
    }
    return procedural_sky(direction, doppler, u_ray.w, u_camera_velocity.w);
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

bool is_instantaneous(float mode) {
    return mode < 0.5 || (mode > 1.5 && mode < 2.5);
}

// Ray seen by the camera in `direction`, in world coordinates. `origin` and `time` are where it
// starts, and parameters count camera time (or distance, with instantaneous light).
RayData ray_from_camera_frame(vec3 origin, float time, vec3 direction, float mode, float ray_speed) {
    RayData ray;
    ray.origin = origin;
    ray.time = time;
    ray.direction = direction;
    ray.time_step = is_instantaneous(mode) ? 0.0 : 1.0;
    ray.displacement = direction * (is_instantaneous(mode) ? 1.0 : ray_speed);
    return transform_camera_velocity(ray, u_camera_velocity.xyz, mode, u_render.w);
}

struct Hit {
    // Display color with the basic shading, and distance, which is negative without a hit.
    vec4 color_distance;
    float object;
    // First texel of the triangle, for meshes.
    float triangle;
    // Object time per ray parameter, and velocity of the object.
    float time_step;
    vec3 velocity;
};

// Nearest object along a ray in world coordinates, or any of them if that is enough.
Hit trace(RayData ray, float mode, float distance_scale, bool any_hit) {
    Hit hit;
    hit.color_distance = no_hit();
    hit.object = -1.0;
    hit.triangle = -1.0;
    hit.time_step = 1.0;
    hit.velocity = vec3(0.0);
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
        float triangle = -1.0;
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
            candidate = hit_mesh(mesh_ray, b, e.xyz, distance_scale, hit.color_distance, triangle);
        }
        if (candidate.w >= 0.0 && (hit.color_distance.w < 0.0
                                   || candidate.w < hit.color_distance.w)) {
            hit.color_distance = candidate;
            hit.object = float(i);
            hit.triangle = triangle;
            hit.time_step = object_ray.time_step;
            hit.velocity = d.xyz;
            if (any_hit) break;
        }
    }
    return hit;
}
