// The sky's luminance toward `direction`, sun disc excluded, in cd/m², from
// the sky-view table each sky model fills: its relative luminance times the
// sun's top-of-atmosphere illuminance.
// How many times the readers that run repeat, which their pipelines set:
// the prototype's measure of a small cost as a multiple of it.
override SKY_REPEATS: u32 = 1u;

fn sky_view_luminance(direction: vec3<f32>) -> vec3<f32> {
    let radius = sky_camera_radius(sky.camera.x);
    let sun = sky.sun_direction.xyz;
    let uv = sky_view_uv(radius, direction.y, sky_cos_azimuth(direction, sun));
    let relative = textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb;
    return relative * sky.sun_illuminance.rgb;
}
