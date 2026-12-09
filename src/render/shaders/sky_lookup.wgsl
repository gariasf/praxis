// What the CPU writes each frame (`SkyUniform`).
struct SkyUniform {
    // Clip space to camera-relative space.
    inverse_view_projection: mat4x4<f32>,
    toward_sun: vec3<f32>,
    camera_altitude_km: f32,
}

// The transmittance table's value from `radius` at `zenith_cosine` to the top
// of the atmosphere.
fn sky_sample_transmittance(radius: f32, zenith_cosine: f32) -> vec3<f32> {
    return textureSampleLevel(sky_transmittance, sky_sampler, sky_transmittance_uv(radius, zenith_cosine), 0.0).rgb;
}

// The camera's distance from the planet's centre, held a metre above the
// ground.
fn sky_camera_radius(altitude_km: f32) -> f32 {
    return SKY_PLANET_RADIUS_KM + max(altitude_km, 0.001);
}
