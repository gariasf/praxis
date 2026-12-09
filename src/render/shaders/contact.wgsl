// The contact pass (src/render/contact_pass.rs): XeGTAO's spatial form on a
// depth chain of its own [ref:xegtao-a5b1686-spatial-only]. The depth chain,
// the horizons, the depth filter and the noise are ported from XeGTAO at a5b1686
// (Source/Rendering/Shaders/XeGTAO.hlsli and XeGTAO.h, and
// Source/Rendering/Shaders/vaGTAO.hlsl's `SpatioTemporalNoise`):
//
// MIT License
//
// Copyright (C) 2016-2021, Intel Corporation
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

const CONTACT_SLICES: u32 = 9u;
const CONTACT_STEPS: u32 = 3u;
const FARTHEST_CONTACT_DEPTH: f32 = 1e-18;
const BACKGROUND_VIEW_DEPTH: f32 = 1e6;

// XeGTAO's default constants (XeGTAO.h).
const FALLOFF_RANGE: f32 = 0.615;
const SAMPLE_DISTRIBUTION_POWER: f32 = 2.0;
const FINAL_VALUE_POWER: f32 = 2.2;
const DEPTH_MIP_SAMPLING_OFFSET: f32 = 3.30;
const PIXEL_TOO_CLOSE_THRESHOLD: f32 = 1.3;

const R2_STEP: vec2<f32> = vec2<f32>(0.75487766624669276005, 0.5698402909980532659114);

struct NearestSample {
    depth: f32,
    sample: u32,
}

fn nearest_sample(pixel: vec2<i32>) -> NearestSample {
    let depths = vec4<f32>(
        textureLoad(depth_target, pixel, 0),
        textureLoad(depth_target, pixel, 1),
        textureLoad(depth_target, pixel, 2),
        textureLoad(depth_target, pixel, 3)
    );
    let depth = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let sample = select(
        select(select(3u, 2u, depths.z == depth), 1u, depths.y == depth),
        0u,
        depths.x == depth
    );
    return NearestSample(depth, sample);
}

fn interpolated_normal(pixel: vec2<i32>, sample: u32) -> vec3<f32> {
    return octahedral_decode((textureLoad(surface_normals, pixel, sample) * 2.0 - 1.0).zw);
}

// The view's axes, scaled so a view depth times their sum at a point gives
// the camera-relative position there (`position_at`).
struct ViewAxes {
    forward: vec3<f32>,
    right: vec3<f32>,
    up: vec3<f32>,
}

fn view_axes() -> ViewAxes {
    let rows = transpose(camera.view_proj);
    return ViewAxes(
        rows[3].xyz,
        rows[0].xyz / dot(rows[0].xyz, rows[0].xyz),
        rows[1].xyz / dot(rows[1].xyz, rows[1].xyz)
    );
}

fn view_position(axes: ViewAxes, point: vec2<f32>, view_depth: f32, size: vec2<f32>) -> vec3<f32> {
    let device = vec2<f32>(point.x / size.x * 2.0 - 1.0, 1.0 - point.y / size.y * 2.0);
    return view_depth * (axes.forward + device.x * axes.right + device.y * axes.up);
}

fn view_depth_of(depth: f32) -> f32 {
    return camera.view_proj[3].z / depth;
}

// XeGTAO's noise with no frame index: an R2 sequence along a Hilbert curve
// over 64 x 64 pixels (`HilbertIndex`, `SpatioTemporalNoise`)
// [ref:xegtao-a5b1686-noise].
fn pixel_noise(pixel: vec2<i32>) -> vec2<f32> {
    var x = u32(pixel.x) % 64u;
    var y = u32(pixel.y) % 64u;
    var index = 0u;
    for (var level = 32u; level > 0u; level /= 2u) {
        let region_x = u32((x & level) > 0u);
        let region_y = u32((y & level) > 0u);
        index += level * level * ((3u * region_x) ^ region_y);
        if region_y == 0u {
            if region_x == 1u {
                x = 63u - x;
                y = 63u - y;
            }
            let swapped = x;
            x = y;
            y = swapped;
        }
    }
    return fract(0.5 + f32(index) * R2_STEP);
}

// XeGTAO's weighted average depth filter (`XeGTAO_DepthMIPFilter`).
fn depth_mip_filter(depths: vec4<f32>) -> f32 {
    let farthest = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let effect_radius = 0.75 * CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER;
    let falloff_range = FALLOFF_RANGE * effect_radius;
    let falloff_from = effect_radius * (1.0 - FALLOFF_RANGE);
    let falloff_multiplier = -1.0 / falloff_range;
    let falloff_addend = falloff_from / falloff_range + 1.0;
    let weights = saturate((farthest - depths) * falloff_multiplier + falloff_addend);
    return dot(weights, depths) / dot(weights, vec4<f32>(1.0));
}

fn nearest_view_depth(pixel: vec2<i32>, size: vec2<i32>) -> f32 {
    let depth = nearest_sample(min(pixel, size - 1)).depth;
    return select(BACKGROUND_VIEW_DEPTH, min(view_depth_of(depth), BACKGROUND_VIEW_DEPTH), depth > FARTHEST_CONTACT_DEPTH);
}

fn store_depth_level(level: u32, texel: vec2<i32>, size: vec2<i32>, depth: f32) {
    let level_size = max(size >> vec2<u32>(level), vec2<i32>(1));
    if any(texel >= level_size) {
        return;
    }
    let value = vec4<f32>(depth, 0.0, 0.0, 0.0);
    switch level {
        case 0u: { textureStore(contact_depth_level_0, texel, value); }
        case 1u: { textureStore(contact_depth_level_1, texel, value); }
        case 2u: { textureStore(contact_depth_level_2, texel, value); }
        default: { textureStore(contact_depth_level_3, texel, value); }
    }
}

var<workgroup> scratch_depths: array<array<f32, 8>, 8>;

// Each invocation's 2 x 2 pixels' view depths at their nearest samples, then
// three levels each a weighted average of four below
// (`XeGTAO_PrefilterDepths16x16`, one level fewer, as a stage writes four
// storage textures at most under the Capability floor).
@compute @workgroup_size(8, 8)
fn prefilter_depths(
    @builtin(global_invocation_id) invocation: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>
) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let base = vec2<i32>(invocation.xy);
    let pixel = base * 2;
    let depths = vec4<f32>(
        nearest_view_depth(pixel, size),
        nearest_view_depth(pixel + vec2<i32>(1, 0), size),
        nearest_view_depth(pixel + vec2<i32>(0, 1), size),
        nearest_view_depth(pixel + vec2<i32>(1, 1), size)
    );
    store_depth_level(0u, pixel, size, depths.x);
    store_depth_level(0u, pixel + vec2<i32>(1, 0), size, depths.y);
    store_depth_level(0u, pixel + vec2<i32>(0, 1), size, depths.z);
    store_depth_level(0u, pixel + vec2<i32>(1, 1), size, depths.w);
    let first = depth_mip_filter(depths);
    store_depth_level(1u, base, size, first);
    scratch_depths[local.x][local.y] = first;
    workgroupBarrier();
    if all(local.xy % 2u == vec2<u32>(0u)) {
        let second = depth_mip_filter(vec4<f32>(
            scratch_depths[local.x][local.y],
            scratch_depths[local.x + 1u][local.y],
            scratch_depths[local.x][local.y + 1u],
            scratch_depths[local.x + 1u][local.y + 1u]
        ));
        store_depth_level(2u, base / 2, size, second);
        scratch_depths[local.x][local.y] = second;
    }
    workgroupBarrier();
    if all(local.xy % 4u == vec2<u32>(0u)) {
        let third = depth_mip_filter(vec4<f32>(
            scratch_depths[local.x][local.y],
            scratch_depths[local.x + 2u][local.y],
            scratch_depths[local.x][local.y + 2u],
            scratch_depths[local.x + 2u][local.y + 2u]
        ));
        store_depth_level(3u, base / 4, size, third);
    }
}

// XeGTAO's acos approximation (`XeGTAO_FastACos`), input in [-1, 1].
fn fast_acos(input: f32) -> f32 {
    let magnitude = abs(input);
    let result = (-0.156583 * magnitude + 0.5 * PI) * sqrt(1.0 - magnitude);
    return select(PI - result, result, input >= 0.0);
}

// The depth chain's view depth at `point`, in pixels, at `level`, its
// nearest texel, clamped to the target's edge.
fn chain_depth(point: vec2<f32>, level: u32, size: vec2<i32>) -> f32 {
    let level_size = max(size >> vec2<u32>(level), vec2<i32>(1));
    let texel = clamp(vec2<i32>(floor(point / f32(1u << level))), vec2<i32>(0), level_size - 1);
    return textureLoad(contact_depths, texel, i32(level)).r;
}

// XeGTAO's main pass (`XeGTAO_MainPass`) in camera-relative world space, at
// the pixel of each lattice texel, at its nearest sample's interpolated
// normal.
@compute @workgroup_size(8, 8)
fn horizon_contact(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let lattice_texel = vec2<i32>(invocation.xy);
    let pixel = lattice_texel * i32(CONTACT_STRIDE);
    if any(pixel >= size) {
        return;
    }
    let nearest = nearest_sample(pixel);
    var visibility = 1.0;
    var normal = vec3<f32>(0.0, 0.0, 1.0);
    if nearest.depth > FARTHEST_CONTACT_DEPTH {
        let target_size = vec2<f32>(size);
        normal = interpolated_normal(pixel, nearest.sample);
        let axes = view_axes();
        let centre_point = vec2<f32>(pixel) + 0.5;
        let view_depth = textureLoad(contact_depths, pixel, 0).r * 0.99999;
        let centre = view_position(axes, centre_point, view_depth, target_size);
        let view_direction = normalize(-centre);
        let effect_radius = CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER;
        let falloff_range = FALLOFF_RANGE * effect_radius;
        let falloff_from = effect_radius * (1.0 - FALLOFF_RANGE);
        let falloff_multiplier = -1.0 / falloff_range;
        let falloff_addend = falloff_from / falloff_range + 1.0;
        let screen_radius = effect_radius / (view_depth * camera.pixel_size_per_metre);
        var sum = saturate((10.0 - screen_radius) / 100.0) * 0.5;
        let minimum_step = PIXEL_TOO_CLOSE_THRESHOLD / screen_radius;
        let noise = pixel_noise(lattice_texel);
        let right = normalize(axes.right);
        let up = normalize(axes.up);
        for (var slice = 0u; slice < CONTACT_SLICES; slice++) {
            let slice_angle = (f32(slice) + noise.x) / f32(CONTACT_SLICES) * PI;
            let slice_cosine = cos(slice_angle);
            let slice_sine = sin(slice_angle);
            let slice_extent = vec2<f32>(slice_cosine, -slice_sine) * screen_radius;
            let direction = right * slice_cosine + up * slice_sine;
            let direction_across_view = direction - dot(direction, view_direction) * view_direction;
            let axis = normalize(cross(direction_across_view, view_direction));
            let projected_normal = normal - axis * dot(normal, axis);
            let sign_normal = sign(dot(direction_across_view, projected_normal));
            var projected_length = max(length(projected_normal), 1e-6);
            let cos_normal = saturate(dot(projected_normal, view_direction) / projected_length);
            let normal_angle = sign_normal * fast_acos(cos_normal);
            let low_horizon_cos_0 = cos(normal_angle + 0.5 * PI);
            let low_horizon_cos_1 = cos(normal_angle - 0.5 * PI);
            var horizon_cos_0 = low_horizon_cos_0;
            var horizon_cos_1 = low_horizon_cos_1;
            for (var step = 0u; step < CONTACT_STEPS; step++) {
                let step_noise = fract(noise.y + f32(slice + step * CONTACT_STEPS) * 0.6180339887498948482);
                var share = (f32(step) + step_noise) / f32(CONTACT_STEPS);
                share = pow(share, SAMPLE_DISTRIBUTION_POWER) + minimum_step;
                var offset = share * slice_extent;
                let level = u32(round(clamp(log2(length(offset)) - DEPTH_MIP_SAMPLING_OFFSET, 0.0, f32(CONTACT_DEPTH_LEVELS - 1u))));
                offset = round(offset);
                let point_0 = centre_point + offset;
                let point_1 = centre_point - offset;
                let delta_0 = view_position(axes, point_0, chain_depth(point_0, level, size), target_size) - centre;
                let delta_1 = view_position(axes, point_1, chain_depth(point_1, level, size), target_size) - centre;
                let distance_0 = length(delta_0);
                let distance_1 = length(delta_1);
                let weight_0 = saturate(distance_0 * falloff_multiplier + falloff_addend);
                let weight_1 = saturate(distance_1 * falloff_multiplier + falloff_addend);
                let sample_cos_0 = mix(low_horizon_cos_0, dot(delta_0 / distance_0, view_direction), weight_0);
                let sample_cos_1 = mix(low_horizon_cos_1, dot(delta_1 / distance_1, view_direction), weight_1);
                horizon_cos_0 = max(horizon_cos_0, sample_cos_0);
                horizon_cos_1 = max(horizon_cos_1, sample_cos_1);
            }
            projected_length = mix(projected_length, 1.0, 0.05);
            let horizon_0 = -fast_acos(horizon_cos_1);
            let horizon_1 = fast_acos(horizon_cos_0);
            let arc_0 = (cos_normal + 2.0 * horizon_0 * sin(normal_angle) - cos(2.0 * horizon_0 - normal_angle)) / 4.0;
            let arc_1 = (cos_normal + 2.0 * horizon_1 * sin(normal_angle) - cos(2.0 * horizon_1 - normal_angle)) / 4.0;
            sum += projected_length * (arc_0 + arc_1);
        }
        visibility = max(0.03, pow(sum / f32(CONTACT_SLICES), FINAL_VALUE_POWER));
    }
    textureStore(contact_raw_written, lattice_texel, vec4<u32>(bitcast<u32>(nearest.depth), pack_term(visibility, normal), 0u, 0u));
}
