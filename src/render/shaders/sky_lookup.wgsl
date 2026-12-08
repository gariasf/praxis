// The transmittance table's value for a ray from `radius` at zenith cosine
// `mu` to the top of the atmosphere.
fn sky_sample_transmittance(radius: f32, mu: f32) -> vec3<f32> {
    return textureSampleLevel(sky_transmittance, sky_sampler, sky_transmittance_uv(radius, mu), 0.0).rgb;
}
