// The sky pass's stages (ADR 0028): Hillaire 2020's transmittance,
// multiple-scattering and sky-view tables and aerial perspective volume, and the light at the ground,
// which Hillaire's code has no stage for. The tables are adapted from his UnrealEngineSkyAtmosphere
// at 183ead5 (MIT, Copyright (c) 2020 Epic Games)
// [ref:hillaire-2020-reference-code-licence], RenderSkyRayMarching.hlsl.
// Every table is relative to the sun's illuminance at the top of the
// atmosphere.

// The multiple-scattering table's directions, an 8 × 8 grid over the sphere.
const MULTIPLE_SCATTERING_DIRECTIONS_SIDE: u32 = 8u;
const MULTIPLE_SCATTERING_DIRECTIONS: u32 = MULTIPLE_SCATTERING_DIRECTIONS_SIDE * MULTIPLE_SCATTERING_DIRECTIONS_SIDE;
const MULTIPLE_SCATTERING_SAMPLES: f32 = 20.0;
// Hillaire's sample counts for the sky view, by the ray's length.
const SKY_VIEW_SAMPLES_MIN: f32 = 4.0;
const SKY_VIEW_SAMPLES_MAX: f32 = 14.0;
// Where in its step a sample stands, as a share of the step: Hillaire's
// [ref:hillaire-2020-sample-in-step], and the sky view's few long steps' own.
const SKY_SAMPLE_OFFSET: f32 = 0.3;
const SKY_VIEW_SAMPLE_OFFSET: f32 = 0.45;
// Longer than any ray through the atmosphere.
const SKY_WHOLE_RAY_KM: f32 = 2.0 * SKY_TOP_RADIUS_KM;

fn sky_sample_multiple_scattering(radius: f32, zenith_cosine: f32) -> vec3<f32> {
    let uv = vec2<f32>(
        sky_texture_coordinate(0.5 + 0.5 * zenith_cosine, f32(SKY_MULTIPLE_SCATTERING_SIZE.x)),
        sky_texture_coordinate(
            clamp((radius - SKY_PLANET_RADIUS_KM) / (SKY_TOP_RADIUS_KM - SKY_PLANET_RADIUS_KM), 0.0, 1.0),
            f32(SKY_MULTIPLE_SCATTERING_SIZE.y)
        )
    );
    return textureSampleLevel(multiple_scattering, sky_sampler, uv, 0.0).rgb;
}

@compute @workgroup_size(SKY_TABLE_TILE_SIZE, SKY_TABLE_TILE_SIZE)
fn build_transmittance(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel.xy >= SKY_TRANSMITTANCE_SIZE) {
        return;
    }
    let radius_and_zenith_cosine = sky_transmittance_radius_and_zenith_cosine((vec2<f32>(texel.xy) + 0.5) / vec2<f32>(SKY_TRANSMITTANCE_SIZE));
    textureStore(transmittance_out, texel.xy, vec4<f32>(exp(-sky_optical_depth(radius_and_zenith_cosine.x, radius_and_zenith_cosine.y)), 1.0));
}

struct ScatteredLuminance {
    luminance: vec3<f32>,
    transmittance: vec3<f32>,
    // Scattering times transmittance integrated, which a unit isotropic
    // second order reaches: Hillaire's f_ms.
    multiple_scattering_as_one: vec3<f32>,
}

// Hillaire's IntegrateScatteredLuminance: from `position`, relative to the
// planet's centre, along `direction` for at most `distance_limit` km, the
// luminance the sun toward `sun` scatters back along it, with `sample_count` samples, or, when
// `variable_samples`, between SKY_VIEW_SAMPLES_MIN and _MAX by the ray's
// length on segments that grow quadratically. `isotropic` takes the uniform
// phase and no multiple scattering, for the multiple-scattering table;
// `ground` adds the ground's light where the ray meets it.
fn integrate_scattered_luminance(
    position: vec3<f32>,
    direction: vec3<f32>,
    sun: vec3<f32>,
    distance_limit: f32,
    sample_count: f32,
    variable_samples: bool,
    isotropic: bool,
    ground: bool
) -> ScatteredLuminance {
    var result = ScatteredLuminance(vec3<f32>(0.0), vec3<f32>(1.0), vec3<f32>(0.0));
    let radius = length(position);
    let zenith_cosine = dot(direction, position) / radius;
    let ray_length = sky_distance_in_atmosphere(radius, zenith_cosine);
    let march_length = min(ray_length, distance_limit);
    if march_length <= 0.0 {
        return result;
    }
    var samples = sample_count;
    var floored_samples = sample_count;
    var floored_length = march_length;
    if variable_samples {
        samples = mix(SKY_VIEW_SAMPLES_MIN, SKY_VIEW_SAMPLES_MAX, clamp(march_length * 0.01, 0.0, 1.0));
        floored_samples = floor(samples);
        floored_length = march_length * floored_samples / samples;
    }
    let sample_offset = select(SKY_SAMPLE_OFFSET, SKY_VIEW_SAMPLE_OFFSET, variable_samples);
    let view_sun_cosine = dot(direction, sun);
    let rayleigh_phase = select(sky_rayleigh_phase(view_sun_cosine), 1.0 / (4.0 * PI), isotropic);
    let mie_phase = select(sky_mie_phase(view_sun_cosine), 1.0 / (4.0 * PI), isotropic);
    for (var step_index = 0.0; step_index < samples; step_index += 1.0) {
        var start = step_index / floored_samples;
        var end = (step_index + 1.0) / floored_samples;
        if variable_samples {
            start = floored_length * start * start;
            end = select(floored_length * end * end, march_length, end > 1.0);
        } else {
            start *= march_length;
            end *= march_length;
        }
        let step_length = end - start;
        let point = position + direction * (start + sample_offset * step_length);
        let point_radius = length(point);
        let medium = sky_medium(point_radius);
        let sun_zenith_cosine = dot(sun, point) / point_radius;
        let sun_transmittance = select(
            sky_sample_transmittance(point_radius, sun_zenith_cosine),
            vec3<f32>(0.0),
            sky_ray_meets_ground(point_radius, sun_zenith_cosine)
        );
        let scattering = medium.rayleigh_scattering + vec3<f32>(medium.mie_scattering);
        var multiple = vec3<f32>(0.0);
        if !isotropic {
            multiple = sky_sample_multiple_scattering(point_radius, sun_zenith_cosine);
        }
        let in_scattered = sun_transmittance
            * (medium.rayleigh_scattering * rayleigh_phase + vec3<f32>(medium.mie_scattering * mie_phase))
            + multiple * scattering;
        let step_transmittance = exp(-medium.extinction * step_length);
        let extinction = max(medium.extinction, vec3<f32>(1e-12));
        result.multiple_scattering_as_one += result.transmittance * (scattering - scattering * step_transmittance) / extinction;
        result.luminance += result.transmittance * (in_scattered - in_scattered * step_transmittance) / extinction;
        result.transmittance *= step_transmittance;
    }
    if ground && sky_ray_meets_ground(radius, zenith_cosine) && ray_length <= distance_limit {
        let up = normalize(position + direction * ray_length);
        let sun_zenith_cosine = dot(sun, up);
        result.luminance += result.transmittance * sky_sample_transmittance(SKY_PLANET_RADIUS_KM, sun_zenith_cosine)
            * max(sun_zenith_cosine, 0.0) * SKY_GROUND_ALBEDO / PI;
    }
    return result;
}

var<workgroup> shared_luminance: array<vec3<f32>, MULTIPLE_SCATTERING_DIRECTIONS>;
var<workgroup> shared_as_one: array<vec3<f32>, MULTIPLE_SCATTERING_DIRECTIONS>;

// Per altitude and sun zenith cosine, the second order's luminance from 64
// directions over the sphere summed into the series L₂ / (1 − f_ms)
// [ref:hillaire-2020-multiple-scattering-lut].
@compute @workgroup_size(1, 1, MULTIPLE_SCATTERING_DIRECTIONS)
fn build_multiple_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let uv = (vec2<f32>(invocation.xy) + 0.5) / vec2<f32>(SKY_MULTIPLE_SCATTERING_SIZE);
    let sun_zenith_cosine = 2.0 * sky_unit_coordinate(uv.x, f32(SKY_MULTIPLE_SCATTERING_SIZE.x)) - 1.0;
    let unit_altitude = clamp(sky_unit_coordinate(uv.y, f32(SKY_MULTIPLE_SCATTERING_SIZE.y)), 0.0, 1.0);
    let radius = SKY_PLANET_RADIUS_KM + 0.01 + unit_altitude * (SKY_TOP_RADIUS_KM - SKY_PLANET_RADIUS_KM - 0.01);
    let sun = vec3<f32>(sqrt(max(1.0 - sun_zenith_cosine * sun_zenith_cosine, 0.0)), sun_zenith_cosine, 0.0);
    let index = invocation.z;
    let side = MULTIPLE_SCATTERING_DIRECTIONS_SIDE;
    let azimuth = 2.0 * PI * (f32(index % side) + 0.5) / f32(side);
    let polar = acos(1.0 - 2.0 * (f32(index / side) + 0.5) / f32(side));
    let direction = vec3<f32>(cos(azimuth) * sin(polar), cos(polar), sin(azimuth) * sin(polar));
    let variable_samples = false;
    let isotropic = true;
    let ground = true;
    let position = vec3<f32>(0.0, radius, 0.0);
    let integrated = integrate_scattered_luminance(position, direction, sun, SKY_WHOLE_RAY_KM, MULTIPLE_SCATTERING_SAMPLES, variable_samples, isotropic, ground);
    shared_luminance[index] = integrated.luminance;
    shared_as_one[index] = integrated.multiple_scattering_as_one;
    workgroupBarrier();
    for (var stride = MULTIPLE_SCATTERING_DIRECTIONS / 2u; stride > 0u; stride >>= 1u) {
        if index < stride {
            shared_luminance[index] += shared_luminance[index + stride];
            shared_as_one[index] += shared_as_one[index + stride];
        }
        workgroupBarrier();
    }
    if index == 0u {
        let count = f32(MULTIPLE_SCATTERING_DIRECTIONS);
        let series = shared_luminance[0] / count / (1.0 - shared_as_one[0] / count);
        textureStore(multiple_scattering_out, invocation.xy, vec4<f32>(series, 1.0));
    }
}

// The sky light's directions, a 16 × 16 grid over the upper hemisphere.
const SKY_LIGHT_DIRECTIONS_SIDE: u32 = 16u;
const SKY_LIGHT_DIRECTIONS_PER_INVOCATION: u32 = SKY_LIGHT_DIRECTIONS_SIDE * SKY_LIGHT_DIRECTIONS_SIDE / MULTIPLE_SCATTERING_DIRECTIONS;

// At the ground, the sky's illuminance on a level surface, its luminance
// integrated over the upper hemisphere from directions spread by its cosine,
// and the sun's: the luminous solar constant times the transmittance toward
// it, none once the ground hides its centre.
@compute @workgroup_size(MULTIPLE_SCATTERING_DIRECTIONS)
fn build_sky_lighting(@builtin(local_invocation_index) index: u32) {
    let radius = sky_camera_radius(0.0);
    let position = vec3<f32>(0.0, radius, 0.0);
    let sun_zenith_cosine = sky.toward_sun.y;
    let sun = vec3<f32>(sqrt(max(1.0 - sun_zenith_cosine * sun_zenith_cosine, 0.0)), sun_zenith_cosine, 0.0);
    let variable_samples = true;
    let isotropic = false;
    let ground = false;
    var luminance = vec3<f32>(0.0);
    for (var each = 0u; each < SKY_LIGHT_DIRECTIONS_PER_INVOCATION; each++) {
        let direction_index = index * SKY_LIGHT_DIRECTIONS_PER_INVOCATION + each;
        let side = SKY_LIGHT_DIRECTIONS_SIDE;
        let azimuth = 2.0 * PI * (f32(direction_index % side) + 0.5) / f32(side);
        let zenith_cosine = sqrt(1.0 - (f32(direction_index / side) + 0.5) / f32(side));
        let zenith_sine = sqrt(1.0 - zenith_cosine * zenith_cosine);
        let direction = vec3<f32>(zenith_sine * cos(azimuth), zenith_cosine, zenith_sine * sin(azimuth));
        luminance += integrate_scattered_luminance(position, direction, sun, SKY_WHOLE_RAY_KM, SKY_VIEW_SAMPLES_MAX, variable_samples, isotropic, ground).luminance;
    }
    shared_luminance[index] = luminance;
    workgroupBarrier();
    for (var stride = MULTIPLE_SCATTERING_DIRECTIONS / 2u; stride > 0u; stride >>= 1u) {
        if index < stride {
            shared_luminance[index] += shared_luminance[index + stride];
        }
        workgroupBarrier();
    }
    if index == 0u {
        let directions = f32(SKY_LIGHT_DIRECTIONS_SIDE * SKY_LIGHT_DIRECTIONS_SIDE);
        let sky_illuminance = PI * shared_luminance[0] / directions * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE;
        let sun_illuminance = select(
            sky_sample_transmittance(radius, sun_zenith_cosine) * SKY_TOP_OF_ATMOSPHERE_ILLUMINANCE,
            vec3<f32>(0.0),
            sky_ray_meets_ground(radius, sun_zenith_cosine)
        );
        sky_lighting_out[0] = vec4<f32>(sky_illuminance, 0.0);
        sky_lighting_out[1] = vec4<f32>(sun_illuminance, 0.0);
    }
}

// The sky around the camera, the sun's azimuth at u = 0, and the ground
// under the horizon.
@compute @workgroup_size(SKY_TABLE_TILE_SIZE, SKY_TABLE_TILE_SIZE)
fn build_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel.xy >= SKY_VIEW_SIZE) {
        return;
    }
    let radius = sky_camera_radius(sky.camera_altitude_km);
    let zenith_and_azimuth_cosines = sky_view_zenith_and_azimuth_cosines(radius, (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(SKY_VIEW_SIZE));
    let zenith_sine = sqrt(max(1.0 - zenith_and_azimuth_cosines.x * zenith_and_azimuth_cosines.x, 0.0));
    let direction = vec3<f32>(
        zenith_sine * zenith_and_azimuth_cosines.y,
        zenith_and_azimuth_cosines.x,
        zenith_sine * sqrt(max(1.0 - zenith_and_azimuth_cosines.y * zenith_and_azimuth_cosines.y, 0.0))
    );
    let sun_zenith_cosine = sky.toward_sun.y;
    let sun = vec3<f32>(sqrt(max(1.0 - sun_zenith_cosine * sun_zenith_cosine, 0.0)), sun_zenith_cosine, 0.0);
    let variable_samples = true;
    let isotropic = false;
    let ground = true;
    let position = vec3<f32>(0.0, radius, 0.0);
    let integrated = integrate_scattered_luminance(position, direction, sun, SKY_WHOLE_RAY_KM, SKY_VIEW_SAMPLES_MAX, variable_samples, isotropic, ground);
    textureStore(sky_view_out, texel.xy, vec4<f32>(integrated.luminance, 1.0));
}

// For each of the volume's view rays across the target, the luminance the
// air scatters toward the camera up to each slice's far end and the mean of
// its transmittance there [ref:hillaire-2020-aerial-perspective-volume],
// from samples that grow with the slice. A ray stops at the ground.
@compute @workgroup_size(SKY_TABLE_TILE_SIZE, SKY_TABLE_TILE_SIZE)
fn build_aerial_perspective(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(texel >= SKY_AERIAL_PERSPECTIVE_SIZE) {
        return;
    }
    let uv = (vec2<f32>(texel.xy) + 0.5) / vec2<f32>(SKY_AERIAL_PERSPECTIVE_SIZE.xy);
    let direction = sky_clip_direction(vec2<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y));
    let position = vec3<f32>(0.0, sky_camera_radius(sky.camera_altitude_km), 0.0);
    let variable_samples = false;
    let isotropic = false;
    let ground = false;
    let integrated = integrate_scattered_luminance(
        position,
        direction,
        sky.toward_sun,
        sky_aerial_perspective_slice_distance(texel.z),
        2.0 * f32(texel.z + 1u),
        variable_samples,
        isotropic,
        ground
    );
    textureStore(aerial_perspective_out, texel, vec4<f32>(integrated.luminance, dot(integrated.transmittance, vec3<f32>(1.0 / 3.0))));
}
