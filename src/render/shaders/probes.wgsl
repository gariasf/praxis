struct ProbeUpdateUniform {
    cascade_anchor: vec3<i32>,
    first_level: u32,
    cascade_offset: vec3<f32>,
}

// The direction at the centre of `texel`: +Z at the map's centre, -Z at its corners.
fn probe_map_direction(texel: vec2<u32>, side: u32) -> vec3<f32> {
    return octahedral_decode((vec2<f32>(texel) + 0.5) / f32(side) * 2.0 - 1.0);
}

// Where `probe`, its index along X, up the levels and along Z, stands from its Cascade's centre.
fn probe_offset(probe: vec3<u32>) -> vec3<f32> {
    return (vec3<f32>(probe) - 0.5 * vec3<f32>(PROBE_COUNTS - 1u)) * PROBE_SPACING_METRES;
}

// The texel of a Cascade's texture, of maps `side` texels wide, where `probe`'s map holds the
// light from `direction`, a unit vector.
fn probe_texel_facing(probe: vec3<u32>, direction: vec3<f32>, side: u32) -> vec2<u32> {
    let map_texel = min(vec2<u32>((octahedral_encode(direction) + 1.0) * 0.5 * f32(side)), vec2<u32>(side - 1u));
    return vec2<u32>((probe.y * PROBE_COUNTS.x + probe.x) * side, probe.z * side) + map_texel;
}
