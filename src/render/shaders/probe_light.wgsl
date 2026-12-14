// The Probes' light in place of the constant ambient, which a point past the last Cascade keeps.
fn indirect_illuminance(position: vec3<f32>, normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    pixel_lookup_bias = probe_sample_bias(normal, view_direction);
    return cascades_illuminance(position, normal, view_direction, light.ambient_illuminance.rgb);
}

// The bias `cascades_illuminance` adds to the fragment, in spacings; set before each lookup.
var<private> pixel_lookup_bias: vec3<f32>;

fn probe_irradiance_along(cascade: u32, cage: ProbeCage, corner: u32, normal: vec3<f32>, moved: vec3<f32>) -> vec4<f32> {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, normal, PROBE_IRRADIANCE_SIDE_TEXELS);
    let held = textureSampleLevel(probe_irradiance, probe_sampler, coordinates, cascade, 0.0);
    let gradient = textureSampleLevel(probe_irradiance_gradient, probe_sampler, coordinates, cascade, 0.0).rgb;
    let steps = probe_carry_steps(cage.from_first - moved, pixel_lookup_bias, corner, normal);
    return vec4<f32>(probe_light_carried(held.rgb, gradient, steps), held.a);
}
