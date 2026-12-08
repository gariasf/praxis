// What the air between the camera and a surface does to its exposed
// luminance: the volume's slice at the surface's distance, fading to nothing
// at the camera from its nearest slice.
fn aerial_perspective(exposed: vec3<f32>, camera_relative_position: vec3<f32>) -> vec3<f32> {
    let clip = camera.view_proj * vec4<f32>(camera_relative_position, 1.0);
    let uv = clip.xy / clip.w * vec2<f32>(0.5, -0.5) + 0.5;
    let slice = length(camera_relative_position) / (AERIAL_RANGE_KM * 1000.0) * f32(AERIAL_SIZE);
    let aerial = textureSampleLevel(sky_aerial, sky_sampler, vec3<f32>(uv, slice / f32(AERIAL_SIZE)), 0.0);
    let reach = min(slice * 2.0, 1.0);
    return exposed * mix(1.0, aerial.a, reach) + aerial.rgb * reach;
}
