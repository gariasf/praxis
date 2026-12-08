// The sky prototype's atmosphere, which every sky model it prices shares:
// Earth's as Hillaire 2020 and Bruneton 2017 set it, in kilometres, with
// Cornette-Shanks's phase for Mie scattering (Bruneton's; Hillaire's
// reference code takes Henyey-Greenstein's), and the geometry of a ray in
// a planet's atmosphere. Adapted from Bruneton's precomputed_atmospheric_scattering
// at 34f14e7 (BSD-3-Clause, Copyright (c) 2017 Eric Bruneton) and Hillaire's
// UnrealEngineSkyAtmosphere at 183ead5 (MIT, Copyright (c) 2020 Epic Games).

const SKY_PLANET_RADIUS: f32 = 6360.0;
const SKY_TOP_RADIUS: f32 = 6460.0;
const SKY_RAYLEIGH_SCATTERING: vec3<f32> = vec3<f32>(5.802e-3, 13.558e-3, 33.1e-3);
const SKY_RAYLEIGH_SCALE_HEIGHT: f32 = 8.0;
const SKY_MIE_SCATTERING: f32 = 3.996e-3;
const SKY_MIE_EXTINCTION: f32 = 4.44e-3;
const SKY_MIE_SCALE_HEIGHT: f32 = 1.2;
const SKY_MIE_ASYMMETRY: f32 = 0.8;
const SKY_OZONE_ABSORPTION: vec3<f32> = vec3<f32>(0.650e-3, 1.881e-3, 0.085e-3);
const SKY_OZONE_CENTRE: f32 = 25.0;
const SKY_OZONE_HALF_WIDTH: f32 = 15.0;
const SKY_GROUND_ALBEDO: f32 = 0.3;
const SKY_PI: f32 = 3.14159265358979;

const SKY_TRANSMITTANCE_SIZE: vec2<f32> = vec2<f32>(256.0, 64.0);
const SKY_MULTIPLE_SCATTERING_SIZE: vec2<f32> = vec2<f32>(32.0, 32.0);
const SKY_VIEW_SIZE: vec2<f32> = vec2<f32>(192.0, 108.0);
const SKY_AERIAL_SLICES: f32 = 32.0;

// What the CPU writes each frame (`SkyUniform`, src/render/sky_pass.rs).
struct SkyUniform {
    // Clip space to camera-relative space, so a pixel's view ray is its
    // near-plane point's direction.
    inverse_view_projection: mat4x4<f32>,
    // xyz: toward the sun; w: the cosine of its angular radius.
    sun_direction: vec4<f32>,
    // rgb: the sun's illuminance at the top of the atmosphere, lux; w: its
    // disc's solid angle.
    sun_illuminance: vec4<f32>,
    // x: the camera's altitude, km; y: the aerial-perspective volume's
    // range, km; z: the exposure; w: unused.
    camera: vec4<f32>,
    // xy: the target's size in pixels; zw: unused.
    viewport: vec4<f32>,
    // x: the model, 1 Hillaire's, 2 Bruneton's, 3 Prague's; y: 1 when a
    // Probe ray that misses reads the sky; z: 1 when the sun at the ground
    // is `sun_at_ground` rather than read from the transmittance table;
    // w: Bruneton's tables are whole.
    flags: vec4<u32>,
    // rgb: the sun's illuminance at the ground, lux, for flags.z.
    sun_at_ground: vec4<f32>,
}

struct SkyMedium {
    rayleigh_scattering: vec3<f32>,
    mie_scattering: f32,
    extinction: vec3<f32>,
}

// The medium at `radius` from the planet's centre.
fn sky_medium(radius: f32) -> SkyMedium {
    let altitude = max(radius - SKY_PLANET_RADIUS, 0.0);
    let rayleigh = SKY_RAYLEIGH_SCATTERING * exp(-altitude / SKY_RAYLEIGH_SCALE_HEIGHT);
    let mie_density = exp(-altitude / SKY_MIE_SCALE_HEIGHT);
    let ozone_density = max(0.0, 1.0 - abs(altitude - SKY_OZONE_CENTRE) / SKY_OZONE_HALF_WIDTH);
    return SkyMedium(
        rayleigh,
        SKY_MIE_SCATTERING * mie_density,
        rayleigh + vec3<f32>(SKY_MIE_EXTINCTION * mie_density) + SKY_OZONE_ABSORPTION * ozone_density
    );
}

fn sky_rayleigh_phase(cos_angle: f32) -> f32 {
    return 3.0 / (16.0 * SKY_PI) * (1.0 + cos_angle * cos_angle);
}

fn sky_mie_phase(cos_angle: f32) -> f32 {
    let g = SKY_MIE_ASYMMETRY;
    let k = 3.0 / (8.0 * SKY_PI) * (1.0 - g * g) / (2.0 + g * g);
    return k * (1.0 + cos_angle * cos_angle) / pow(1.0 + g * g - 2.0 * g * cos_angle, 1.5);
}

// Along a ray from `radius` whose zenith angle's cosine is `mu`, the
// distance to the top of the atmosphere, from inside it.
fn sky_distance_to_top(radius: f32, mu: f32) -> f32 {
    let discriminant = radius * radius * (mu * mu - 1.0) + SKY_TOP_RADIUS * SKY_TOP_RADIUS;
    return max(-radius * mu + sqrt(max(discriminant, 0.0)), 0.0);
}

fn sky_distance_to_ground(radius: f32, mu: f32) -> f32 {
    let discriminant = radius * radius * (mu * mu - 1.0) + SKY_PLANET_RADIUS * SKY_PLANET_RADIUS;
    return max(-radius * mu - sqrt(max(discriminant, 0.0)), 0.0);
}

fn sky_ray_meets_ground(radius: f32, mu: f32) -> bool {
    return mu < 0.0 && radius * radius * (mu * mu - 1.0) + SKY_PLANET_RADIUS * SKY_PLANET_RADIUS >= 0.0;
}

// The distance a ray from inside the atmosphere travels in it: to the
// ground, if it meets it, else to the top.
fn sky_distance_in_atmosphere(radius: f32, mu: f32) -> f32 {
    return select(sky_distance_to_top(radius, mu), sky_distance_to_ground(radius, mu), sky_ray_meets_ground(radius, mu));
}

fn sky_texture_coordinate(unit: f32, size: f32) -> f32 {
    return 0.5 / size + unit * (1.0 - 1.0 / size);
}

fn sky_unit_coordinate(texture_coordinate: f32, size: f32) -> f32 {
    return (texture_coordinate - 0.5 / size) / (1.0 - 1.0 / size);
}

// Bruneton's transmittance table coordinates of a ray from `radius` at
// `mu` to the top of the atmosphere.
fn sky_transmittance_uv(radius: f32, mu: f32) -> vec2<f32> {
    let horizon = sqrt(SKY_TOP_RADIUS * SKY_TOP_RADIUS - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
    let rho = sqrt(max(radius * radius - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS, 0.0));
    let distance = sky_distance_to_top(radius, mu);
    let distance_min = SKY_TOP_RADIUS - radius;
    let distance_max = rho + horizon;
    let x_mu = (distance - distance_min) / (distance_max - distance_min);
    let x_r = rho / horizon;
    return vec2<f32>(
        sky_texture_coordinate(x_mu, SKY_TRANSMITTANCE_SIZE.x),
        sky_texture_coordinate(x_r, SKY_TRANSMITTANCE_SIZE.y)
    );
}

// The radius and cosine the transmittance table's coordinates `uv` hold.
fn sky_transmittance_radius_mu(uv: vec2<f32>) -> vec2<f32> {
    let x_mu = sky_unit_coordinate(uv.x, SKY_TRANSMITTANCE_SIZE.x);
    let x_r = sky_unit_coordinate(uv.y, SKY_TRANSMITTANCE_SIZE.y);
    let horizon = sqrt(SKY_TOP_RADIUS * SKY_TOP_RADIUS - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
    let rho = horizon * x_r;
    let radius = sqrt(rho * rho + SKY_PLANET_RADIUS * SKY_PLANET_RADIUS);
    let distance_min = SKY_TOP_RADIUS - radius;
    let distance_max = rho + horizon;
    let distance = distance_min + x_mu * (distance_max - distance_min);
    var mu = 1.0;
    if distance > 0.0 {
        mu = (horizon * horizon - rho * rho - distance * distance) / (2.0 * radius * distance);
    }
    return vec2<f32>(radius, clamp(mu, -1.0, 1.0));
}

// The sky-view table's coordinates (Hillaire's reference code's) of a
// direction at zenith cosine `mu` whose azimuth from the sun's has cosine
// `cos_azimuth`, seen from `radius`.
fn sky_view_uv(radius: f32, mu: f32, cos_azimuth: f32) -> vec2<f32> {
    let horizon_distance = sqrt(max(radius * radius - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS, 0.0));
    let beta = acos(clamp(horizon_distance / radius, -1.0, 1.0));
    let zenith_horizon = SKY_PI - beta;
    let zenith = acos(clamp(mu, -1.0, 1.0));
    var v: f32;
    if zenith < zenith_horizon {
        let coordinate = 1.0 - sqrt(max(1.0 - zenith / zenith_horizon, 0.0));
        v = 0.5 * coordinate;
    } else {
        let coordinate = sqrt(max((zenith - zenith_horizon) / max(beta, 1e-6), 0.0));
        v = 0.5 * coordinate + 0.5;
    }
    let u = sqrt(clamp(-cos_azimuth * 0.5 + 0.5, 0.0, 1.0));
    return vec2<f32>(sky_texture_coordinate(u, SKY_VIEW_SIZE.x), sky_texture_coordinate(v, SKY_VIEW_SIZE.y));
}

// The zenith cosine and azimuth cosine the sky-view table's `uv` hold.
fn sky_view_mu_azimuth(radius: f32, uv: vec2<f32>) -> vec2<f32> {
    let unit = vec2<f32>(
        sky_unit_coordinate(uv.x, SKY_VIEW_SIZE.x),
        sky_unit_coordinate(uv.y, SKY_VIEW_SIZE.y)
    );
    let horizon_distance = sqrt(max(radius * radius - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS, 0.0));
    let beta = acos(clamp(horizon_distance / radius, -1.0, 1.0));
    let zenith_horizon = SKY_PI - beta;
    var mu: f32;
    if unit.y < 0.5 {
        var coordinate = 1.0 - 2.0 * unit.y;
        coordinate = 1.0 - coordinate * coordinate;
        mu = cos(zenith_horizon * coordinate);
    } else {
        var coordinate = 2.0 * unit.y - 1.0;
        coordinate = coordinate * coordinate;
        mu = cos(zenith_horizon + beta * coordinate);
    }
    let x = unit.x * unit.x;
    return vec2<f32>(mu, -(2.0 * x - 1.0));
}

// The cosine of the azimuth between `direction` and the sun about `up`,
// 1 where either is vertical.
fn sky_cos_azimuth(direction: vec3<f32>, sun: vec3<f32>) -> f32 {
    let direction_flat = vec2<f32>(direction.x, direction.z);
    let sun_flat = vec2<f32>(sun.x, sun.z);
    let lengths = length(direction_flat) * length(sun_flat);
    return select(1.0, dot(direction_flat, sun_flat) / lengths, lengths > 1e-8);
}

// The camera's distance from the planet's centre, held a metre above the
// ground.
fn sky_camera_radius(altitude: f32) -> f32 {
    return SKY_PLANET_RADIUS + max(altitude, 0.001);
}

// The share of the sun's disc, of angular radius whose cosine is
// `cos_radius`, above the horizon at zenith cosine `mu` from `radius`.
fn sky_visible_sun(radius: f32, mu: f32, cos_radius: f32) -> f32 {
    let horizon_mu = -sqrt(max(1.0 - SKY_PLANET_RADIUS * SKY_PLANET_RADIUS / (radius * radius), 0.0));
    let angular_radius = acos(cos_radius);
    let above = asin(clamp(mu, -1.0, 1.0)) - asin(clamp(horizon_mu, -1.0, 1.0));
    return clamp(0.5 + 0.5 * above / angular_radius, 0.0, 1.0);
}

// The aerial-perspective volume's continuous slice coordinate, 0 at the
// camera and SKY_AERIAL_SLICES at its range, slices finer near the camera.
fn sky_aerial_slice(distance: f32, range: f32) -> f32 {
    return SKY_AERIAL_SLICES * sqrt(clamp(distance / range, 0.0, 1.0));
}

// The distance whose integral slice `slice` of the volume holds: its far end.
fn sky_aerial_slice_distance(slice: f32, range: f32) -> f32 {
    let unit = (slice + 1.0) / SKY_AERIAL_SLICES;
    return range * unit * unit;
}
