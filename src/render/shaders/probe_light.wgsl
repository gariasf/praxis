// The Probes' light in place of the constant ambient, which a point past the last Cascade keeps.
fn indirect_illuminance(position: vec3<f32>, normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    return cascades_illuminance(position, normal, view_direction, light.ambient_illuminance.rgb);
}
