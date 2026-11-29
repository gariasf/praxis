struct ProbeTexel {
    first_ray: u32,
    direction: vec3<f32>,
    // The share of what the texel holds that the update replaces.
    replaced: f32,
}

fn probe_texel(position: vec2<f32>, side_texels: u32) -> ProbeTexel {
    let texel = vec2<u32>(position);
    let column = texel.x / side_texels;
    let probe = vec3<u32>(column % PROBE_COUNTS.x, column / PROBE_COUNTS.x, texel.y / side_texels);
    let slot = index_of_probe(vec3<u32>(probe.x, probe.y % PROBE_LEVELS_PER_FRAME, probe.z));
    let filled = probe_states[index_of_probe(probe)] < probe_update.cycle;
    return ProbeTexel(
        slot * PROBE_RAYS,
        probe_map_direction(texel % side_texels, side_texels),
        select(1.0, 1.0 - PROBE_HYSTERESIS_PER_UPDATE, filled)
    );
}

// Each ray weighs by its cosine to the texel's direction [ref:majercik-2019-ddgi-probe-update].
@fragment
fn blend_irradiance(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = probe_texel(position.xy, PROBE_IRRADIANCE_SIDE_TEXELS);
    var weighted = vec3<f32>(0.0);
    var weight_sum = 0.0;
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        let found = probe_rays[texel.first_ray + ray];
        let weight = select(max(dot(texel.direction, probe_ray_directions[ray].xyz), 0.0), 0.0, found.w < 0.0);
        weighted += weight * found.rgb;
        weight_sum += weight;
    }
    // A texel no sampled ray reaches keeps what earlier updates left.
    if weight_sum == 0.0 {
        discard;
    }
    let irradiance = PI * PROBE_LIGHT_SCALE * weighted / weight_sum;
    return vec4<f32>(min(irradiance, vec3<f32>(LARGEST_HALF)), texel.replaced);
}

@fragment
fn blend_depth_moments(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let texel = probe_texel(position.xy, PROBE_DEPTH_MOMENTS_SIDE_TEXELS);
    var moments = vec2<f32>(0.0);
    var weight_sum = 0.0;
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        // cos¹⁶ falls to half 16.8° off the texel's direction, about the 18° between neighbouring rays.
        let facing = max(dot(texel.direction, probe_ray_directions[ray].xyz), 0.0);
        let squared = facing * facing;
        let fourth = squared * squared;
        let distance = probe_rays[texel.first_ray + ray].w;
        let weight = select(fourth * fourth * fourth * fourth, 0.0, distance < 0.0);
        moments += weight * vec2<f32>(distance, distance * distance);
        weight_sum += weight;
    }
    if weight_sum == 0.0 {
        discard;
    }
    return vec4<f32>(moments / weight_sum, 0.0, texel.replaced);
}
