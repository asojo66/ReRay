uniform sampler2D u_image;

// Turns the average of linear light into display colors.
void main() {
    vec3 light = texture2D(u_image, gl_FragCoord.xy / u_render.xy).rgb;
    gl_FragColor = vec4(display_from_linear(light), 1.0);
}
