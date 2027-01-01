void main() {
    vec3 direction = normalize(u_ray_plane.xyz + u_step_x.xyz * floor(gl_FragCoord.x)
        + u_step_y.xyz * floor(gl_FragCoord.y));
    float mode = u_render.z;
    float ray_speed = mode > 2.5 ? u_render.w : u_ray.x;
    RayData ray = ray_from_camera_frame(u_camera.xyz, u_camera.w, direction, mode, ray_speed);
    float distance_scale = is_instantaneous(mode) ? 1.0 : abs(ray_speed);
    Hit hit = trace(ray, mode, distance_scale, false);
    vec3 pixel_color;
    if (hit.color_distance.w < 0.0) {
        // The sky is at rest in the world frame, so only the camera velocity shifts it.
        float doppler = doppler_factor(ray.time_step, direction, -u_camera_velocity.xyz,
                                       mode, ray_speed);
        pixel_color = sky_color(ray.direction, doppler);
    } else {
        float doppler = doppler_factor(hit.time_step, direction,
                                       hit.velocity - u_camera_velocity.xyz, mode, ray_speed);
        float sunlight = sunlight_factor(hit.velocity, u_sun.xyz, mode, ray_speed);
        pixel_color = doppler_shift(hit.color_distance.rgb, doppler, sunlight, u_sun.w,
                                    u_ray.w, u_camera_velocity.w);
    }
    gl_FragColor = vec4(max(pixel_color, vec3(0.0)), 1.0);
}
