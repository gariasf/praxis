// S2's tables, Bruneton 2017's precomputed atmospheric scattering in its
// half-precision form, for the one RGB atmosphere every sky model of the
// prototype shares, lit by a white sun of illuminance 1, so each table is
// relative to the sun's illuminance at the top of the atmosphere: the
// transmittance, the direct and indirect irradiance, single scattering and
// three further orders accumulated into the combined scattering table
// (Rayleigh in red, green and blue, single Mie's red in alpha), each kernel
// a slice of a rebuild the frames share; then, each frame, the sky view and
// the aerial-perspective volume read from the live tables. Ported from
// Bruneton's precomputed_atmospheric_scattering at 34f14e7 (BSD-3-Clause,
// Copyright (c) 2017 Eric Bruneton), atmosphere/functions.glsl and
// atmosphere/model.cc. The prototype's own bindings, each entry point's bind
// group holding only those it uses.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
// x: the slice's first layer; y: the scattering order its kernel computes.
@group(0) @binding(1) var<uniform> bruneton_step: vec4<u32>;
@group(0) @binding(2) var bruneton_sampler: sampler;
@group(0) @binding(3) var bruneton_transmittance: texture_2d<f32>;
@group(0) @binding(4) var single_rayleigh_scattering: texture_3d<f32>;
@group(0) @binding(5) var single_mie_scattering: texture_3d<f32>;
@group(0) @binding(6) var multiple_scattering: texture_3d<f32>;
@group(0) @binding(7) var delta_irradiance: texture_2d<f32>;
@group(0) @binding(8) var scattering_density: texture_3d<f32>;
@group(0) @binding(9) var scattering_previous: texture_3d<f32>;
@group(0) @binding(10) var irradiance_previous: texture_2d<f32>;
@group(0) @binding(11) var live_scattering: texture_3d<f32>;
@group(0) @binding(12) var transmittance_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(13) var delta_irradiance_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(14) var irradiance_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(15) var delta_scattering_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(16) var delta_mie_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(17) var scattering_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(18) var scattering_density_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(19) var bruneton_sky_view_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(20) var bruneton_aerial_perspective_out: texture_storage_3d<rgba16float, write>;

const BRUNETON_SCATTERING_R_SIZE: f32 = 32.0;
const BRUNETON_SCATTERING_MU_SIZE: f32 = 128.0;
const BRUNETON_SCATTERING_MU_S_SIZE: f32 = 32.0;
const BRUNETON_SCATTERING_NU_SIZE: f32 = 8.0;
const BRUNETON_IRRADIANCE_SIZE: vec2<f32> = vec2<f32>(64.0, 16.0);
// cos(102°): the lowest sun the scattering table holds, Bruneton's for Earth.
const BRUNETON_MU_S_MIN: f32 = -0.2079116908;
// Half of the sun's 0.545° across.
const BRUNETON_SUN_ANGULAR_RADIUS: f32 = 0.0047560;
const BRUNETON_TRANSMITTANCE_SAMPLES: u32 = 500u;
const BRUNETON_SCATTERING_SAMPLES: u32 = 50u;
const BRUNETON_DENSITY_SAMPLES: u32 = 16u;
const BRUNETON_IRRADIANCE_SAMPLES: u32 = 32u;

struct BrunetonRay {
    radius: f32,
    mu: f32,
    mu_s: f32,
    nu: f32,
    meets_ground: bool,
}

fn bruneton_safe_sqrt(area: f32) -> f32 {
    return sqrt(max(area, 0.0));
}

fn bruneton_clamp_radius(radius: f32) -> f32 {
    return clamp(radius, SKY_PLANET_RADIUS, SKY_TOP_RADIUS);
}

// The distance from the planet's surface to the horizon at `radius`, as
// (r − R)(r + R) keeps its precision a metre above the ground.
fn bruneton_rho(radius: f32) -> f32 {
    return bruneton_safe_sqrt((radius - SKY_PLANET_RADIUS) * (radius + SKY_PLANET_RADIUS));
}

fn bruneton_horizon() -> f32 {
    return sqrt(SKY_TOP_RADIUS * SKY_TOP_RADIUS - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
}

fn bruneton_rayleigh_density(radius: f32) -> f32 {
    return clamp(exp(-(radius - SKY_PLANET_RADIUS) / SKY_RAYLEIGH_SCALE_HEIGHT), 0.0, 1.0);
}

fn bruneton_mie_density(radius: f32) -> f32 {
    return clamp(exp(-(radius - SKY_PLANET_RADIUS) / SKY_MIE_SCALE_HEIGHT), 0.0, 1.0);
}

fn bruneton_transmittance_to_top(radius: f32, mu: f32) -> vec3<f32> {
    let uv = sky_transmittance_uv(radius, mu);
    return textureSampleLevel(bruneton_transmittance, bruneton_sampler, uv, 0.0).rgb;
}

// The transmittance over `distance` along the ray from `radius` at `mu`.
fn bruneton_transmittance_along(radius: f32, mu: f32, distance: f32, meets_ground: bool) -> vec3<f32> {
    let end_radius = bruneton_clamp_radius(sqrt(distance * distance + 2.0 * radius * mu * distance + radius * radius));
    let end_mu = clamp((radius * mu + distance) / end_radius, -1.0, 1.0);
    if meets_ground {
        return min(
            bruneton_transmittance_to_top(end_radius, -end_mu) / bruneton_transmittance_to_top(radius, -mu),
            vec3<f32>(1.0)
        );
    }
    return min(
        bruneton_transmittance_to_top(radius, mu) / bruneton_transmittance_to_top(end_radius, end_mu),
        vec3<f32>(1.0)
    );
}

fn bruneton_transmittance_to_sun(radius: f32, mu_s: f32) -> vec3<f32> {
    let sin_horizon = SKY_PLANET_RADIUS / radius;
    let cos_horizon = -sqrt(max(1.0 - sin_horizon * sin_horizon, 0.0));
    let visible = smoothstep(
        -sin_horizon * BRUNETON_SUN_ANGULAR_RADIUS,
        sin_horizon * BRUNETON_SUN_ANGULAR_RADIUS,
        mu_s - cos_horizon
    );
    return bruneton_transmittance_to_top(radius, mu_s) * visible;
}

fn bruneton_distance_to_boundary(radius: f32, mu: f32, meets_ground: bool) -> f32 {
    return select(sky_distance_to_top(radius, mu), sky_distance_to_ground(radius, mu), meets_ground);
}

fn bruneton_scattering_uvwz(ray: BrunetonRay) -> vec4<f32> {
    let horizon = bruneton_horizon();
    let rho = bruneton_rho(ray.radius);
    let u_r = sky_texture_coordinate(rho / horizon, BRUNETON_SCATTERING_R_SIZE);
    let radius_mu = ray.radius * ray.mu;
    let discriminant = radius_mu * radius_mu - (ray.radius - SKY_PLANET_RADIUS) * (ray.radius + SKY_PLANET_RADIUS);
    var u_mu: f32;
    if ray.meets_ground {
        let distance = -radius_mu - bruneton_safe_sqrt(discriminant);
        let distance_min = ray.radius - SKY_PLANET_RADIUS;
        let distance_max = rho;
        let unit = select((distance - distance_min) / (distance_max - distance_min), 0.0, distance_max == distance_min);
        u_mu = 0.5 - 0.5 * sky_texture_coordinate(unit, BRUNETON_SCATTERING_MU_SIZE / 2.0);
    } else {
        let distance = -radius_mu + bruneton_safe_sqrt(discriminant + horizon * horizon);
        let distance_min = SKY_TOP_RADIUS - ray.radius;
        let distance_max = rho + horizon;
        u_mu = 0.5 + 0.5 * sky_texture_coordinate(
            (distance - distance_min) / (distance_max - distance_min),
            BRUNETON_SCATTERING_MU_SIZE / 2.0
        );
    }
    let sun_distance = sky_distance_to_top(SKY_PLANET_RADIUS, ray.mu_s);
    let sun_distance_min = SKY_TOP_RADIUS - SKY_PLANET_RADIUS;
    let sun_distance_max = horizon;
    let a = (sun_distance - sun_distance_min) / (sun_distance_max - sun_distance_min);
    let lowest = sky_distance_to_top(SKY_PLANET_RADIUS, BRUNETON_MU_S_MIN);
    let a_lowest = (lowest - sun_distance_min) / (sun_distance_max - sun_distance_min);
    let u_mu_s = sky_texture_coordinate(max(1.0 - a / a_lowest, 0.0) / (1.0 + a), BRUNETON_SCATTERING_MU_S_SIZE);
    let u_nu = (ray.nu + 1.0) / 2.0;
    return vec4<f32>(u_nu, u_mu_s, u_mu, u_r);
}

// The ray a scattering-table texel holds, its frag_coord at its centre.
fn bruneton_scattering_ray(texel: vec3<u32>) -> BrunetonRay {
    let texel_nu = f32(texel.x / u32(BRUNETON_SCATTERING_MU_S_SIZE));
    let texel_mu_s = f32(texel.x % u32(BRUNETON_SCATTERING_MU_S_SIZE)) + 0.5;
    let uvwz = vec4<f32>(
        texel_nu / (BRUNETON_SCATTERING_NU_SIZE - 1.0),
        texel_mu_s / BRUNETON_SCATTERING_MU_S_SIZE,
        (f32(texel.y) + 0.5) / BRUNETON_SCATTERING_MU_SIZE,
        (f32(texel.z) + 0.5) / BRUNETON_SCATTERING_R_SIZE
    );
    let horizon = bruneton_horizon();
    let rho = horizon * sky_unit_coordinate(uvwz.w, BRUNETON_SCATTERING_R_SIZE);
    let radius = sqrt(rho * rho + SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
    var mu: f32;
    var meets_ground: bool;
    if uvwz.z < 0.5 {
        let distance_min = radius - SKY_PLANET_RADIUS;
        let distance_max = rho;
        let distance = distance_min + (distance_max - distance_min)
            * sky_unit_coordinate(1.0 - 2.0 * uvwz.z, BRUNETON_SCATTERING_MU_SIZE / 2.0);
        mu = select(clamp(-(rho * rho + distance * distance) / (2.0 * radius * distance), -1.0, 1.0), -1.0, distance == 0.0);
        meets_ground = true;
    } else {
        let distance_min = SKY_TOP_RADIUS - radius;
        let distance_max = rho + horizon;
        let distance = distance_min + (distance_max - distance_min)
            * sky_unit_coordinate(2.0 * uvwz.z - 1.0, BRUNETON_SCATTERING_MU_SIZE / 2.0);
        mu = select(
            clamp((horizon * horizon - rho * rho - distance * distance) / (2.0 * radius * distance), -1.0, 1.0),
            1.0,
            distance == 0.0
        );
        meets_ground = false;
    }
    let x_mu_s = sky_unit_coordinate(uvwz.y, BRUNETON_SCATTERING_MU_S_SIZE);
    let sun_distance_min = SKY_TOP_RADIUS - SKY_PLANET_RADIUS;
    let sun_distance_max = horizon;
    let lowest = sky_distance_to_top(SKY_PLANET_RADIUS, BRUNETON_MU_S_MIN);
    let a_lowest = (lowest - sun_distance_min) / (sun_distance_max - sun_distance_min);
    let a = (a_lowest - x_mu_s * a_lowest) / (1.0 + x_mu_s * a_lowest);
    let sun_distance = sun_distance_min + min(a, a_lowest) * (sun_distance_max - sun_distance_min);
    let mu_s = select(
        clamp((horizon * horizon - sun_distance * sun_distance) / (2.0 * SKY_PLANET_RADIUS * sun_distance), -1.0, 1.0),
        1.0,
        sun_distance == 0.0
    );
    let spread = sqrt(max((1.0 - mu * mu) * (1.0 - mu_s * mu_s), 0.0));
    let nu = clamp(clamp(uvwz.x * 2.0 - 1.0, -1.0, 1.0), mu * mu_s - spread, mu * mu_s + spread);
    return BrunetonRay(radius, mu, mu_s, nu, meets_ground);
}

// A scattering table at `ray`, between its two nearest nu slices.
fn bruneton_table_scattering(table: texture_3d<f32>, ray: BrunetonRay) -> vec4<f32> {
    let uvwz = bruneton_scattering_uvwz(ray);
    let coordinate = uvwz.x * (BRUNETON_SCATTERING_NU_SIZE - 1.0);
    let slice = floor(coordinate);
    let blend = coordinate - slice;
    let near = vec3<f32>((slice + uvwz.y) / BRUNETON_SCATTERING_NU_SIZE, uvwz.z, uvwz.w);
    let far = vec3<f32>((slice + 1.0 + uvwz.y) / BRUNETON_SCATTERING_NU_SIZE, uvwz.z, uvwz.w);
    return textureSampleLevel(table, bruneton_sampler, near, 0.0) * (1.0 - blend)
        + textureSampleLevel(table, bruneton_sampler, far, 0.0) * blend;
}

// The radiance of scattering order `order` toward `ray`'s camera.
fn bruneton_order_scattering(ray: BrunetonRay, order: u32) -> vec3<f32> {
    if order == 1u {
        let rayleigh = bruneton_table_scattering(single_rayleigh_scattering, ray).rgb;
        let mie = bruneton_table_scattering(single_mie_scattering, ray).rgb;
        return rayleigh * sky_rayleigh_phase(ray.nu) + mie * sky_mie_phase(ray.nu);
    }
    return bruneton_table_scattering(multiple_scattering, ray).rgb;
}

fn bruneton_irradiance_uv(radius: f32, mu_s: f32) -> vec2<f32> {
    let x_radius = (radius - SKY_PLANET_RADIUS) / (SKY_TOP_RADIUS - SKY_PLANET_RADIUS);
    return vec2<f32>(
        sky_texture_coordinate(mu_s * 0.5 + 0.5, BRUNETON_IRRADIANCE_SIZE.x),
        sky_texture_coordinate(x_radius, BRUNETON_IRRADIANCE_SIZE.y)
    );
}

fn bruneton_irradiance_radius_mu_s(texel: vec2<u32>) -> vec2<f32> {
    let uv = (vec2<f32>(texel) + 0.5) / BRUNETON_IRRADIANCE_SIZE;
    let x_mu_s = sky_unit_coordinate(uv.x, BRUNETON_IRRADIANCE_SIZE.x);
    let x_radius = sky_unit_coordinate(uv.y, BRUNETON_IRRADIANCE_SIZE.y);
    return vec2<f32>(
        SKY_PLANET_RADIUS + x_radius * (SKY_TOP_RADIUS - SKY_PLANET_RADIUS),
        clamp(2.0 * x_mu_s - 1.0, -1.0, 1.0)
    );
}

// Bruneton's ComputeTransmittanceToTopAtmosphereBoundary: the extinction's
// trapezoidal integral over 500 steps.
@compute @workgroup_size(8, 8)
fn build_bruneton_transmittance(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= SKY_TRANSMITTANCE_SIZE) {
        return;
    }
    let radius_mu = sky_transmittance_radius_mu((vec2<f32>(texel.xy) + 0.5) / SKY_TRANSMITTANCE_SIZE);
    let radius = radius_mu.x;
    let mu = radius_mu.y;
    let step = sky_distance_to_top(radius, mu) / f32(BRUNETON_TRANSMITTANCE_SAMPLES);
    var optical_depth = vec3<f32>(0.0);
    for (var index = 0u; index <= BRUNETON_TRANSMITTANCE_SAMPLES; index++) {
        let distance = f32(index) * step;
        let sample_radius = sqrt(distance * distance + 2.0 * radius * mu * distance + radius * radius);
        let weight = select(1.0, 0.5, index == 0u || index == BRUNETON_TRANSMITTANCE_SAMPLES);
        optical_depth += sky_medium(sample_radius).extinction * weight * step;
    }
    textureStore(transmittance_out, texel.xy, vec4<f32>(exp(-optical_depth), 1.0));
}

// The sun's irradiance on a horizontal surface, its disc's share above the
// horizon averaged; the accumulated irradiance starts at none.
@compute @workgroup_size(8, 8)
fn build_bruneton_direct_irradiance(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= BRUNETON_IRRADIANCE_SIZE) {
        return;
    }
    let radius_mu_s = bruneton_irradiance_radius_mu_s(texel.xy);
    let mu_s = radius_mu_s.y;
    let alpha = BRUNETON_SUN_ANGULAR_RADIUS;
    var average_cosine = mu_s;
    if mu_s < -alpha {
        average_cosine = 0.0;
    } else if mu_s <= alpha {
        average_cosine = (mu_s + alpha) * (mu_s + alpha) / (4.0 * alpha);
    }
    let direct = bruneton_transmittance_to_top(radius_mu_s.x, mu_s) * average_cosine;
    textureStore(delta_irradiance_out, texel.xy, vec4<f32>(direct, 1.0));
    textureStore(irradiance_out, texel.xy, vec4<f32>(0.0));
}

@compute @workgroup_size(8, 8, 1)
fn build_bruneton_single_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, invocation.z + bruneton_step.x);
    let ray = bruneton_scattering_ray(texel);
    let step = bruneton_distance_to_boundary(ray.radius, ray.mu, ray.meets_ground)
        / f32(BRUNETON_SCATTERING_SAMPLES);
    var rayleigh_sum = vec3<f32>(0.0);
    var mie_sum = vec3<f32>(0.0);
    for (var index = 0u; index <= BRUNETON_SCATTERING_SAMPLES; index++) {
        let distance = f32(index) * step;
        let point_radius = bruneton_clamp_radius(
            sqrt(distance * distance + 2.0 * ray.radius * ray.mu * distance + ray.radius * ray.radius)
        );
        let point_mu_s = clamp((ray.radius * ray.mu_s + distance * ray.nu) / point_radius, -1.0, 1.0);
        let transmittance = bruneton_transmittance_along(ray.radius, ray.mu, distance, ray.meets_ground)
            * bruneton_transmittance_to_sun(point_radius, point_mu_s);
        let weight = select(1.0, 0.5, index == 0u || index == BRUNETON_SCATTERING_SAMPLES);
        rayleigh_sum += transmittance * bruneton_rayleigh_density(point_radius) * weight;
        mie_sum += transmittance * bruneton_mie_density(point_radius) * weight;
    }
    let rayleigh = rayleigh_sum * step * SKY_RAYLEIGH_SCATTERING;
    let mie = mie_sum * step * SKY_MIE_SCATTERING;
    textureStore(delta_scattering_out, texel, vec4<f32>(rayleigh, 0.0));
    textureStore(delta_mie_out, texel, vec4<f32>(mie, 0.0));
    textureStore(scattering_out, texel, vec4<f32>(rayleigh, mie.r));
}

// The light that scatters toward the camera at each point, from the
// previous order's radiance over the sphere and the ground's light.
@compute @workgroup_size(8, 8, 1)
fn build_bruneton_scattering_density(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, invocation.z + bruneton_step.x);
    let order = bruneton_step.y;
    let ray = bruneton_scattering_ray(texel);
    let zenith = vec3<f32>(0.0, 0.0, 1.0);
    let omega = vec3<f32>(sqrt(max(1.0 - ray.mu * ray.mu, 0.0)), 0.0, ray.mu);
    let sun_x = select((ray.nu - ray.mu * ray.mu_s) / omega.x, 0.0, omega.x == 0.0);
    let sun_y = sqrt(max(1.0 - sun_x * sun_x - ray.mu_s * ray.mu_s, 0.0));
    let omega_s = vec3<f32>(sun_x, sun_y, ray.mu_s);
    let step_angle = SKY_PI / f32(BRUNETON_DENSITY_SAMPLES);
    let rayleigh_density = bruneton_rayleigh_density(ray.radius);
    let mie_density = bruneton_mie_density(ray.radius);
    var density = vec3<f32>(0.0);
    for (var row = 0u; row < BRUNETON_DENSITY_SAMPLES; row++) {
        let theta = (f32(row) + 0.5) * step_angle;
        let cos_theta = cos(theta);
        let sin_theta = sin(theta);
        let incoming_meets_ground = sky_ray_meets_ground(ray.radius, cos_theta);
        var ground_distance = 0.0;
        var ground_transmittance = vec3<f32>(0.0);
        if incoming_meets_ground {
            ground_distance = sky_distance_to_ground(ray.radius, cos_theta);
            ground_transmittance = bruneton_transmittance_along(ray.radius, cos_theta, ground_distance, true);
        }
        for (var column = 0u; column < 2u * BRUNETON_DENSITY_SAMPLES; column++) {
            let phi = (f32(column) + 0.5) * step_angle;
            let omega_i = vec3<f32>(cos(phi) * sin_theta, sin(phi) * sin_theta, cos_theta);
            let solid_angle = step_angle * step_angle * sin_theta;
            let incoming = BrunetonRay(ray.radius, omega_i.z, ray.mu_s, dot(omega_s, omega_i), incoming_meets_ground);
            var radiance = bruneton_order_scattering(incoming, order - 1u);
            if incoming_meets_ground {
                let ground_normal = normalize(zenith * ray.radius + omega_i * ground_distance);
                let ground_uv = bruneton_irradiance_uv(SKY_PLANET_RADIUS, dot(ground_normal, omega_s));
                let ground_irradiance = textureSampleLevel(delta_irradiance, bruneton_sampler, ground_uv, 0.0).rgb;
                radiance += ground_transmittance * SKY_GROUND_ALBEDO / SKY_PI * ground_irradiance;
            }
            let scattering_cosine = dot(omega, omega_i);
            density += radiance * (
                SKY_RAYLEIGH_SCATTERING * rayleigh_density * sky_rayleigh_phase(scattering_cosine)
                    + vec3<f32>(SKY_MIE_SCATTERING * mie_density * sky_mie_phase(scattering_cosine))
            ) * solid_angle;
        }
    }
    textureStore(scattering_density_out, texel, vec4<f32>(density, 0.0));
}

// The irradiance on a horizontal surface from order `bruneton_step.y`'s
// radiance over the upper hemisphere, added to the orders' before it.
@compute @workgroup_size(8, 8)
fn build_bruneton_indirect_irradiance(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= BRUNETON_IRRADIANCE_SIZE) {
        return;
    }
    let order = bruneton_step.y;
    let radius_mu_s = bruneton_irradiance_radius_mu_s(texel.xy);
    let omega_s = vec3<f32>(sqrt(max(1.0 - radius_mu_s.y * radius_mu_s.y, 0.0)), 0.0, radius_mu_s.y);
    let step_angle = SKY_PI / f32(BRUNETON_IRRADIANCE_SAMPLES);
    var irradiance = vec3<f32>(0.0);
    for (var row = 0u; row < BRUNETON_IRRADIANCE_SAMPLES / 2u; row++) {
        let theta = (f32(row) + 0.5) * step_angle;
        for (var column = 0u; column < 2u * BRUNETON_IRRADIANCE_SAMPLES; column++) {
            let phi = (f32(column) + 0.5) * step_angle;
            let omega = vec3<f32>(cos(phi) * sin(theta), sin(phi) * sin(theta), cos(theta));
            let solid_angle = step_angle * step_angle * sin(theta);
            let incoming = BrunetonRay(radius_mu_s.x, omega.z, radius_mu_s.y, dot(omega, omega_s), false);
            irradiance += bruneton_order_scattering(incoming, order) * omega.z * solid_angle;
        }
    }
    let previous = textureLoad(irradiance_previous, texel.xy, 0).rgb;
    textureStore(delta_irradiance_out, texel.xy, vec4<f32>(irradiance, 1.0));
    textureStore(irradiance_out, texel.xy, vec4<f32>(previous + irradiance, 1.0));
}

// The order's radiance toward the camera, the density integrated along the
// ray, added to the scattering table over the Rayleigh phase, as the table
// holds Rayleigh's without it.
@compute @workgroup_size(8, 8, 1)
fn build_bruneton_multiple_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, invocation.z + bruneton_step.x);
    let ray = bruneton_scattering_ray(texel);
    let step = bruneton_distance_to_boundary(ray.radius, ray.mu, ray.meets_ground)
        / f32(BRUNETON_SCATTERING_SAMPLES);
    var sum = vec3<f32>(0.0);
    for (var index = 0u; index <= BRUNETON_SCATTERING_SAMPLES; index++) {
        let distance = f32(index) * step;
        let point_radius = bruneton_clamp_radius(
            sqrt(distance * distance + 2.0 * ray.radius * ray.mu * distance + ray.radius * ray.radius)
        );
        let point = BrunetonRay(
            point_radius,
            clamp((ray.radius * ray.mu + distance) / point_radius, -1.0, 1.0),
            clamp((ray.radius * ray.mu_s + distance * ray.nu) / point_radius, -1.0, 1.0),
            ray.nu,
            ray.meets_ground
        );
        let weight = select(1.0, 0.5, index == 0u || index == BRUNETON_SCATTERING_SAMPLES);
        sum += bruneton_table_scattering(scattering_density, point).rgb
            * bruneton_transmittance_along(ray.radius, ray.mu, distance, ray.meets_ground) * step * weight;
    }
    let previous = textureLoad(scattering_previous, texel, 0);
    textureStore(delta_scattering_out, texel, vec4<f32>(sum, 0.0));
    textureStore(scattering_out, texel, previous + vec4<f32>(sum / sky_rayleigh_phase(ray.nu), 0.0));
}

// The finished scattering table, made live.
@compute @workgroup_size(8, 8, 1)
fn build_bruneton_live(@builtin(global_invocation_id) texel: vec3<u32>) {
    textureStore(scattering_out, texel, textureLoad(scattering_previous, texel, 0));
}

// Bruneton's GetExtrapolatedSingleMieScattering, Mie's scattering grey.
fn bruneton_extrapolated_mie(combined: vec4<f32>) -> vec3<f32> {
    if combined.r <= 0.0 {
        return vec3<f32>(0.0);
    }
    return combined.rgb * combined.a / combined.r * (SKY_RAYLEIGH_SCATTERING.r / SKY_RAYLEIGH_SCATTERING);
}

fn bruneton_live_ray(radius: f32, mu: f32, mu_s: f32, nu: f32) -> BrunetonRay {
    return BrunetonRay(radius, mu, mu_s, nu, sky_ray_meets_ground(radius, mu));
}

// Bruneton's GetSkyRadiance, relative to the sun's illuminance, from a
// camera inside the atmosphere at `radius` along `view` with the sun along
// `sun`, both from a frame whose y is the camera's zenith.
fn bruneton_sky_radiance(radius: f32, view: vec3<f32>, sun: vec3<f32>) -> vec3<f32> {
    let ray = bruneton_live_ray(radius, view.y, sun.y, dot(view, sun));
    let combined = bruneton_table_scattering(live_scattering, ray);
    return combined.rgb * sky_rayleigh_phase(ray.nu) + bruneton_extrapolated_mie(combined) * sky_mie_phase(ray.nu);
}

@compute @workgroup_size(8, 8)
fn build_bruneton_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= SKY_VIEW_SIZE) {
        return;
    }
    let radius = sky_camera_radius(sky.camera.x);
    let mu_azimuth = sky_view_mu_azimuth(radius, (vec2<f32>(texel.xy) + 0.5) / SKY_VIEW_SIZE);
    let sin_zenith = sqrt(max(1.0 - mu_azimuth.x * mu_azimuth.x, 0.0));
    let view = vec3<f32>(
        sin_zenith * mu_azimuth.y,
        mu_azimuth.x,
        sin_zenith * sqrt(max(1.0 - mu_azimuth.y * mu_azimuth.y, 0.0))
    );
    let sun_mu = sky.sun_direction.y;
    let sun = vec3<f32>(sqrt(max(1.0 - sun_mu * sun_mu, 0.0)), sun_mu, 0.0);
    textureStore(bruneton_sky_view_out, texel.xy, vec4<f32>(bruneton_sky_radiance(radius, view, sun), 1.0));
}

// The view ray through `uv` of the target, camera-relative and unit.
fn bruneton_view_ray(uv: vec2<f32>) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let near = sky.inverse_view_projection * clip;
    return normalize(near.xyz / near.w);
}

// Bruneton's GetSkyRadianceToPoint for each of the aerial-perspective
// volume's view rays and slices, held as Hillaire's volume holds them: the
// in-scattered light relative to the sun's illuminance, and the mean
// transmittance.
@compute @workgroup_size(8, 8, 1)
fn build_bruneton_aerial_perspective(@builtin(global_invocation_id) texel: vec3<u32>) {
    let size = f32(textureDimensions(bruneton_aerial_perspective_out).x);
    let view = bruneton_view_ray((vec2<f32>(texel.xy) + 0.5) / size);
    let radius = sky_camera_radius(sky.camera.x);
    let sun = sky.sun_direction.xyz;
    let mu = view.y;
    let mu_s = sun.y;
    let nu = dot(view, sun);
    let ray = bruneton_live_ray(radius, mu, mu_s, nu);
    let distance = min(
        sky_aerial_slice_distance(f32(texel.z), sky.camera.y),
        sky_distance_in_atmosphere(radius, mu)
    );
    let transmittance = bruneton_transmittance_along(radius, mu, distance, ray.meets_ground);
    let combined = bruneton_table_scattering(live_scattering, ray);
    let point_radius = bruneton_clamp_radius(sqrt(distance * distance + 2.0 * radius * mu * distance + radius * radius));
    let point = BrunetonRay(
        point_radius,
        clamp((radius * mu + distance) / point_radius, -1.0, 1.0),
        clamp((radius * mu_s + distance * nu) / point_radius, -1.0, 1.0),
        nu,
        ray.meets_ground
    );
    let combined_point = bruneton_table_scattering(live_scattering, point);
    let rayleigh = max(combined.rgb - transmittance * combined_point.rgb, vec3<f32>(0.0));
    let mie_red = max(combined.a - transmittance.r * combined_point.a, 0.0);
    let mie = bruneton_extrapolated_mie(vec4<f32>(rayleigh, mie_red)) * smoothstep(0.0, 0.01, mu_s);
    let in_scattered = rayleigh * sky_rayleigh_phase(nu) + mie * sky_mie_phase(nu);
    let mean_transmittance = dot(transmittance, vec3<f32>(1.0 / 3.0));
    textureStore(bruneton_aerial_perspective_out, texel, vec4<f32>(in_scattered, mean_transmittance));
}
