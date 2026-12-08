// The atmosphere's medium and the tables' mappings, in kilometres from the
// planet's centre. The constants are declared from Rust's (src/render/sky/mod.rs).
// The transmittance mapping is adapted from Eric Bruneton's Precomputed
// Atmospheric Scattering (BSD-3-Clause), the sky-view mapping and the
// multiple scattering approximation from Sébastien Hillaire's
// UnrealEngineSkyAtmosphere (MIT).

struct Medium {
    rayleigh_scattering: vec3<f32>,
    mie_scattering: f32,
    extinction: vec3<f32>,
}

struct Scattered {
    luminance: vec3<f32>,
    transmittance: vec3<f32>,
}

struct SkyVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) device: vec2<f32>,
}

fn medium_at(radius_km: f32) -> Medium {
    let altitude_km = max(radius_km - GROUND_RADIUS_KM, 0.0);
    let rayleigh_density = exp(-altitude_km / RAYLEIGH_SCALE_HEIGHT_KM);
    let mie_density = exp(-altitude_km / MIE_SCALE_HEIGHT_KM);
    let ozone_density = max(1.0 - abs(altitude_km - OZONE_CENTRE_KM) / OZONE_HALF_WIDTH_KM, 0.0);
    var medium: Medium;
    medium.rayleigh_scattering = RAYLEIGH_SCATTERING * rayleigh_density;
    medium.mie_scattering = MIE_SCATTERING * mie_density;
    medium.extinction = medium.rayleigh_scattering + vec3<f32>(MIE_EXTINCTION * mie_density)
        + OZONE_ABSORPTION * ozone_density;
    return medium;
}

fn rayleigh_phase(cos_angle: f32) -> f32 {
    return 3.0 / (16.0 * SKY_PI) * (1.0 + cos_angle * cos_angle);
}

fn mie_phase(cos_angle: f32) -> f32 {
    let asymmetry = MIE_ASYMMETRY;
    let scale = 3.0 / (8.0 * SKY_PI) * (1.0 - asymmetry * asymmetry) / (2.0 + asymmetry * asymmetry);
    return scale * (1.0 + cos_angle * cos_angle)
        / pow(1.0 + asymmetry * asymmetry - 2.0 * asymmetry * cos_angle, 1.5);
}

fn distance_to_top(radius: f32, cos_zenith: f32) -> f32 {
    let discriminant = radius * radius * (cos_zenith * cos_zenith - 1.0) + TOP_RADIUS_KM * TOP_RADIUS_KM;
    return max(-radius * cos_zenith + sqrt(max(discriminant, 0.0)), 0.0);
}

fn distance_to_ground(radius: f32, cos_zenith: f32) -> f32 {
    let discriminant = radius * radius * (cos_zenith * cos_zenith - 1.0) + GROUND_RADIUS_KM * GROUND_RADIUS_KM;
    return max(-radius * cos_zenith - sqrt(max(discriminant, 0.0)), 0.0);
}

fn ray_hits_ground(radius: f32, cos_zenith: f32) -> bool {
    return cos_zenith < 0.0
        && radius * radius * (cos_zenith * cos_zenith - 1.0) + GROUND_RADIUS_KM * GROUND_RADIUS_KM >= 0.0;
}

fn distance_to_boundary(radius: f32, cos_zenith: f32) -> f32 {
    if ray_hits_ground(radius, cos_zenith) {
        return distance_to_ground(radius, cos_zenith);
    }
    return distance_to_top(radius, cos_zenith);
}

fn texture_coordinate(unit: f32, size: u32) -> f32 {
    return 0.5 / f32(size) + unit * (1.0 - 1.0 / f32(size));
}

fn unit_range(coordinate: f32, size: u32) -> f32 {
    return clamp((coordinate - 0.5 / f32(size)) / (1.0 - 1.0 / f32(size)), 0.0, 1.0);
}

fn horizon_distance(radius: f32) -> f32 {
    return sqrt(max(radius * radius - GROUND_RADIUS_KM * GROUND_RADIUS_KM, 0.0));
}

fn transmittance_uv(radius: f32, cos_zenith: f32) -> vec2<f32> {
    let top_horizon = horizon_distance(TOP_RADIUS_KM);
    let horizon = horizon_distance(radius);
    let nearest = TOP_RADIUS_KM - radius;
    let farthest = horizon + top_horizon;
    let along = (distance_to_top(radius, cos_zenith) - nearest) / (farthest - nearest);
    return vec2<f32>(
        texture_coordinate(clamp(along, 0.0, 1.0), TRANSMITTANCE_SIZE.x),
        texture_coordinate(horizon / top_horizon, TRANSMITTANCE_SIZE.y),
    );
}

// The radius and the zenith cosine `uv` of the transmittance table holds.
fn transmittance_parameters(uv: vec2<f32>) -> vec2<f32> {
    let top_horizon = horizon_distance(TOP_RADIUS_KM);
    let horizon = top_horizon * unit_range(uv.y, TRANSMITTANCE_SIZE.y);
    let radius = sqrt(horizon * horizon + GROUND_RADIUS_KM * GROUND_RADIUS_KM);
    let nearest = TOP_RADIUS_KM - radius;
    let farthest = horizon + top_horizon;
    let distance_km = nearest + unit_range(uv.x, TRANSMITTANCE_SIZE.x) * (farthest - nearest);
    var cos_zenith = 1.0;
    if distance_km > 0.0 {
        cos_zenith = (top_horizon * top_horizon - horizon * horizon - distance_km * distance_km)
            / (2.0 * radius * distance_km);
    }
    return vec2<f32>(radius, clamp(cos_zenith, -1.0, 1.0));
}

// The angle from the nadir to the horizon at `radius`.
fn nadir_to_horizon(radius: f32) -> f32 {
    return acos(clamp(horizon_distance(radius) / radius, 0.0, 1.0));
}

fn sun_azimuth(sun_direction: vec3<f32>) -> vec2<f32> {
    let horizontal = sun_direction.xz;
    let horizontal_length = length(horizontal);
    if horizontal_length < 1e-5 {
        return vec2<f32>(1.0, 0.0);
    }
    return horizontal / horizontal_length;
}

fn sky_view_uv(direction: vec3<f32>, sun_direction: vec3<f32>, radius: f32) -> vec2<f32> {
    let below = nadir_to_horizon(radius);
    let above = SKY_PI - below;
    let zenith_angle = acos(clamp(direction.y, -1.0, 1.0));
    var down: f32;
    if zenith_angle < above {
        down = 0.5 * (1.0 - sqrt(1.0 - zenith_angle / above));
    } else {
        down = 0.5 + 0.5 * sqrt(clamp((zenith_angle - above) / below, 0.0, 1.0));
    }
    let horizontal_length = length(direction.xz);
    var cos_azimuth = 1.0;
    if horizontal_length > 1e-5 {
        cos_azimuth = clamp(dot(direction.xz / horizontal_length, sun_azimuth(sun_direction)), -1.0, 1.0);
    }
    let across = sqrt(0.5 - 0.5 * cos_azimuth);
    return vec2<f32>(texture_coordinate(across, SKY_VIEW_SIZE.x), texture_coordinate(down, SKY_VIEW_SIZE.y));
}

fn sky_view_direction(uv: vec2<f32>, sun_direction: vec3<f32>, radius: f32) -> vec3<f32> {
    let below = nadir_to_horizon(radius);
    let above = SKY_PI - below;
    let across = unit_range(uv.x, SKY_VIEW_SIZE.x);
    let down = unit_range(uv.y, SKY_VIEW_SIZE.y);
    var zenith_angle: f32;
    if down < 0.5 {
        let from_horizon = 1.0 - 2.0 * down;
        zenith_angle = above * (1.0 - from_horizon * from_horizon);
    } else {
        let from_horizon = 2.0 * down - 1.0;
        zenith_angle = above + below * from_horizon * from_horizon;
    }
    let cos_azimuth = 1.0 - 2.0 * across * across;
    let sin_azimuth = sqrt(max(1.0 - cos_azimuth * cos_azimuth, 0.0));
    let toward_sun = sun_azimuth(sun_direction);
    let horizontal = toward_sun * cos_azimuth + vec2<f32>(-toward_sun.y, toward_sun.x) * sin_azimuth;
    return vec3<f32>(horizontal.x * sin(zenith_angle), cos(zenith_angle), horizontal.y * sin(zenith_angle));
}

// The direction a pixel at `device` coordinates looks along.
fn clip_direction(clip_to_direction: mat4x4<f32>, device: vec2<f32>) -> vec3<f32> {
    let point = clip_to_direction * vec4<f32>(device, 0.5, 1.0);
    return normalize(point.xyz / point.w);
}

fn weighted_for_resolve(exposed: vec3<f32>) -> vec4<f32> {
    let clamped = min(exposed, vec3<f32>(65504.0));
    return vec4<f32>(clamped / (1.0 + dot(clamped, SKY_LUMINANCE_COEFFICIENTS)), 1.0);
}
