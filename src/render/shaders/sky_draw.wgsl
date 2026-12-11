// The sky where the lit pass drew no surface (ADR 0028): the sky-view table
// per pixel, with the sun's disc over it; and the air between each surface
// and the camera (A1).

struct SkyVertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) clip: vec2<f32>,
}

// One triangle over the target at depth 0, where depth was cleared to and
// stays wherever nothing was drawn (ADR 0015).
@vertex
fn vs_sky(@builtin(vertex_index) vertex_index: u32) -> SkyVertexOutput {
    let corner = vec2<f32>(f32((vertex_index << 1u) & 2u), f32(vertex_index & 2u)) * 2.0 - 1.0;
    return SkyVertexOutput(vec4<f32>(corner, 0.0, 1.0), corner);
}

// The sun disc toward `direction` through the atmosphere, cd/m².
fn sky_sun_disc(direction: vec3<f32>, radius: f32) -> vec3<f32> {
    return sky_sample_transmittance(radius, direction.y)
        * sky_sun_disc_luminance(dot(direction, sky.toward_sun), radius, direction.y);
}

@fragment
fn fs_sky(in: SkyVertexOutput) -> @location(0) vec4<f32> {
    let direction = sky_clip_direction(in.clip);
    let radius = sky_camera_radius(sky.camera_altitude_km);
    let uv = sky_view_uv(radius, direction.y, sky_azimuth_cosine(direction, sky.toward_sun));
    let luminance = textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE
        + sky_sun_disc(direction, radius);
    // Pre-exposed in f32 and clamped to fp16's range (ADR 0023).
    let exposed = min(luminance * camera.exposure, vec3<f32>(LARGEST_HALF));
    return vec4<f32>(resolve_weighted(exposed), 1.0);
}

// `luminance` leaving a surface at `camera_relative_position` as the camera
// sees it through the air between them, from the aerial perspective volume;
// unchanged on a frame without a sky, by a select, not a branch.
fn sky_aerial_perspective(camera_relative_position: vec3<f32>, luminance: vec3<f32>) -> vec3<f32> {
    let clip = camera.view_proj * vec4<f32>(camera_relative_position, 1.0);
    let uv = vec2<f32>(0.5, -0.5) * clip.xy / clip.w + 0.5;
    let depth_and_weight = sky_aerial_perspective_depth_and_weight(length(camera_relative_position) * 0.001);
    let held = textureSampleLevel(aerial_perspective, sky_sampler, vec3<f32>(uv, depth_and_weight.x), 0.0);
    return sky_through_air(luminance, held, select(0.0, depth_and_weight.y, light.sky != 0u));
}
