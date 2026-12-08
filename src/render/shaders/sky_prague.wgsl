// S3's sky view: the Prague fitted model at each texel's direction, from the
// coefficients of the four configurations around the sun and ground albedo,
// its 11 channels weighted into Rec. 709 relative to the sun's light at the
// top of the atmosphere. Ported from PragueSkyModel.cpp at
// github.com/PetrVevoda/pragueskymodel 2385c91 (Apache-2.0, Copyright 2022
// Charles University): computeParameters, getInterpolationParameter,
// reconstruct and interpolate.

struct PragueUniform {
    // x the albedo's factor, y the elevation's, z the sun's elevation in
    // radians, w the view correction at the viewpoint's altitude.
    factors: vec4<f32>,
    // x the rank, y z w the counts of sun, zenith and emphasis breaks.
    counts: vec4<u32>,
    // x the zenith coefficients' offset, y the stride between ranks, z the
    // emphasis coefficients' offset, w the floats of one configuration.
    offsets: vec4<u32>,
    channel_weights: array<vec4<f32>, 11>,
}

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var<uniform> prague: PragueUniform;
@group(0) @binding(2) var<storage, read> prague_breaks: array<f32>;
@group(0) @binding(3) var<storage, read> prague_coefficients: array<f32>;
@group(0) @binding(4) var prague_sky_view_out: texture_storage_2d<rgba16float, write>;

const PRAGUE_CHANNELS: u32 = 11u;

struct PragueInterpolation {
    index: u32,
    factor: f32,
}

// The index of the last of `count` breaks from `first` at or below `value`,
// clamped to them, and how far `value` lies toward the next.
fn prague_interpolation(value: f32, first: u32, count: u32) -> PragueInterpolation {
    let clamped = clamp(value, prague_breaks[first], prague_breaks[first + count - 1u]);
    var low = 1u;
    var high = count;
    while low < high {
        let middle = (low + high) / 2u;
        if prague_breaks[first + middle] > clamped {
            high = middle;
        } else {
            low = middle + 1u;
        }
    }
    let index = low - 1u;
    if low == count {
        return PragueInterpolation(index, 0.0);
    }
    let below = prague_breaks[first + index];
    let factor = (clamped - below) / (prague_breaks[first + low] - below);
    return PragueInterpolation(index, factor);
}

fn prague_piecewise_linear(offset: u32, factor: f32) -> f32 {
    let low = prague_coefficients[offset];
    return (prague_coefficients[offset + 1u] - low) * factor + low;
}

fn prague_reconstruct(
    base: u32,
    gamma: PragueInterpolation,
    alpha: PragueInterpolation,
    zero: PragueInterpolation
) -> f32 {
    var result = 0.0;
    for (var rank = 0u; rank < prague.counts.x; rank++) {
        let sun = prague_piecewise_linear(base + rank * prague.offsets.y + gamma.index, gamma.factor);
        let zenith = prague_piecewise_linear(
            base + prague.offsets.x + rank * prague.offsets.y + alpha.index,
            alpha.factor
        );
        result += sun * zenith;
    }
    let emphasis = prague_piecewise_linear(base + prague.offsets.z + zero.index, zero.factor);
    return max(result * emphasis, 0.0);
}

@compute @workgroup_size(8, 8)
fn build_prague_sky_view(@builtin(global_invocation_id) texel: vec3<u32>) {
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
    let elevation = prague.factors.z;
    let sun = vec3<f32>(cos(elevation), sin(elevation), 0.0);
    let up = vec3<f32>(0.0, 1.0, 0.0);
    // The view lifted as from the model's viewpoint, which it raises by 50 m.
    let corrected = normalize(view + up * prague.factors.w);
    let shadow_direction = vec3<f32>(-sin(elevation), cos(elevation), 0.0);
    let gamma_angle = acos(clamp(dot(view, sun), -1.0, 1.0));
    let shadow_angle = acos(clamp(dot(corrected, shadow_direction), -1.0, 1.0));
    let zero_angle = acos(clamp(dot(corrected, up), -1.0, 1.0));
    let sun_count = prague.counts.y;
    let zenith_count = prague.counts.z;
    let gamma = prague_interpolation(gamma_angle, 0u, sun_count);
    let alpha = prague_interpolation(select(zero_angle, shadow_angle, elevation < 0.0), sun_count, zenith_count);
    let zero = prague_interpolation(zero_angle, sun_count + zenith_count, prague.counts.w);
    let albedo_factor = prague.factors.x;
    let elevation_factor = prague.factors.y;
    var luminance = vec3<f32>(0.0);
    for (var corner = 0u; corner < 4u; corner++) {
        let weight = select(1.0 - elevation_factor, elevation_factor, (corner & 1u) == 1u)
            * select(1.0 - albedo_factor, albedo_factor, corner >= 2u);
        if weight <= 0.0 {
            continue;
        }
        for (var channel = 0u; channel < PRAGUE_CHANNELS; channel++) {
            let base = (corner * PRAGUE_CHANNELS + channel) * prague.offsets.w;
            let radiance = prague_reconstruct(base, gamma, alpha, zero);
            luminance += weight * radiance * prague.channel_weights[channel].rgb;
        }
    }
    textureStore(prague_sky_view_out, texel.xy, vec4<f32>(max(luminance, vec3<f32>(0.0)), 1.0));
}
