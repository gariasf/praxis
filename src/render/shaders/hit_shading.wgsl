// The radiance a Lambertian hit sends along every direction under a
// directional light of `illuminance`, in lux, from the unit vector
// `to_light` [ref:gltf-2.0-metal-and-dielectric-brdf].
fn lambertian_radiance(albedo: vec3<f32>, normal: vec3<f32>, to_light: vec3<f32>, illuminance: vec3<f32>) -> vec3<f32> {
    return albedo / PI * illuminance * max(dot(normal, to_light), 0.0);
}
