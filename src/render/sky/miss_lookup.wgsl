// The sky's luminance along `direction`, which the sky-view table holds
// exposed.
fn sky_miss_luminance(direction: vec3<f32>) -> vec3<f32> {
    let uv = sky_view_uv(direction, sky.sun_direction, sky.camera_radius_km);
    return textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb / camera.exposure;
}
