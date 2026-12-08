// The small tables: transmittance, multiple scattering, sky-view and the
// aerial perspective volume, adapted from Sébastien Hillaire's
// UnrealEngineSkyAtmosphere (MIT). The sky-view table and the volume hold
// exposed luminance; the others are per unit of the sun's illuminance.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var sky_sampler: sampler;
@group(0) @binding(2) var sky_transmittance: texture_2d<f32>;
@group(0) @binding(3) var sky_multiple_scattering: texture_2d<f32>;
@group(0) @binding(4) var transmittance_target: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var multiple_scattering_target: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var sky_view_target: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var aerial_target: texture_storage_3d<rgba16float, write>;
@group(0) @binding(8) var fitted_table: texture_2d<f32>;

override TRANSMITTANCE_STEPS: u32 = 40u;

const MULTIPLE_SCATTERING_DIRECTIONS_PER_AXIS: u32 = 8u;
const MULTIPLE_SCATTERING_STEPS: u32 = 20u;
const SKY_VIEW_STEPS: u32 = 32u;

@compute @workgroup_size(8, 8)
fn build_transmittance(@builtin(global_invocation_id) texel: vec3<u32>) {
    let uv = (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(TRANSMITTANCE_SIZE);
    let parameters = transmittance_parameters(uv);
    let radius = parameters.x;
    let cos_zenith = parameters.y;
    let step_km = distance_to_top(radius, cos_zenith) / f32(TRANSMITTANCE_STEPS);
    var optical_depth = vec3<f32>(0.0);
    for (var index = 0u; index <= TRANSMITTANCE_STEPS; index++) {
        let distance_km = f32(index) * step_km;
        let sample_radius = sqrt(distance_km * distance_km + 2.0 * radius * cos_zenith * distance_km + radius * radius);
        let weight = select(1.0, 0.5, index == 0u || index == TRANSMITTANCE_STEPS);
        optical_depth += medium_at(sample_radius).extinction * weight * step_km;
    }
    textureStore(transmittance_target, texel.xy, vec4<f32>(exp(-optical_depth), 1.0));
}

// What reaches `radius` of the sun's light from where its zenith cosine is
// `cos_sun_zenith`, none past the horizon.
fn sun_transmittance(radius: f32, cos_sun_zenith: f32) -> vec3<f32> {
    let uv = transmittance_uv(clamp(radius, GROUND_RADIUS_KM, TOP_RADIUS_KM), cos_sun_zenith);
    let to_top = textureSampleLevel(sky_transmittance, sky_sampler, uv, 0.0).rgb;
    return select(to_top, vec3<f32>(0.0), ray_hits_ground(radius, cos_sun_zenith));
}

@compute @workgroup_size(8, 8)
fn build_multiple_scattering(@builtin(global_invocation_id) texel: vec3<u32>) {
    let uv = (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(MULTIPLE_SCATTERING_SIZE);
    let cos_sun_zenith = unit_range(uv.x, MULTIPLE_SCATTERING_SIZE.x) * 2.0 - 1.0;
    let radius = GROUND_RADIUS_KM
        + unit_range(uv.y, MULTIPLE_SCATTERING_SIZE.y) * (TOP_RADIUS_KM - GROUND_RADIUS_KM);
    let origin = vec3<f32>(0.0, radius, 0.0);
    let sun_direction = vec3<f32>(sqrt(max(1.0 - cos_sun_zenith * cos_sun_zenith, 0.0)), cos_sun_zenith, 0.0);
    let per_axis = MULTIPLE_SCATTERING_DIRECTIONS_PER_AXIS;
    var second_order = vec3<f32>(0.0);
    var transfer = vec3<f32>(0.0);
    for (var index = 0u; index < per_axis * per_axis; index++) {
        let azimuth = 2.0 * SKY_PI * (f32(index % per_axis) + 0.5) / f32(per_axis);
        let cos_polar = 1.0 - 2.0 * (f32(index / per_axis) + 0.5) / f32(per_axis);
        let sin_polar = sqrt(max(1.0 - cos_polar * cos_polar, 0.0));
        let direction = vec3<f32>(cos(azimuth) * sin_polar, cos_polar, sin(azimuth) * sin_polar);
        let hits_ground = ray_hits_ground(radius, cos_polar);
        let reach_km = distance_to_boundary(radius, cos_polar);
        let step_km = reach_km / f32(MULTIPLE_SCATTERING_STEPS);
        var throughput = vec3<f32>(1.0);
        for (var step_index = 0u; step_index < MULTIPLE_SCATTERING_STEPS; step_index++) {
            let position = origin + direction * ((f32(step_index) + 0.3) * step_km);
            let sample_radius = length(position);
            let medium = medium_at(sample_radius);
            let scattering = medium.rayleigh_scattering + vec3<f32>(medium.mie_scattering);
            let sunlight = sun_transmittance(sample_radius, dot(position, sun_direction) / sample_radius);
            let step_transmittance = exp(-medium.extinction * step_km);
            let integral = (1.0 - step_transmittance) / medium.extinction;
            second_order += throughput * sunlight * scattering / (4.0 * SKY_PI) * integral;
            transfer += throughput * scattering * integral;
            throughput *= step_transmittance;
        }
        if hits_ground {
            let ground = origin + direction * reach_km;
            let cos_ground_sun = dot(ground, sun_direction) / length(ground);
            second_order += throughput * sun_transmittance(GROUND_RADIUS_KM, cos_ground_sun)
                * max(cos_ground_sun, 0.0) * GROUND_ALBEDO / SKY_PI;
        }
    }
    let directions = f32(per_axis * per_axis);
    let every_order = second_order / directions / (1.0 - transfer / directions);
    textureStore(multiple_scattering_target, texel.xy, vec4<f32>(every_order, 1.0));
}

fn multiple_scattering_at(radius: f32, cos_sun_zenith: f32) -> vec3<f32> {
    let height = clamp((radius - GROUND_RADIUS_KM) / (TOP_RADIUS_KM - GROUND_RADIUS_KM), 0.0, 1.0);
    let uv = vec2<f32>(
        texture_coordinate(cos_sun_zenith * 0.5 + 0.5, MULTIPLE_SCATTERING_SIZE.x),
        texture_coordinate(height, MULTIPLE_SCATTERING_SIZE.y),
    );
    return textureSampleLevel(sky_multiple_scattering, sky_sampler, uv, 0.0).rgb;
}

// The luminance scattered toward `origin` along `reach_km` of `direction`,
// per unit of the sun's illuminance, and what the stretch lets through.
// Steps lengthen with distance, as the medium thins.
fn march(origin: vec3<f32>, direction: vec3<f32>, sun_direction: vec3<f32>, reach_km: f32, steps: u32) -> Scattered {
    let cos_view_sun = dot(direction, sun_direction);
    let rayleigh = rayleigh_phase(cos_view_sun);
    let mie = mie_phase(cos_view_sun);
    var scattered = Scattered(vec3<f32>(0.0), vec3<f32>(1.0));
    for (var index = 0u; index < steps; index++) {
        let start = f32(index) / f32(steps);
        let end = f32(index + 1u) / f32(steps);
        let start_km = start * start * reach_km;
        let step_km = end * end * reach_km - start_km;
        let position = origin + direction * (start_km + 0.3 * step_km);
        let radius = length(position);
        let medium = medium_at(radius);
        let cos_sun_zenith = dot(position, sun_direction) / radius;
        let scattering = medium.rayleigh_scattering + vec3<f32>(medium.mie_scattering);
        let source = sun_transmittance(radius, cos_sun_zenith)
            * (medium.rayleigh_scattering * rayleigh + medium.mie_scattering * mie)
            + multiple_scattering_at(radius, cos_sun_zenith) * scattering;
        let step_transmittance = exp(-medium.extinction * step_km);
        scattered.luminance += scattered.transmittance * source * (1.0 - step_transmittance) / medium.extinction;
        scattered.transmittance *= step_transmittance;
    }
    return scattered;
}

@compute @workgroup_size(8, 8)
fn build_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel.xy >= SKY_VIEW_SIZE) {
        return;
    }
    let uv = (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(SKY_VIEW_SIZE);
    let radius = sky.camera_radius_km;
    let direction = sky_view_direction(uv, sky.sun_direction, radius);
    let reach_km = distance_to_boundary(radius, direction.y);
    let scattered = march(vec3<f32>(0.0, radius, 0.0), direction, sky.sun_direction, reach_km, SKY_VIEW_STEPS);
    let exposed = min(scattered.luminance * sky.exposed_sun_illuminance, vec3<f32>(65504.0));
    textureStore(sky_view_target, texel.xy, vec4<f32>(exposed, 1.0));
}

@compute @workgroup_size(8, 8)
fn build_sky_view_fitted(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel.xy >= SKY_VIEW_SIZE) {
        return;
    }
    let fitted = textureLoad(fitted_table, texel.xy, 0).rgb;
    let exposed_illuminance = dot(sky.exposed_sun_illuminance, SKY_LUMINANCE_COEFFICIENTS);
    textureStore(sky_view_target, texel.xy, vec4<f32>(min(fitted * exposed_illuminance, vec3<f32>(65504.0)), 1.0));
}

@compute @workgroup_size(4, 4, 4)
fn build_aerial(@builtin(global_invocation_id) texel: vec3<u32>) {
    let device = (vec2<f32>(texel.xy) + 0.5) / f32(AERIAL_SIZE) * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    let direction = clip_direction(sky.clip_to_direction, device);
    let radius = sky.camera_radius_km;
    let slice_km = (f32(texel.z) + 0.5) / f32(AERIAL_SIZE) * AERIAL_RANGE_KM;
    let reach_km = min(slice_km, distance_to_boundary(radius, direction.y));
    let scattered = march(vec3<f32>(0.0, radius, 0.0), direction, sky.sun_direction, reach_km, texel.z + 1u);
    let exposed = min(scattered.luminance * sky.exposed_sun_illuminance, vec3<f32>(65504.0));
    let transmittance = dot(scattered.transmittance, vec3<f32>(1.0 / 3.0));
    textureStore(aerial_target, texel, vec4<f32>(exposed, transmittance));
}
