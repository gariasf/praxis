// S2's sky, per pixel: Bruneton's GetSkyRadiance from the live combined
// scattering table (Rayleigh in red, green and blue, single Mie's red in
// alpha), relative to the sun's illuminance at the top of the atmosphere,
// until the first rebuild ends the sky view's. Ported from Bruneton's
// precomputed_atmospheric_scattering at 34f14e7 (BSD-3-Clause, Copyright (c)
// 2017 Eric Bruneton), atmosphere/functions.glsl; its table coordinates
// repeat sky_bruneton_tables.wgsl's, which the lit pass's module does not
// hold.

const BRUNETON_LOOKUP_R_SIZE: f32 = 32.0;
const BRUNETON_LOOKUP_MU_SIZE: f32 = 128.0;
const BRUNETON_LOOKUP_MU_S_SIZE: f32 = 32.0;
const BRUNETON_LOOKUP_NU_SIZE: f32 = 8.0;
// cos(102°), as the tables hold the sun no lower.
const BRUNETON_LOOKUP_MU_S_MIN: f32 = -0.2079116908;

// The combined scattering table's coordinates of a ray from `radius` at
// zenith cosine `mu`, the sun at `mu_s`, `nu` between them.
fn bruneton_lookup_uvwz(radius: f32, mu: f32, mu_s: f32, nu: f32, meets_ground: bool) -> vec4<f32> {
    let horizon = sqrt(SKY_TOP_RADIUS * SKY_TOP_RADIUS - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
    let rho = sqrt(max((radius - SKY_PLANET_RADIUS) * (radius + SKY_PLANET_RADIUS), 0.0));
    let u_r = sky_texture_coordinate(rho / horizon, BRUNETON_LOOKUP_R_SIZE);
    let radius_mu = radius * mu;
    let discriminant = radius_mu * radius_mu - (radius - SKY_PLANET_RADIUS) * (radius + SKY_PLANET_RADIUS);
    var u_mu: f32;
    if meets_ground {
        let distance = -radius_mu - sqrt(max(discriminant, 0.0));
        let distance_min = radius - SKY_PLANET_RADIUS;
        let distance_max = rho;
        let unit = select((distance - distance_min) / (distance_max - distance_min), 0.0, distance_max == distance_min);
        u_mu = 0.5 - 0.5 * sky_texture_coordinate(unit, BRUNETON_LOOKUP_MU_SIZE / 2.0);
    } else {
        let distance = -radius_mu + sqrt(max(discriminant + horizon * horizon, 0.0));
        let distance_min = SKY_TOP_RADIUS - radius;
        let distance_max = rho + horizon;
        u_mu = 0.5 + 0.5 * sky_texture_coordinate(
            (distance - distance_min) / (distance_max - distance_min),
            BRUNETON_LOOKUP_MU_SIZE / 2.0
        );
    }
    let sun_distance_min = SKY_TOP_RADIUS - SKY_PLANET_RADIUS;
    let a = (sky_distance_to_top(SKY_PLANET_RADIUS, mu_s) - sun_distance_min) / (horizon - sun_distance_min);
    let a_lowest = (sky_distance_to_top(SKY_PLANET_RADIUS, BRUNETON_LOOKUP_MU_S_MIN) - sun_distance_min)
        / (horizon - sun_distance_min);
    let u_mu_s = sky_texture_coordinate(max(1.0 - a / a_lowest, 0.0) / (1.0 + a), BRUNETON_LOOKUP_MU_S_SIZE);
    return vec4<f32>((nu + 1.0) / 2.0, u_mu_s, u_mu, u_r);
}

// The luminance toward `direction`, cd/m².
fn bruneton_sky_luminance(direction: vec3<f32>) -> vec3<f32> {
    let radius = sky_camera_radius(sky.camera.x);
    let sun = sky.sun_direction.xyz;
    let mu = direction.y;
    let nu = dot(direction, sun);
    let uvwz = bruneton_lookup_uvwz(radius, mu, sun.y, nu, sky_ray_meets_ground(radius, mu));
    let coordinate = uvwz.x * (BRUNETON_LOOKUP_NU_SIZE - 1.0);
    let slice = floor(coordinate);
    let blend = coordinate - slice;
    let near = vec3<f32>((slice + uvwz.y) / BRUNETON_LOOKUP_NU_SIZE, uvwz.z, uvwz.w);
    let far = vec3<f32>((slice + 1.0 + uvwz.y) / BRUNETON_LOOKUP_NU_SIZE, uvwz.z, uvwz.w);
    let combined = textureSampleLevel(bruneton_scattering, sky_sampler, near, 0.0) * (1.0 - blend)
        + textureSampleLevel(bruneton_scattering, sky_sampler, far, 0.0) * blend;
    // Bruneton's GetExtrapolatedSingleMieScattering, Mie's scattering grey.
    var mie = vec3<f32>(0.0);
    if combined.r > 0.0 {
        mie = combined.rgb * combined.a / combined.r * (SKY_RAYLEIGH_SCATTERING.r / SKY_RAYLEIGH_SCATTERING);
    }
    let relative = combined.rgb * sky_rayleigh_phase(nu) + mie * sky_mie_phase(nu);
    // Before the first rebuild ends, the table holds nothing yet.
    return select(sky_view_luminance(direction), relative * sky.sun_illuminance.rgb, sky.flags.w == 1u);
}
