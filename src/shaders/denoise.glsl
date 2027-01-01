// Cleans the light that bounces at random, which `advanced.glsl` leaves apart from the details of
// the image. Based on the spatiotemporal variance-guided filter of C. Schied et al. (2017).
// PASS is defined before this file:
//   0   estimates the noise of each pixel
//   1   averages each pixel with others that are `u_filter.z` pixels away, if they belong to the
//       same surface and the difference between them can be noise
//   2   puts the image together
precision highp float;

// Size of the image and separation between the pixels to average.
uniform vec4 u_filter;
// Light without noise, and distance to what a sharp mirror shows.
uniform sampler2D u_direct;
// Noisy light, without the color of the surface. Before the filter, it comes with the number of
// frames it is the average of, and then with its variance.
uniform sampler2D u_diffuse;
uniform sampler2D u_mirror;
// Normal, distance, and object plus 0.9 times its roughness.
uniform sampler2D u_guide;
// Color of the surface for each kind of light, and root mean square of the brightness.
uniform sampler2D u_diffuse_tint;
uniform sampler2D u_mirror_tint;

float brightness(vec3 light) {
    return dot(light, vec3(0.2126, 0.7152, 0.0722));
}

vec3 unfolded_normal(vec2 folded) {
    vec3 normal = vec3(folded, 1.0 - abs(folded.x) - abs(folded.y));
    float excess = max(-normal.z, 0.0);
    normal.x += normal.x >= 0.0 ? -excess : excess;
    normal.y += normal.y >= 0.0 ? -excess : excess;
    return normalize(normal);
}

vec2 uv_of(vec2 pixel) {
    return pixel / u_filter.xy;
}

bool is_inside(vec2 pixel) {
    return pixel.x > 0.0 && pixel.y > 0.0 && pixel.x < u_filter.x && pixel.y < u_filter.y;
}

// How much the distance changes from a pixel to the next one on the same surface.
float slope_along(float depth, float object, vec2 side) {
    float smallest = 1.0e9;
    for (int i = 0; i < 2; i++) {
        vec4 other = texture2D(u_guide, uv_of(gl_FragCoord.xy + (i == 0 ? side : -side)));
        if (floor(other.w) == object) smallest = min(smallest, abs(other.z - depth));
    }
    return smallest > 1.0e8 ? 0.0 : smallest;
}

// Whether another pixel shows a similar part of the same surface, from 0 to 1.
float similarity(vec4 guide, vec3 normal, vec2 slope, vec4 other, vec2 offset) {
    if (floor(other.w) != floor(guide.w)) return 0.0;
    float facing = max(dot(normal, unfolded_normal(other.xy)), 0.0);
    float expected = dot(slope, abs(offset)) + 0.002 * guide.z;
    return pow(facing, 48.0) * exp(-abs(other.z - guide.z) / expected);
}

void main() {
    vec2 uv = uv_of(gl_FragCoord.xy);
#if PASS == 2
    gl_FragColor = vec4(texture2D(u_direct, uv).rgb
        + texture2D(u_diffuse, uv).rgb * texture2D(u_diffuse_tint, uv).rgb
        + texture2D(u_mirror, uv).rgb * texture2D(u_mirror_tint, uv).rgb, 1.0);
#else
    vec4 guide = texture2D(u_guide, uv);
    vec4 diffuse = texture2D(u_diffuse, uv);
    vec4 mirror = texture2D(u_mirror, uv);
    if (guide.w < 0.5) {
        gl_FragData[0] = vec4(diffuse.rgb, 0.0);
        gl_FragData[1] = vec4(mirror.rgb, 0.0);
        return;
    }
    float object = floor(guide.w);
    vec3 normal = unfolded_normal(guide.xy);
    vec2 slope = vec2(slope_along(guide.z, object, vec2(1.0, 0.0)),
                      slope_along(guide.z, object, vec2(0.0, 1.0)));
#if PASS == 0
    vec2 frames = vec2(diffuse.a, mirror.a);
    vec2 means = vec2(brightness(diffuse.rgb), brightness(mirror.rgb));
    vec2 squares = vec2(texture2D(u_diffuse_tint, uv).a, texture2D(u_mirror_tint, uv).a);
    squares *= squares;
    if (min(frames.x, frames.y) < 4.0) {
        // Too few frames to compare them. Compare with the pixels around instead.
        vec2 near_means = vec2(0.0);
        vec2 near_squares = vec2(0.0);
        float total = 0.0;
        for (int y = -2; y <= 2; y++) {
            for (int x = -2; x <= 2; x++) {
                vec2 offset = vec2(float(x), float(y));
                vec2 pixel = gl_FragCoord.xy + offset;
                if ((x == 0 && y == 0) || !is_inside(pixel)) continue;
                vec2 at = uv_of(pixel);
                float weight = similarity(guide, normal, slope, texture2D(u_guide, at), offset);
                near_means += weight * vec2(brightness(texture2D(u_diffuse, at).rgb),
                                            brightness(texture2D(u_mirror, at).rgb));
                vec2 root = vec2(texture2D(u_diffuse_tint, at).a, texture2D(u_mirror_tint, at).a);
                near_squares += weight * root * root;
                total += weight;
            }
        }
        if (total > 1.0) {
            near_means /= total;
            near_squares /= total;
            // A pixel much brighter than all of those around would leave a pattern of dots.
            vec2 limit = near_means + 8.0 * sqrt(max(near_squares - near_means * near_means, 0.0));
            vec2 excess = max(means / max(limit, 1.0e-5), 1.0);
            if (frames.x < 4.0) {
                diffuse.rgb /= excess.x;
                means.x = near_means.x;
                squares.x = near_squares.x;
            }
            if (frames.y < 4.0) {
                mirror.rgb /= excess.y;
                means.y = near_means.y;
                squares.y = near_squares.y;
            }
        } else {
            // Without similar pixels, all that is known is that the light is very noisy.
            if (frames.x < 4.0) squares.x += 4.0 * means.x * means.x;
            if (frames.y < 4.0) squares.y += 4.0 * means.y * means.y;
        }
    }
    vec2 variance = max(squares - means * means, 0.0) / max(frames, 1.0);
    gl_FragData[0] = vec4(diffuse.rgb, variance.x);
    gl_FragData[1] = vec4(mirror.rgb, variance.y);
#else
    float separation = u_filter.z;
    float roughness = fract(guide.w) / 0.9;
    float reflected_depth = texture2D(u_direct, uv).a;
    bool is_sharp = reflected_depth > 0.0;
    // What is reflected is only blurred as much as the surface does it.
    bool has_mirror = separation <= (is_sharp ? 4.0 : exp2(roughness * 10.0));

    // The variance is an estimate, and noisy too.
    vec2 variance = vec2(0.0);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 at = uv_of(gl_FragCoord.xy + vec2(float(x), float(y)));
            float weight = (x == 0 ? 0.5 : 0.25) * (y == 0 ? 0.5 : 0.25);
            variance += weight * vec2(texture2D(u_diffuse, at).a, texture2D(u_mirror, at).a);
        }
    }
    vec2 means = vec2(brightness(diffuse.rgb), brightness(mirror.rgb));
    // Dark pixels may be the ones that did not find the light, so the noise of both matters.
    // Otherwise they would reject the bright ones, and the image would get darker.
    vec2 minimum = 1.0e-3 * means + 1.0e-5;
    vec2 totals = vec2(1.0);
    for (int y = -2; y <= 2; y++) {
        for (int x = -2; x <= 2; x++) {
            vec2 offset = vec2(float(x), float(y)) * separation;
            vec2 pixel = gl_FragCoord.xy + offset;
            if ((x == 0 && y == 0) || !is_inside(pixel)) continue;
            vec2 at = uv_of(pixel);
            vec4 other = texture2D(u_guide, at);
            if (floor(other.w) != object) continue;
            // A B3 spline, with 1 at the center.
            float near = (x == 0 ? 1.0 : x == 1 || x == -1 ? 0.6667 : 0.1667)
                * (y == 0 ? 1.0 : y == 1 || y == -1 ? 0.6667 : 0.1667)
                * similarity(guide, normal, slope, other, offset);
            vec4 light = texture2D(u_diffuse, at);
            float weight = near * exp(-abs(brightness(light.rgb) - means.x)
                / (4.0 * sqrt(max(variance.x, light.a)) + minimum.x));
            diffuse += light * vec4(vec3(weight), weight * weight);
            totals.x += weight;
            if (!has_mirror) continue;
            light = texture2D(u_mirror, at);
            weight = near * exp(-abs(brightness(light.rgb) - means.y)
                / (4.0 * sqrt(max(variance.y, light.a)) + minimum.y));
            if (is_sharp) {
                float depth = texture2D(u_direct, at).a;
                weight *= exp(-abs(depth - reflected_depth)
                    / (0.01 * reflected_depth * separation));
            }
            mirror += light * vec4(vec3(weight), weight * weight);
            totals.y += weight;
        }
    }
    gl_FragData[0] = diffuse / vec4(vec3(totals.x), totals.x * totals.x);
    gl_FragData[1] = mirror / vec4(vec3(totals.y), totals.y * totals.y);
#endif
#endif
}
