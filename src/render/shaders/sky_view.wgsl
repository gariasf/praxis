// The sky the camera sees toward `direction`, without the sun's disc, cd/m²:
// the sky-view table's, which the lit pass draws behind the scene and a
// Probe ray that misses reads (ADR 0028).
fn sky_view_luminance(direction: vec3<f32>) -> vec3<f32> {
    let radius = sky_camera_radius(sky.camera_altitude_km);
    let uv = sky_view_uv(radius, direction.y, sky_azimuth_cosine(direction, sky.toward_sun));
    return textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE;
}
