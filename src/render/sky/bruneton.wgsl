// The precomputed tables, adapted from Eric Bruneton's Precomputed
// Atmospheric Scattering, atmosphere/functions.glsl (BSD-3-Clause,
// Copyright (c) 2017 Eric Bruneton): transmittance between points, single
// scattering, the scattering density and multiple scattering of each further
// order, the ground's irradiance, and the lookups a frame makes of them.
// Every table is per unit of the sun's illuminance.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var sky_sampler: sampler;
@group(0) @binding(2) var sky_transmittance: texture_2d<f32>;
@group(0) @binding(3) var single_rayleigh: texture_3d<f32>;
@group(0) @binding(4) var single_mie: texture_3d<f32>;
@group(0) @binding(5) var multiple: texture_3d<f32>;
@group(0) @binding(6) var density: texture_3d<f32>;
@group(0) @binding(7) var ground_irradiance: texture_2d<f32>;
@group(0) @binding(8) var scattering: texture_3d<f32>;
@group(0) @binding(9) var<uniform> precompute_step: PrecomputeStep;
@group(0) @binding(10) var rayleigh_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(11) var mie_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(12) var scattering_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(13) var density_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(14) var multiple_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(15) var irradiance_target: texture_storage_2d<rgba16float, write>;
@group(0) @binding(16) var sky_view_target: texture_storage_2d<rgba16float, write>;
@group(0) @binding(17) var aerial_target: texture_storage_3d<rgba16float, write>;

// The layer of the scattering tables a dispatch writes, and the scattering
// order it computes, 2 for the first past single scattering.
struct PrecomputeStep {
    layer: u32,
    order: u32,
}

struct ScatteringParameters {
    radius: f32,
    cos_view: f32,
    cos_sun: f32,
    cos_view_sun: f32,
    hits_ground: bool,
}

struct SingleScattering {
    rayleigh: vec3<f32>,
    mie: vec3<f32>,
}

const COS_VIEW_SUN_SIZE: u32 = 8u;
const COS_SUN_SIZE: u32 = 32u;
const COS_VIEW_SIZE: u32 = 128u;
const RADIUS_SIZE: u32 = 32u;
const IRRADIANCE_SIZE: vec2<u32> = vec2<u32>(64u, 16u);
// The cosine of the lowest sun the tables hold, 102 degrees from the zenith.
const COS_SUN_MIN: f32 = -0.20791169;
const SCATTERING_STEPS: u32 = 50u;
const DENSITY_DIRECTIONS: u32 = 16u;
const IRRADIANCE_DIRECTIONS: u32 = 32u;

fn clamp_radius(radius: f32) -> f32 {
    return clamp(radius, GROUND_RADIUS_KM, TOP_RADIUS_KM);
}

fn transmittance_to_top(radius: f32, cos_zenith: f32) -> vec3<f32> {
    return textureSampleLevel(sky_transmittance, sky_sampler, transmittance_uv(radius, cos_zenith), 0.0).rgb;
}

fn transmittance_between(radius: f32, cos_view: f32, distance_km: f32, hits_ground: bool) -> vec3<f32> {
    let far_radius = clamp_radius(sqrt(distance_km * distance_km + 2.0 * radius * cos_view * distance_km + radius * radius));
    let far_cos_view = clamp((radius * cos_view + distance_km) / far_radius, -1.0, 1.0);
    if hits_ground {
        return min(
            transmittance_to_top(far_radius, -far_cos_view) / transmittance_to_top(radius, -cos_view),
            vec3<f32>(1.0),
        );
    }
    return min(
        transmittance_to_top(radius, cos_view) / transmittance_to_top(far_radius, far_cos_view),
        vec3<f32>(1.0),
    );
}

fn transmittance_to_sun(radius: f32, cos_sun: f32) -> vec3<f32> {
    let sin_horizon = GROUND_RADIUS_KM / radius;
    let cos_horizon = -sqrt(max(1.0 - sin_horizon * sin_horizon, 0.0));
    return transmittance_to_top(radius, cos_sun) * smoothstep(
        -sin_horizon * SUN_ANGULAR_RADIUS,
        sin_horizon * SUN_ANGULAR_RADIUS,
        cos_sun - cos_horizon,
    );
}

fn distance_to_given_boundary(radius: f32, cos_view: f32, hits_ground: bool) -> f32 {
    if hits_ground {
        return distance_to_ground(radius, cos_view);
    }
    return distance_to_top(radius, cos_view);
}

// How far down the range of sun distances the lowest sun the tables hold
// lies.
fn lowest_sun_unit() -> f32 {
    let nearest = TOP_RADIUS_KM - GROUND_RADIUS_KM;
    let farthest = horizon_distance(TOP_RADIUS_KM);
    return (distance_to_top(GROUND_RADIUS_KM, COS_SUN_MIN) - nearest) / (farthest - nearest);
}

fn scattering_uvwz(parameters: ScatteringParameters) -> vec4<f32> {
    let radius = parameters.radius;
    let top_horizon = horizon_distance(TOP_RADIUS_KM);
    let horizon = horizon_distance(radius);
    let radius_coordinate = texture_coordinate(horizon / top_horizon, RADIUS_SIZE);
    let along = radius * parameters.cos_view;
    let discriminant = along * along - radius * radius + GROUND_RADIUS_KM * GROUND_RADIUS_KM;
    var view_coordinate: f32;
    if parameters.hits_ground {
        let distance_km = -along - sqrt(max(discriminant, 0.0));
        let nearest = radius - GROUND_RADIUS_KM;
        let farthest = horizon;
        var unit = 0.0;
        if farthest != nearest {
            unit = (distance_km - nearest) / (farthest - nearest);
        }
        view_coordinate = 0.5 - 0.5 * texture_coordinate(unit, COS_VIEW_SIZE / 2u);
    } else {
        let distance_km = -along + sqrt(max(discriminant + top_horizon * top_horizon, 0.0));
        let nearest = TOP_RADIUS_KM - radius;
        let farthest = horizon + top_horizon;
        view_coordinate = 0.5
            + 0.5 * texture_coordinate((distance_km - nearest) / (farthest - nearest), COS_VIEW_SIZE / 2u);
    }
    let sun_nearest = TOP_RADIUS_KM - GROUND_RADIUS_KM;
    let sun_unit = (distance_to_top(GROUND_RADIUS_KM, parameters.cos_sun) - sun_nearest) / (top_horizon - sun_nearest);
    let sun_coordinate = texture_coordinate(
        max(1.0 - sun_unit / lowest_sun_unit(), 0.0) / (1.0 + sun_unit),
        COS_SUN_SIZE,
    );
    return vec4<f32>((parameters.cos_view_sun + 1.0) / 2.0, sun_coordinate, view_coordinate, radius_coordinate);
}

fn scattering_parameters(texel: vec3<u32>) -> ScatteringParameters {
    let uvwz = vec4<f32>(
        f32(texel.x / COS_SUN_SIZE) / f32(COS_VIEW_SUN_SIZE - 1u),
        (f32(texel.x % COS_SUN_SIZE) + 0.5) / f32(COS_SUN_SIZE),
        (f32(texel.y) + 0.5) / f32(COS_VIEW_SIZE),
        (f32(texel.z) + 0.5) / f32(RADIUS_SIZE),
    );
    let top_horizon = horizon_distance(TOP_RADIUS_KM);
    let horizon = top_horizon * unit_range(uvwz.w, RADIUS_SIZE);
    var parameters: ScatteringParameters;
    parameters.radius = sqrt(horizon * horizon + GROUND_RADIUS_KM * GROUND_RADIUS_KM);
    let radius = parameters.radius;
    if uvwz.z < 0.5 {
        let nearest = radius - GROUND_RADIUS_KM;
        let distance_km = nearest + (horizon - nearest) * unit_range(1.0 - 2.0 * uvwz.z, COS_VIEW_SIZE / 2u);
        parameters.cos_view = -1.0;
        if distance_km > 0.0 {
            parameters.cos_view = clamp(
                -(horizon * horizon + distance_km * distance_km) / (2.0 * radius * distance_km),
                -1.0,
                1.0,
            );
        }
        parameters.hits_ground = true;
    } else {
        let nearest = TOP_RADIUS_KM - radius;
        let farthest = horizon + top_horizon;
        let distance_km = nearest + (farthest - nearest) * unit_range(2.0 * uvwz.z - 1.0, COS_VIEW_SIZE / 2u);
        parameters.cos_view = 1.0;
        if distance_km > 0.0 {
            parameters.cos_view = clamp(
                (top_horizon * top_horizon - horizon * horizon - distance_km * distance_km)
                    / (2.0 * radius * distance_km),
                -1.0,
                1.0,
            );
        }
        parameters.hits_ground = false;
    }
    let sun_coordinate = unit_range(uvwz.y, COS_SUN_SIZE);
    let sun_nearest = TOP_RADIUS_KM - GROUND_RADIUS_KM;
    let lowest = lowest_sun_unit();
    let sun_unit = (lowest - sun_coordinate * lowest) / (1.0 + sun_coordinate * lowest);
    let sun_distance_km = sun_nearest + min(sun_unit, lowest) * (top_horizon - sun_nearest);
    parameters.cos_sun = 1.0;
    if sun_distance_km > 0.0 {
        parameters.cos_sun = clamp(
            (top_horizon * top_horizon - sun_distance_km * sun_distance_km)
                / (2.0 * GROUND_RADIUS_KM * sun_distance_km),
            -1.0,
            1.0,
        );
    }
    let cos_view = parameters.cos_view;
    let cos_sun = parameters.cos_sun;
    let spread = sqrt((1.0 - cos_view * cos_view) * (1.0 - cos_sun * cos_sun));
    parameters.cos_view_sun = clamp(
        clamp(uvwz.x * 2.0 - 1.0, -1.0, 1.0),
        cos_view * cos_sun - spread,
        cos_view * cos_sun + spread,
    );
    return parameters;
}

// The table's value at `parameters`, blended across the two layers of the
// view-sun cosine its width packs.
fn scattering_at(table: texture_3d<f32>, parameters: ScatteringParameters) -> vec4<f32> {
    let uvwz = scattering_uvwz(parameters);
    let across = uvwz.x * f32(COS_VIEW_SUN_SIZE - 1u);
    let cell = floor(across);
    let blend = across - cell;
    let first = vec3<f32>((cell + uvwz.y) / f32(COS_VIEW_SUN_SIZE), uvwz.z, uvwz.w);
    let second = vec3<f32>((cell + 1.0 + uvwz.y) / f32(COS_VIEW_SUN_SIZE), uvwz.z, uvwz.w);
    return textureSampleLevel(table, sky_sampler, first, 0.0) * (1.0 - blend)
        + textureSampleLevel(table, sky_sampler, second, 0.0) * blend;
}

// The luminance of the order before the one a step computes.
fn previous_order(parameters: ScatteringParameters) -> vec3<f32> {
    if precompute_step.order == 2u {
        return scattering_at(single_rayleigh, parameters).rgb * rayleigh_phase(parameters.cos_view_sun)
            + scattering_at(single_mie, parameters).rgb * mie_phase(parameters.cos_view_sun);
    }
    return scattering_at(multiple, parameters).rgb;
}

fn irradiance_uv(radius: f32, cos_sun: f32) -> vec2<f32> {
    return vec2<f32>(
        texture_coordinate(cos_sun * 0.5 + 0.5, IRRADIANCE_SIZE.x),
        texture_coordinate((radius - GROUND_RADIUS_KM) / (TOP_RADIUS_KM - GROUND_RADIUS_KM), IRRADIANCE_SIZE.y),
    );
}

// The radius and the sun's zenith cosine a texel of the irradiance table
// holds.
fn irradiance_parameters(texel: vec2<u32>) -> vec2<f32> {
    let uv = (vec2<f32>(texel) + 0.5) / vec2<f32>(IRRADIANCE_SIZE);
    return vec2<f32>(
        GROUND_RADIUS_KM + unit_range(uv.y, IRRADIANCE_SIZE.y) * (TOP_RADIUS_KM - GROUND_RADIUS_KM),
        clamp(2.0 * unit_range(uv.x, IRRADIANCE_SIZE.x) - 1.0, -1.0, 1.0),
    );
}

@compute @workgroup_size(8, 8)
fn direct_irradiance(@builtin(global_invocation_id) texel: vec3<u32>) {
    let parameters = irradiance_parameters(texel.xy);
    let cos_sun = parameters.y;
    var cos_factor = cos_sun;
    if cos_sun < -SUN_ANGULAR_RADIUS {
        cos_factor = 0.0;
    } else if cos_sun <= SUN_ANGULAR_RADIUS {
        cos_factor = (cos_sun + SUN_ANGULAR_RADIUS) * (cos_sun + SUN_ANGULAR_RADIUS) / (4.0 * SUN_ANGULAR_RADIUS);
    }
    let irradiance = transmittance_to_top(parameters.x, cos_sun) * cos_factor;
    textureStore(irradiance_target, texel.xy, vec4<f32>(irradiance, 1.0));
}

fn single_scattering(parameters: ScatteringParameters) -> SingleScattering {
    let radius = parameters.radius;
    let step_km = distance_to_given_boundary(radius, parameters.cos_view, parameters.hits_ground) / f32(SCATTERING_STEPS);
    var rayleigh = vec3<f32>(0.0);
    var mie = vec3<f32>(0.0);
    for (var index = 0u; index <= SCATTERING_STEPS; index++) {
        let distance_km = f32(index) * step_km;
        let far_radius = clamp_radius(sqrt(distance_km * distance_km + 2.0 * radius * parameters.cos_view * distance_km + radius * radius));
        let far_cos_sun = clamp((radius * parameters.cos_sun + distance_km * parameters.cos_view_sun) / far_radius, -1.0, 1.0);
        let transmittance = transmittance_between(radius, parameters.cos_view, distance_km, parameters.hits_ground)
            * transmittance_to_sun(far_radius, far_cos_sun);
        let weight = select(1.0, 0.5, index == 0u || index == SCATTERING_STEPS);
        let altitude_km = far_radius - GROUND_RADIUS_KM;
        rayleigh += transmittance * exp(-altitude_km / RAYLEIGH_SCALE_HEIGHT_KM) * weight;
        mie += transmittance * exp(-altitude_km / MIE_SCALE_HEIGHT_KM) * weight;
    }
    return SingleScattering(rayleigh * step_km * RAYLEIGH_SCATTERING, mie * step_km * MIE_SCATTERING);
}

@compute @workgroup_size(8, 8, 1)
fn build_single_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, precompute_step.layer);
    let single = single_scattering(scattering_parameters(texel));
    textureStore(rayleigh_target, texel, vec4<f32>(single.rayleigh, 1.0));
    textureStore(mie_target, texel, vec4<f32>(single.mie, 1.0));
    textureStore(scattering_target, texel, vec4<f32>(single.rayleigh, single.mie.r));
}

@compute @workgroup_size(8, 8, 1)
fn build_scattering_density(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, precompute_step.layer);
    let parameters = scattering_parameters(texel);
    let radius = parameters.radius;
    let cos_view = parameters.cos_view;
    let cos_sun = parameters.cos_sun;
    let view = vec3<f32>(sqrt(1.0 - cos_view * cos_view), 0.0, cos_view);
    var sun_across = 0.0;
    if view.x != 0.0 {
        sun_across = (parameters.cos_view_sun - cos_view * cos_sun) / view.x;
    }
    let sun = vec3<f32>(sun_across, sqrt(max(1.0 - sun_across * sun_across - cos_sun * cos_sun, 0.0)), cos_sun);
    let angle_step = SKY_PI / f32(DENSITY_DIRECTIONS);
    let medium = medium_at(radius);
    var scattered = vec3<f32>(0.0);
    for (var polar_index = 0u; polar_index < DENSITY_DIRECTIONS; polar_index++) {
        let polar = (f32(polar_index) + 0.5) * angle_step;
        let cos_polar = cos(polar);
        let sin_polar = sin(polar);
        let hits_ground = ray_hits_ground(radius, cos_polar);
        var ground_distance_km = 0.0;
        var ground_transmittance = vec3<f32>(0.0);
        var ground_albedo = 0.0;
        if hits_ground {
            ground_distance_km = distance_to_ground(radius, cos_polar);
            ground_transmittance = transmittance_between(radius, cos_polar, ground_distance_km, true);
            ground_albedo = GROUND_ALBEDO;
        }
        for (var azimuth_index = 0u; azimuth_index < 2u * DENSITY_DIRECTIONS; azimuth_index++) {
            let azimuth = (f32(azimuth_index) + 0.5) * angle_step;
            let incident = vec3<f32>(cos(azimuth) * sin_polar, sin(azimuth) * sin_polar, cos_polar);
            let solid_angle = angle_step * angle_step * sin_polar;
            let incoming = ScatteringParameters(radius, cos_polar, cos_sun, dot(sun, incident), hits_ground);
            var incident_luminance = previous_order(incoming);
            let ground_normal = normalize(vec3<f32>(0.0, 0.0, radius) + incident * ground_distance_km);
            let ground_uv = irradiance_uv(GROUND_RADIUS_KM, dot(ground_normal, sun));
            let on_ground = textureSampleLevel(ground_irradiance, sky_sampler, ground_uv, 0.0).rgb;
            incident_luminance += ground_transmittance * ground_albedo / SKY_PI * on_ground;
            let cos_scatter = dot(view, incident);
            scattered += incident_luminance * solid_angle
                * (medium.rayleigh_scattering * rayleigh_phase(cos_scatter)
                    + medium.mie_scattering * mie_phase(cos_scatter));
        }
    }
    textureStore(density_target, texel, vec4<f32>(scattered, 1.0));
}

@compute @workgroup_size(8, 8)
fn indirect_irradiance(@builtin(global_invocation_id) texel: vec3<u32>) {
    let parameters = irradiance_parameters(texel.xy);
    let cos_sun = parameters.y;
    let sun = vec3<f32>(sqrt(1.0 - cos_sun * cos_sun), 0.0, cos_sun);
    let angle_step = SKY_PI / f32(IRRADIANCE_DIRECTIONS);
    var irradiance = vec3<f32>(0.0);
    for (var polar_index = 0u; polar_index < IRRADIANCE_DIRECTIONS / 2u; polar_index++) {
        let polar = (f32(polar_index) + 0.5) * angle_step;
        for (var azimuth_index = 0u; azimuth_index < 2u * IRRADIANCE_DIRECTIONS; azimuth_index++) {
            let azimuth = (f32(azimuth_index) + 0.5) * angle_step;
            let incident = vec3<f32>(cos(azimuth) * sin(polar), sin(azimuth) * sin(polar), cos(polar));
            let incoming = ScatteringParameters(parameters.x, incident.z, cos_sun, dot(incident, sun), false);
            irradiance += previous_order(incoming) * incident.z * angle_step * angle_step * sin(polar);
        }
    }
    textureStore(irradiance_target, texel.xy, vec4<f32>(irradiance, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn build_multiple_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let texel = vec3<u32>(invocation.xy, precompute_step.layer);
    let parameters = scattering_parameters(texel);
    let radius = parameters.radius;
    let step_km = distance_to_given_boundary(radius, parameters.cos_view, parameters.hits_ground) / f32(SCATTERING_STEPS);
    var scattered = vec3<f32>(0.0);
    for (var index = 0u; index <= SCATTERING_STEPS; index++) {
        let distance_km = f32(index) * step_km;
        let far_radius = clamp_radius(sqrt(distance_km * distance_km + 2.0 * radius * parameters.cos_view * distance_km + radius * radius));
        let incoming = ScatteringParameters(
            far_radius,
            clamp((radius * parameters.cos_view + distance_km) / far_radius, -1.0, 1.0),
            clamp((radius * parameters.cos_sun + distance_km * parameters.cos_view_sun) / far_radius, -1.0, 1.0),
            parameters.cos_view_sun,
            parameters.hits_ground,
        );
        let weight = select(1.0, 0.5, index == 0u || index == SCATTERING_STEPS);
        scattered += scattering_at(density, incoming).rgb
            * transmittance_between(radius, parameters.cos_view, distance_km, parameters.hits_ground)
            * step_km * weight;
    }
    textureStore(multiple_target, texel, vec4<f32>(scattered, 1.0));
    let sum = textureLoad(scattering, texel, 0)
        + vec4<f32>(scattered / rayleigh_phase(parameters.cos_view_sun), 0.0);
    textureStore(scattering_target, texel, sum);
}

// Single Mie scattering, which the combined table holds one channel of.
fn single_mie_of(combined: vec4<f32>) -> vec3<f32> {
    if combined.r <= 0.0 {
        return vec3<f32>(0.0);
    }
    return combined.rgb * combined.a / combined.r * (RAYLEIGH_SCATTERING.r / RAYLEIGH_SCATTERING);
}

// The sky's luminance along `direction` from `radius` above the planet's
// centre, y up, per unit of the sun's illuminance.
fn sky_luminance(radius: f32, direction: vec3<f32>, sun_direction: vec3<f32>) -> vec3<f32> {
    let cos_view_sun = dot(direction, sun_direction);
    let parameters = ScatteringParameters(
        radius,
        direction.y,
        sun_direction.y,
        cos_view_sun,
        ray_hits_ground(radius, direction.y),
    );
    let combined = scattering_at(scattering, parameters);
    return combined.rgb * rayleigh_phase(cos_view_sun) + single_mie_of(combined) * mie_phase(cos_view_sun);
}

// The luminance scattered toward `radius` over `distance_km` of `direction`,
// and what the stretch lets through.
fn luminance_to_point(radius: f32, direction: vec3<f32>, sun_direction: vec3<f32>, distance_km: f32) -> Scattered {
    let cos_view = direction.y;
    let cos_sun = sun_direction.y;
    let cos_view_sun = dot(direction, sun_direction);
    let hits_ground = ray_hits_ground(radius, cos_view);
    let transmittance = transmittance_between(radius, cos_view, distance_km, hits_ground);
    let near = scattering_at(scattering, ScatteringParameters(radius, cos_view, cos_sun, cos_view_sun, hits_ground));
    let far_radius = clamp_radius(sqrt(distance_km * distance_km + 2.0 * radius * cos_view * distance_km + radius * radius));
    let far = scattering_at(scattering, ScatteringParameters(
        far_radius,
        (radius * cos_view + distance_km) / far_radius,
        (radius * cos_sun + distance_km * cos_view_sun) / far_radius,
        cos_view_sun,
        hits_ground,
    ));
    let between = near - vec4<f32>(transmittance, transmittance.r) * far;
    let single_mie = single_mie_of(between) * smoothstep(0.0, 0.01, cos_sun);
    let luminance = between.rgb * rayleigh_phase(cos_view_sun) + single_mie * mie_phase(cos_view_sun);
    return Scattered(max(luminance, vec3<f32>(0.0)), transmittance);
}

@compute @workgroup_size(8, 8)
fn fill_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel.xy >= SKY_VIEW_SIZE) {
        return;
    }
    let uv = (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(SKY_VIEW_SIZE);
    let direction = sky_view_direction(uv, sky.sun_direction, sky.camera_radius_km);
    let luminance = sky_luminance(sky.camera_radius_km, direction, sky.sun_direction);
    let exposed = min(luminance * sky.exposed_sun_illuminance, vec3<f32>(65504.0));
    textureStore(sky_view_target, texel.xy, vec4<f32>(exposed, 1.0));
}

@compute @workgroup_size(4, 4, 4)
fn fill_aerial(@builtin(global_invocation_id) texel: vec3<u32>) {
    let device = (vec2<f32>(texel.xy) + 0.5) / f32(AERIAL_SIZE) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let direction = clip_direction(sky.clip_to_direction, device);
    let radius = sky.camera_radius_km;
    let slice_km = (f32(texel.z) + 0.5) / f32(AERIAL_SIZE) * AERIAL_RANGE_KM;
    let reach_km = min(slice_km, distance_to_boundary(radius, direction.y));
    let scattered = luminance_to_point(radius, direction, sky.sun_direction, reach_km);
    let exposed = min(scattered.luminance * sky.exposed_sun_illuminance, vec3<f32>(65504.0));
    let transmittance = dot(scattered.transmittance, vec3<f32>(1.0 / 3.0));
    textureStore(aerial_target, texel, vec4<f32>(exposed, transmittance));
}

@fragment
fn fs_sky_bruneton(in: SkyVertex) -> @location(0) vec4<f32> {
    let direction = clip_direction(sky.clip_to_direction, in.device);
    let luminance = sky_luminance(sky.camera_radius_km, direction, sky.sun_direction);
    return weighted_for_resolve(luminance * sky.exposed_sun_illuminance);
}
