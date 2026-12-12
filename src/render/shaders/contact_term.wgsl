// A visibility in [0, 2] in the low 16 bits, the normal's octahedral
// coordinates in a byte each above.
fn pack_term(visibility: f32, normal: vec3<f32>) -> u32 {
    let coordinates = octahedral_encode(normal) * 0.5 + 0.5;
    return u32(round(saturate(visibility * 0.5) * 65535.0))
        | (u32(round(saturate(coordinates.x) * 255.0)) << 16u)
        | (u32(round(saturate(coordinates.y) * 255.0)) << 24u);
}
