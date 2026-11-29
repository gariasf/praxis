// The constant ambient in place of the Probes.
fn indirect_illuminance(position: vec3<f32>, normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    return light.ambient_illuminance.rgb;
}
