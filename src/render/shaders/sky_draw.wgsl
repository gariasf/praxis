// The sky where the lit pass drew no surface (ADR 0028): the sky-view table
// per pixel, with the sun's disc over it.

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
    let above_ground = select(1.0, 0.0, sky_ray_meets_ground(radius, direction.y));
    return sky_sample_transmittance(radius, direction.y)
        * (sky_sun_disc_luminance(dot(direction, sky.toward_sun)) * above_ground);
}

@fragment
fn fs_sky(in: SkyVertexOutput) -> @location(0) vec4<f32> {
    let near = sky.inverse_view_projection * vec4<f32>(in.clip, 1.0, 1.0);
    let direction = normalize(near.xyz / near.w);
    let radius = sky_camera_radius(sky.camera_altitude_km);
    let uv = sky_view_uv(radius, direction.y, sky_azimuth_cosine(direction, sky.toward_sun));
    let luminance = textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE
        + sky_sun_disc(direction, radius);
    // Pre-exposed in f32 and clamped to fp16's range (ADR 0023).
    let exposed = min(luminance * camera.exposure, vec3<f32>(LARGEST_HALF));
    return vec4<f32>(resolve_weighted(exposed), 1.0);
}
