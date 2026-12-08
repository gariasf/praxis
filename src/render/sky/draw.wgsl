// The sky where the lit pass drew nothing, from the sky-view table.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var sky_sampler: sampler;
@group(0) @binding(2) var sky_view: texture_2d<f32>;

// Depth 0 is what the depth target clears to, so a depth-equal pipeline
// keeps only the samples no surface covers.
@vertex
fn vs_sky(@builtin(vertex_index) vertex_index: u32) -> SkyVertex {
    let corner = vec2<f32>(f32((vertex_index << 1u) & 2u), f32(vertex_index & 2u));
    return SkyVertex(vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0), corner * 2.0 - 1.0);
}

@fragment
fn fs_sky(in: SkyVertex) -> @location(0) vec4<f32> {
    let direction = clip_direction(sky.clip_to_direction, in.device);
    let uv = sky_view_uv(direction, sky.sun_direction, sky.camera_radius_km);
    return weighted_for_resolve(textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb);
}
