// The Probes' light in place of the constant ambient, which a point outside the filled Probes keeps.
fn indirect_illuminance(position: vec3<f32>, normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    let cage = probe_cage_about(0u, position, camera.anchor, camera.offset, normal, view_direction);
    if !cage.filled {
        return light.ambient_illuminance.rgb;
    }
    return probe_illuminance(0u, cage, normal);
}
