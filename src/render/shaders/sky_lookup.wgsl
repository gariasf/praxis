// The transmittance table's value from `radius` at `zenith_cosine` to the top
// of the atmosphere.
fn sky_sample_transmittance(radius: f32, zenith_cosine: f32) -> vec3<f32> {
    return textureSampleLevel(sky_transmittance, sky_sampler, sky_transmittance_uv(radius, zenith_cosine), 0.0).rgb;
}

// The camera-relative direction through `clip`, a point of clip space's xy.
fn sky_clip_direction(clip: vec2<f32>) -> vec3<f32> {
    let near = sky.inverse_view_projection * vec4<f32>(clip, 1.0, 1.0);
    return normalize(near.xyz / near.w);
}
