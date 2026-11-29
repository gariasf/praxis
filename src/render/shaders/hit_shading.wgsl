// What a hit reads for its Instance, the emissive in cd/m².
struct BounceColour {
    base_color: vec3<f32>,
    emissive: vec3<f32>,
}

// A Bounce colour as Rust's PackedBounceColour holds it, its emissive in
// RGB9E5 [ref:ext-texture-shared-exponent].
fn unpack_bounce_colour(packed: vec2<u32>) -> BounceColour {
    let base_color = vec3<u32>(packed.x, packed.x >> 11u, packed.x >> 22u) & vec3<u32>(2047u, 2047u, 1023u);
    let mantissas = vec3<u32>(packed.y, packed.y >> 9u, packed.y >> 18u) & vec3<u32>(511u);
    return BounceColour(
        vec3<f32>(base_color) / vec3<f32>(2047.0, 2047.0, 1023.0),
        vec3<f32>(mantissas) * ldexp(1.0, i32(packed.y >> 27u) - 24)
    );
}

// The radiance a Lambertian hit sends along every direction under a
// directional light of `illuminance`, in lux, from the unit vector
// `to_light` [ref:gltf-2.0-metal-and-dielectric-brdf].
fn lambertian_radiance(albedo: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>, illuminance: vec3<f32>) -> vec3<f32> {
    return albedo / PI * illuminance * max(dot(normal, to_light), 0.0);
}

// The squared length of the cross product of a 1e-9 m square's edges, under which a normal is
// shorter than a unit vector.
const SMALLEST_NORMAL_SQUARED: f32 = 1e-36;

// The unit normal of a triangle of `first_edge` and `second_edge`, in mesh space, placed by its
// Instance: of any length up to 1 where it spans no area, never a NaN, which the Probes would keep.
fn hit_normal(rotation_scale: mat3x3<f32>, first_edge: vec3<f32>, second_edge: vec3<f32>) -> vec3<f32> {
    let normal = cross(rotation_scale * first_edge, rotation_scale * second_edge);
    let unit = normal * inverseSqrt(max(dot(normal, normal), SMALLEST_NORMAL_SQUARED));
    // A mirrored Instance turns over the winding its Mesh's normal follows.
    return select(unit, -unit, determinant(rotation_scale) < 0.0);
}

// The normal the Probes are read along at a hit of `normal` met along `direction`: a triangle that
// spans no area faces its ray, as a zero normal has no octahedral coordinates.
fn lookup_normal(normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    return select(-direction, normal, dot(normal, normal) > 0.5);
}
