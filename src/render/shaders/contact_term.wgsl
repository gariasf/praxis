// The step of an R2 sequence along each axis.
const R2_STEP: vec2<f32> = vec2<f32>(0.75487766624669276005, 0.5698402909980532659114);

struct ContactSample {
    visibility: f32,
    normal: vec3<f32>,
}

// A visibility in [0, 2] in the low 16 bits, the normal's octahedral
// coordinates in a byte each above.
fn pack_term(visibility: f32, normal: vec3<f32>) -> u32 {
    let coordinates = octahedral_encode(normal) * 0.5 + 0.5;
    return u32(round(saturate(visibility * 0.5) * 65535.0))
        | (u32(round(saturate(coordinates.x) * 255.0)) << 16u)
        | (u32(round(saturate(coordinates.y) * 255.0)) << 24u);
}

fn unpack_term(packed: u32) -> ContactSample {
    let coordinates = vec2<f32>(f32((packed >> 16u) & 0xffu), f32(packed >> 24u)) / 255.0 * 2.0 - 1.0;
    return ContactSample(f32(packed & 0xffffu) / 65535.0 * 2.0, octahedral_decode(coordinates));
}

// A filter tap's weight: falling to 0 at `tolerance` from the centre's
// plane, times the normals' agreement to the 8th power.
fn contact_tap_weight(plane_distance: f32, tolerance: f32, agreement: f32) -> f32 {
    let agreement_squared = saturate(agreement) * saturate(agreement);
    let agreement_fourth = agreement_squared * agreement_squared;
    return saturate(1.0 - plane_distance / tolerance) * agreement_fourth * agreement_fourth;
}
