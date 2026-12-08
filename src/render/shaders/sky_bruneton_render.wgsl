// S2's sky, per pixel, from Bruneton's tables. A stand-in until its port
// lands.
fn bruneton_sky_luminance(direction: vec3<f32>) -> vec3<f32> {
    let held = textureSampleLevel(bruneton_scattering, sky_sampler, vec3<f32>(0.5), 0.0);
    return held.rgb * 0.0 + sky_view_luminance(direction);
}
