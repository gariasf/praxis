// Hillaire 2020's tables, rebuilt each frame: transmittance, multiple
// scattering, the sky view and the aerial-perspective volume; and the sky's
// light at the ground, which every sky model's frame ends with. Adapted
// from Hillaire's UnrealEngineSkyAtmosphere at 183ead5 (MIT, Copyright (c)
// 2020 Epic Games), RenderSkyRayMarching.hlsl and RenderSkyCommon.hlsl.
// The prototype's own bindings, each entry point's bind group holding only
// those it uses.

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var sky_sampler: sampler;
@group(0) @binding(2) var sky_transmittance: texture_2d<f32>;
@group(0) @binding(3) var multiple_scattering: texture_2d<f32>;
@group(0) @binding(4) var sky_view: texture_2d<f32>;
@group(0) @binding(5) var transmittance_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var multiple_scattering_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(7) var sky_view_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(8) var aerial_perspective_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(9) var<storage, read_write> sky_lighting_out: array<vec4<f32>, 2>;

const TRANSMITTANCE_SAMPLES: u32 = 64u;
const MULTIPLE_SCATTERING_DIRECTIONS: u32 = 64u;
const MULTIPLE_SCATTERING_SAMPLES: f32 = 20.0;
// Hillaire's reference code's sample counts for the sky view, by the ray's length.
const SKY_VIEW_SAMPLES_MIN: f32 = 4.0;
const SKY_VIEW_SAMPLES_MAX: f32 = 14.0;
const IRRADIANCE_DIRECTIONS_PER_THREAD: u32 = 4u;

fn sky_sample_multiple_scattering(radius: f32, mu: f32) -> vec3<f32> {
    let uv = vec2<f32>(
        sky_texture_coordinate(0.5 + 0.5 * mu, SKY_MULTIPLE_SCATTERING_SIZE.x),
        sky_texture_coordinate(
            clamp((radius - SKY_PLANET_RADIUS) / (SKY_TOP_RADIUS - SKY_PLANET_RADIUS), 0.0, 1.0),
            SKY_MULTIPLE_SCATTERING_SIZE.y
        )
    );
    return textureSampleLevel(multiple_scattering, sky_sampler, uv, 0.0).rgb;
}

@compute @workgroup_size(8, 8)
fn build_transmittance(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= SKY_TRANSMITTANCE_SIZE) {
        return;
    }
    let radius_mu = sky_transmittance_radius_mu((vec2<f32>(texel.xy) + 0.5) / SKY_TRANSMITTANCE_SIZE);
    let radius = radius_mu.x;
    let mu = radius_mu.y;
    let ray_length = sky_distance_to_top(radius, mu);
    let step = ray_length / f32(TRANSMITTANCE_SAMPLES);
    var optical_depth = vec3<f32>(0.0);
    for (var step_index = 0u; step_index < TRANSMITTANCE_SAMPLES; step_index++) {
        let t = (f32(step_index) + 0.5) * step;
        let sample_radius = sqrt(t * t + 2.0 * radius * mu * t + radius * radius);
        optical_depth += sky_medium(sample_radius).extinction * step;
    }
    textureStore(transmittance_out, texel.xy, vec4<f32>(exp(-optical_depth), 1.0));
}

struct ScatteredLuminance {
    luminance: vec3<f32>,
    transmittance: vec3<f32>,
    // The integral of scattering times transmittance, which a unit
    // isotropic second order reaches (Hillaire's f_ms).
    multiple_scattering_as_one: vec3<f32>,
}

// Hillaire's IntegrateScatteredLuminance: from `position`, in a frame whose
// origin is the planet's centre, along `direction`, the luminance the sun
// along `sun` scatters toward it, relative to the sun's illuminance, up to
// `distance_limit` km, with `sample_count` samples, or by the ray's length
// between SKY_VIEW_SAMPLES_MIN and _MAX when `variable_samples`, each placed
// at 0.3 of a segment whose length grows quadratically. `isotropic` takes
// the uniform phase and no multiple scattering, for the multiple-scattering
// table; `ground` adds the ground's light where the ray meets it.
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
    let mu = dot(direction, position) / radius;
    let meets_ground = sky_ray_meets_ground(radius, mu);
    let ray_length = sky_distance_in_atmosphere(radius, mu);
    let t_max = min(ray_length, distance_limit);
    if t_max <= 0.0 {
        return result;
    }
    var samples = sample_count;
    var t_max_floor = t_max;
    if variable_samples {
        let count = mix(SKY_VIEW_SAMPLES_MIN, SKY_VIEW_SAMPLES_MAX, clamp(t_max * 0.01, 0.0, 1.0));
        samples = floor(count);
        t_max_floor = t_max * samples / count;
    }
    let cos_view_sun = dot(direction, sun);
    let rayleigh_phase = select(sky_rayleigh_phase(cos_view_sun), 1.0 / (4.0 * SKY_PI), isotropic);
    let mie_phase = select(sky_mie_phase(cos_view_sun), 1.0 / (4.0 * SKY_PI), isotropic);
    for (var step_index = 0.0; step_index < samples; step_index += 1.0) {
        var t0 = step_index / samples;
        var t1 = (step_index + 1.0) / samples;
        if variable_samples {
            t0 = t_max_floor * t0 * t0;
            t1 = select(t_max_floor * t1 * t1, t_max, step_index + 1.0 >= samples);
        } else {
            t0 *= t_max;
            t1 *= t_max;
        }
        let dt = t1 - t0;
        let t = t0 + 0.3 * dt;
        let point = position + direction * t;
        let point_radius = length(point);
        let up = point / point_radius;
        let medium = sky_medium(point_radius);
        let sun_mu = dot(sun, up);
        let sun_transmittance = select(
            sky_sample_transmittance(point_radius, sun_mu),
            vec3<f32>(0.0),
            sky_ray_meets_ground(point_radius, sun_mu)
        );
        let scattering = medium.rayleigh_scattering + vec3<f32>(medium.mie_scattering);
        var multiple = vec3<f32>(0.0);
        if !isotropic {
            multiple = sky_sample_multiple_scattering(point_radius, sun_mu);
        }
        let phase_times_scattering = medium.rayleigh_scattering * rayleigh_phase
            + vec3<f32>(medium.mie_scattering * mie_phase);
        let in_scattered = sun_transmittance * phase_times_scattering + multiple * scattering;
        let step_transmittance = exp(-medium.extinction * dt);
        let extinction = max(medium.extinction, vec3<f32>(1e-12));
        result.multiple_scattering_as_one += result.transmittance
            * (scattering - scattering * step_transmittance) / extinction;
        result.luminance += result.transmittance * (in_scattered - in_scattered * step_transmittance) / extinction;
        result.transmittance *= step_transmittance;
    }
    if ground && meets_ground && ray_length <= distance_limit {
        let point = position + direction * ray_length;
        let up = normalize(point);
        let sun_mu = dot(sun, up);
        let sun_transmittance = sky_sample_transmittance(SKY_PLANET_RADIUS, sun_mu);
        result.luminance += result.transmittance * sun_transmittance * max(sun_mu, 0.0)
            * SKY_GROUND_ALBEDO / SKY_PI;
    }
    return result;
}

var<workgroup> shared_luminance: array<vec3<f32>, MULTIPLE_SCATTERING_DIRECTIONS>;
var<workgroup> shared_as_one: array<vec3<f32>, MULTIPLE_SCATTERING_DIRECTIONS>;

// Hillaire's multiple-scattering table: for each altitude and sun zenith
// cosine, the second order's luminance from 64 directions over the sphere
// summed into the infinite series L2 / (1 − f_ms).
@compute @workgroup_size(1, 1, MULTIPLE_SCATTERING_DIRECTIONS)
fn build_multiple_scattering(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let uv = (vec2<f32>(invocation.xy) + 0.5) / SKY_MULTIPLE_SCATTERING_SIZE;
    let unit = vec2<f32>(
        sky_unit_coordinate(uv.x, SKY_MULTIPLE_SCATTERING_SIZE.x),
        sky_unit_coordinate(uv.y, SKY_MULTIPLE_SCATTERING_SIZE.y)
    );
    let sun_mu = 2.0 * unit.x - 1.0;
    let radius = SKY_PLANET_RADIUS + 0.01 + clamp(unit.y, 0.0, 1.0) * (SKY_TOP_RADIUS - SKY_PLANET_RADIUS - 0.01);
    let sun = vec3<f32>(sqrt(max(1.0 - sun_mu * sun_mu, 0.0)), sun_mu, 0.0);
    let index = invocation.z;
    let side = 8u;
    let random_a = (f32(index % side) + 0.5) / f32(side);
    let random_b = (f32(index / side) + 0.5) / f32(side);
    let theta = 2.0 * SKY_PI * random_a;
    let phi = acos(1.0 - 2.0 * random_b);
    let direction = vec3<f32>(cos(theta) * sin(phi), cos(phi), sin(theta) * sin(phi));
    let integrated = integrate_scattered_luminance(
        vec3<f32>(0.0, radius, 0.0),
        direction,
        sun,
        1e9,
        MULTIPLE_SCATTERING_SAMPLES,
        false,
        true,
        true
    );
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
        let as_one = shared_as_one[0] / count;
        let second_order = shared_luminance[0] / count;
        textureStore(multiple_scattering_out, invocation.xy, vec4<f32>(second_order / (1.0 - as_one), 1.0));
    }
}

// Hillaire's sky-view table: the sky around the camera, the sun's azimuth at
// 0, its latitude compressed toward the horizon.
@compute @workgroup_size(8, 8)
fn build_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
    if any(vec2<f32>(texel.xy) >= SKY_VIEW_SIZE) {
        return;
    }
    let radius = sky_camera_radius(sky.camera.x);
    let mu_azimuth = sky_view_mu_azimuth(radius, (vec2<f32>(texel.xy) + 0.5) / SKY_VIEW_SIZE);
    let sin_zenith = sqrt(max(1.0 - mu_azimuth.x * mu_azimuth.x, 0.0));
    let direction = vec3<f32>(
        sin_zenith * mu_azimuth.y,
        mu_azimuth.x,
        sin_zenith * sqrt(max(1.0 - mu_azimuth.y * mu_azimuth.y, 0.0))
    );
    let sun_mu = sky.sun_direction.y;
    let sun = vec3<f32>(sqrt(max(1.0 - sun_mu * sun_mu, 0.0)), sun_mu, 0.0);
    let integrated = integrate_scattered_luminance(
        vec3<f32>(0.0, radius, 0.0),
        direction,
        sun,
        1e9,
        SKY_VIEW_SAMPLES_MAX,
        true,
        false,
        false
    );
    textureStore(sky_view_out, texel.xy, vec4<f32>(integrated.luminance, 1.0));
}

// The view ray through `uv` of the target, camera-relative and unit.
fn sky_view_ray(uv: vec2<f32>) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let near = sky.inverse_view_projection * clip;
    return normalize(near.xyz / near.w);
}

// The aerial-perspective volume: for each of 32 × 32 view rays across the
// target and each slice, the luminance scattered toward the camera up to
// the slice's far end, relative to the sun's illuminance, and the mean
// transmittance there, Hillaire's camera volume.
@compute @workgroup_size(8, 8, 1)
fn build_aerial_perspective(@builtin(global_invocation_id) texel: vec3<u32>) {
    let size = f32(textureDimensions(aerial_perspective_out).x);
    let direction = sky_view_ray((vec2<f32>(texel.xy) + 0.5) / size);
    let radius = sky_camera_radius(sky.camera.x);
    let slice = f32(texel.z);
    let distance = sky_aerial_slice_distance(slice, sky.camera.y);
    let integrated = integrate_scattered_luminance(
        vec3<f32>(0.0, radius, 0.0),
        direction,
        sky.sun_direction.xyz,
        distance,
        max(1.0, (slice + 1.0) * 2.0),
        false,
        false,
        false
    );
    let mean_transmittance = dot(integrated.transmittance, vec3<f32>(1.0 / 3.0));
    textureStore(aerial_perspective_out, texel, vec4<f32>(integrated.luminance, mean_transmittance));
}

var<workgroup> shared_irradiance: array<vec3<f32>, 64>;

// The sky's illuminance on an upward surface at the ground, from the sky
// view over the upper hemisphere, and the sun's: its top-of-atmosphere
// illuminance times the transmittance toward it, or the model's own, times
// the share of its disc above the horizon. The lit pass and the Probes read
// both through the light uniform and buffer, which the frame copies them
// into.
@compute @workgroup_size(64)
fn build_sky_lighting(@builtin(local_invocation_index) index: u32) {
    let radius = sky_camera_radius(sky.camera.x);
    let sun = sky.sun_direction.xyz;
    let total = 64u * IRRADIANCE_DIRECTIONS_PER_THREAD;
    let side = 16u;
    var sum = vec3<f32>(0.0);
    for (var each = 0u; each < IRRADIANCE_DIRECTIONS_PER_THREAD; each++) {
        let direction_index = index * IRRADIANCE_DIRECTIONS_PER_THREAD + each;
        // Uniform over the hemisphere: cosine uniform, azimuth uniform.
        let cos_zenith = (f32(direction_index / side) + 0.5) / f32(side);
        let azimuth = 2.0 * SKY_PI * (f32(direction_index % side) + 0.5) / f32(side);
        let sin_zenith = sqrt(1.0 - cos_zenith * cos_zenith);
        let direction = vec3<f32>(sin_zenith * cos(azimuth), cos_zenith, sin_zenith * sin(azimuth));
        let uv = sky_view_uv(radius, cos_zenith, sky_cos_azimuth(direction, sun));
        sum += textureSampleLevel(sky_view, sky_sampler, uv, 0.0).rgb * cos_zenith;
    }
    shared_irradiance[index] = sum;
    workgroupBarrier();
    for (var stride = 32u; stride > 0u; stride >>= 1u) {
        if index < stride {
            shared_irradiance[index] += shared_irradiance[index + stride];
        }
        workgroupBarrier();
    }
    if index == 0u {
        let irradiance = shared_irradiance[0] * (2.0 * SKY_PI / f32(total)) * sky.sun_illuminance.rgb;
        let ground = SKY_PLANET_RADIUS + 0.001;
        var sun_at_ground = sky.sun_illuminance.rgb * sky_sample_transmittance(ground, sun.y);
        sun_at_ground = select(sun_at_ground, sky.sun_at_ground.rgb, sky.flags.z == 1u);
        sun_at_ground *= sky_visible_sun(ground, sun.y, sky.sun_direction.w);
        sky_lighting_out[0] = vec4<f32>(irradiance, 0.0);
        sky_lighting_out[1] = vec4<f32>(sun_at_ground, 0.0);
    }
}
