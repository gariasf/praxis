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

// The tangent² of the half-angle of the cone that holds one Probe ray's share
// of the sphere, 4π / PROBE_RAYS steradians: its cosine is 1 − 2 / PROBE_RAYS.
const PROBE_RAY_CONE_COSINE: f32 = 1.0 - 2.0 / f32(PROBE_RAYS);
const PROBE_RAY_CONE_TANGENT_SQUARED: f32 = 1.0 / (PROBE_RAY_CONE_COSINE * PROBE_RAY_CONE_COSINE) - 1.0;

// point_light_attenuation at a hit `ray_length` along a Probe ray, its inverse
// square bounded at the ray's cone's radius there, as many-light methods bound
// a light's geometry term [ref:dachsbacher-2013-bounded-geometry-term]: the
// ray stands for its whole cone, of which a light nearer than its radius
// lights a sliver, as a lamp does its own head.
fn hit_point_light_attenuation(distance_squared: f32, range: f32, ray_length: f32) -> f32 {
    let attenuation = point_light_attenuation(distance_squared, range);
    let cone_radius_squared = ray_length * ray_length * PROBE_RAY_CONE_TANGENT_SQUARED;
    return select(attenuation, attenuation * distance_squared / cone_radius_squared, cone_radius_squared > distance_squared);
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
