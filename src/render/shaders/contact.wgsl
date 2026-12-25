// The contact pass (src/render/contact_pass.rs): XeGTAO's spatial form on a
// depth chain of its own [ref:xegtao-a5b1686-spatial-only], then a depth-
// and normal-aware filter across rows and down columns. The depth chain, the
// horizons, the depth filter and the noise are ported from XeGTAO at a5b1686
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
const CONTACT_STEPS: u32 = OCCLUSION_STEPS;
const CONTACT_FILTER_RADIUS: i32 = 2;
const FARTHEST_CONTACT_DEPTH: f32 = 1e-18;
const BACKGROUND_VIEW_DEPTH: f32 = 1e6;

// XeGTAO's default constants (XeGTAO.h).
const FALLOFF_RANGE: f32 = 0.615;
const SAMPLE_DISTRIBUTION_POWER: f32 = 2.0;
const FINAL_VALUE_POWER: f32 = OCCLUSION_POWER;
const DEPTH_MIP_SAMPLING_OFFSET: f32 = 3.30;
const PIXEL_TOO_CLOSE_THRESHOLD: f32 = 1.3;

// A share of the centre's view depth: the constant of XeGTAO's edge weight
// (`XeGTAO_CalculateEdges`), not its form.
const FILTER_PLANE_TOLERANCE: f32 = 0.011;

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
    let normalized_device = vec2<f32>(point.x / size.x * 2.0 - 1.0, 1.0 - point.y / size.y * 2.0);
    return view_depth * (axes.forward + normalized_device.x * axes.right + normalized_device.y * axes.up);
}

fn view_depth_of(depth: f32) -> f32 {
    return camera.view_proj[3].z / depth;
}

// XeGTAO's noise with no frame index: an R2 sequence along a Hilbert curve
// over 64 x 64 pixels (`HilbertIndex`, `SpatioTemporalNoise`)
// [ref:xegtao-a5b1686-hilbert-r2].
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

// XeGTAO's falloff over `effect_radius`, as a multiplier and an addend of
// distance.
fn falloff(effect_radius: f32) -> vec2<f32> {
    let falloff_range = FALLOFF_RANGE * effect_radius;
    let falloff_from = effect_radius * (1.0 - FALLOFF_RANGE);
    return vec2<f32>(-1.0 / falloff_range, falloff_from / falloff_range + 1.0);
}

fn level_size(size: vec2<i32>, level: u32) -> vec2<i32> {
    return max(size >> vec2<u32>(level), vec2<i32>(1));
}

// XeGTAO's weighted average depth filter (`XeGTAO_DepthMIPFilter`).
fn depth_mip_filter(depths: vec4<f32>) -> f32 {
    let farthest = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let depth_falloff = falloff(0.75 * CONTACT_REACH_METRES * CONTACT_RADIUS_MULTIPLIER);
    let weights = saturate((farthest - depths) * depth_falloff.x + depth_falloff.y);
    return dot(weights, depths) / dot(weights, vec4<f32>(1.0));
}

fn nearest_view_depth(pixel: vec2<i32>, size: vec2<i32>) -> f32 {
    let depth = nearest_sample(min(pixel, size - 1)).depth;
    return select(BACKGROUND_VIEW_DEPTH, min(view_depth_of(depth), BACKGROUND_VIEW_DEPTH), depth > FARTHEST_CONTACT_DEPTH);
}

fn store_depth_level(level: u32, texel: vec2<i32>, size: vec2<i32>, depth: f32) {
    if any(texel >= level_size(size, level)) {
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
    @builtin(local_invocation_id) local_invocation: vec3<u32>
) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let local = local_invocation.xy;
    let level_one_texel = vec2<i32>(invocation.xy);
    let pixel = level_one_texel * 2;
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
    let level_one_depth = depth_mip_filter(depths);
    store_depth_level(1u, level_one_texel, size, level_one_depth);
    scratch_depths[local.x][local.y] = level_one_depth;
    workgroupBarrier();
    if all(local % 2u == vec2<u32>(0u)) {
        let level_two_depth = depth_mip_filter(vec4<f32>(
            scratch_depths[local.x][local.y],
            scratch_depths[local.x + 1u][local.y],
            scratch_depths[local.x][local.y + 1u],
            scratch_depths[local.x + 1u][local.y + 1u]
        ));
        store_depth_level(2u, level_one_texel / 2, size, level_two_depth);
        scratch_depths[local.x][local.y] = level_two_depth;
    }
    workgroupBarrier();
    if all(local % 4u == vec2<u32>(0u)) {
        let level_three_depth = depth_mip_filter(vec4<f32>(
            scratch_depths[local.x][local.y],
            scratch_depths[local.x + 2u][local.y],
            scratch_depths[local.x][local.y + 2u],
            scratch_depths[local.x + 2u][local.y + 2u]
        ));
        store_depth_level(3u, level_one_texel / 4, size, level_three_depth);
    }
}

// XeGTAO's acos approximation (`XeGTAO_FastACos`) with an exact square root,
// its input clamped to [-1, 1], which rounding can pass.
fn fast_acos(input: f32) -> f32 {
    let magnitude = saturate(abs(input));
    let result = (-0.156583 * magnitude + 0.5 * PI) * sqrt(1.0 - magnitude);
    return select(PI - result, result, input >= 0.0);
}

// The depth chain's view depth at `point`, in pixels, at `level`, its
// nearest texel, clamped to the target's edge.
fn chain_depth(point: vec2<f32>, level: u32, size: vec2<i32>) -> f32 {
    let texel = clamp(vec2<i32>(floor(point / f32(1u << level))), vec2<i32>(0), level_size(size, level) - 1);
    return textureLoad(contact_depths, texel, i32(level)).r;
}

// The sectors of a slice's hemisphere an occluder covers between two angles from the projected normal, of 32 that
// each hold as much of its cosine-weighted arc, their number scaled by `weight`.
fn covered_sectors(first_angle: f32, second_angle: f32, weight: f32) -> u32 {
    let ends = 0.5 + 0.5 * sin(clamp(vec2<f32>(first_angle, second_angle), vec2<f32>(-0.5 * PI), vec2<f32>(0.5 * PI)));
    let low = min(ends.x, ends.y);
    let first = min(u32(low * 32.0), 31u);
    let count = min(u32(round(abs(ends.x - ends.y) * weight * 32.0)), 32u - first);
    return select(((1u << count) - 1u) << first, 0xffffffffu, count == 32u);
}

// The contact term joined with what the tiles' rays found, as a share of the Probes' light: the four tiles about
// the pixel, weighed by nearness, plane and normal. The two cover the same occluders, so the darker stands.
fn joined_with_near_rays(visibility: f32, pixel: vec2<i32>, centre: vec3<f32>, normal: vec3<f32>, view_depth: f32, axes: ViewAxes, size: vec2<i32>) -> f32 {
    let grid = (vec2<f32>(pixel) + 0.5) / f32(NEAR_RAY_TILE) - 0.5;
    let first = vec2<i32>(floor(grid));
    let share = grid - floor(grid);
    let tolerance = 4.0 * FILTER_PLANE_TOLERANCE * view_depth;
    var sum = 0.0;
    var weight_sum = 0.0;
    for (var corner = 0; corner < 4; corner++) {
        let step = vec2<i32>(corner & 1, corner >> 1u);
        let tile = clamp(first + step, vec2<i32>(0), vec2<i32>(textureDimensions(near_rays)) - 1);
        let raw = textureLoad(near_rays, tile, 0).rg;
        if bitcast<f32>(raw.x) <= FARTHEST_CONTACT_DEPTH {
            continue;
        }
        let term = unpack_term(raw.y);
        let tile_point = vec2<f32>(near_ray_pixel(tile, size)) + 0.5;
        let position = view_position(axes, tile_point, view_depth_of(bitcast<f32>(raw.x)), vec2<f32>(size));
        let bilinear = mix(1.0 - share, share, vec2<f32>(step));
        let plane_distance = abs(dot(normal, position - centre));
        let weight = (bilinear.x * bilinear.y + 0.01) * contact_tap_weight(plane_distance, tolerance, dot(normal, term.normal));
        sum += weight * term.visibility;
        weight_sum += weight;
    }
    // The light a grey surface gives back, as `multi_bounce` has it, which the lit pass leaves out here.
    let contact = max(visibility, ((visibility * 0.4838 - 1.2764) * visibility + 1.7924) * visibility);
    if weight_sum < 1e-4 {
        return contact;
    }
    let found = sum / weight_sum;
    return found * min(1.0, contact / max(min(found, 1.0), 1e-3));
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
        var effect_radius = OCCLUSION_REACH_METRES;
        if OCCLUSION_REACH_SPACINGS > 0.0 {
            effect_radius = min(lighting_reach(centre, OCCLUSION_REACH_SPACINGS), OCCLUSION_REACH_CAP_METRES);
        }
        let sample_falloff = falloff(effect_radius);
        let screen_radius = effect_radius / (view_depth * camera.pixel_size_per_metre);
        var sum = saturate((10.0 - screen_radius) / 100.0) * 0.5;
        let minimum_step = PIXEL_TOO_CLOSE_THRESHOLD / screen_radius;
        let noise = pixel_noise(lattice_texel);
        let right = normalize(axes.right);
        let up = normalize(axes.up);
        var weight_sum = 0.0;
        for (var slice = 0u; slice < CONTACT_SLICES; slice++) {
            let slice_angle = (f32(slice) + noise.x) / f32(CONTACT_SLICES) * PI;
            let slice_cosine = cos(slice_angle);
            let slice_sine = sin(slice_angle);
            let slice_extent = vec2<f32>(slice_cosine, -slice_sine) * screen_radius;
            let direction = right * slice_cosine + up * slice_sine;
            let direction_across_view = direction - dot(direction, view_direction) * view_direction;
            let axis = normalize(cross(direction_across_view, view_direction));
            let projected_normal = normal - axis * dot(normal, axis);
            let normal_side = sign(dot(direction_across_view, projected_normal));
            var projected_length = max(length(projected_normal), 1e-6);
            let normal_cosine = saturate(dot(projected_normal, view_direction) / projected_length);
            let normal_angle = normal_side * fast_acos(normal_cosine);
            let low_horizon_cosine_0 = cos(normal_angle + 0.5 * PI);
            let low_horizon_cosine_1 = cos(normal_angle - 0.5 * PI);
            var horizon_cosine_0 = low_horizon_cosine_0;
            var horizon_cosine_1 = low_horizon_cosine_1;
            var sectors = 0u;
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
                let weight_0 = saturate(distance_0 * sample_falloff.x + sample_falloff.y);
                let weight_1 = saturate(distance_1 * sample_falloff.x + sample_falloff.y);
                let sample_cosine_0 = mix(low_horizon_cosine_0, dot(delta_0 / distance_0, view_direction), weight_0);
                let sample_cosine_1 = mix(low_horizon_cosine_1, dot(delta_1 / distance_1, view_direction), weight_1);
                horizon_cosine_0 = max(horizon_cosine_0, sample_cosine_0);
                horizon_cosine_1 = max(horizon_cosine_1, sample_cosine_1);
                if OCCLUSION_THICKNESS_METRES > 0.0 {
                    let behind_0 = delta_0 + normalize(delta_0 + centre) * OCCLUSION_THICKNESS_METRES;
                    let behind_1 = delta_1 + normalize(delta_1 + centre) * OCCLUSION_THICKNESS_METRES;
                    let front_0 = fast_acos(dot(delta_0 / distance_0, view_direction));
                    let front_1 = fast_acos(dot(delta_1 / distance_1, view_direction));
                    let back_0 = fast_acos(dot(normalize(behind_0), view_direction));
                    let back_1 = fast_acos(dot(normalize(behind_1), view_direction));
                    sectors |= covered_sectors(front_0 - normal_angle, back_0 - normal_angle, weight_0);
                    sectors |= covered_sectors(-front_1 - normal_angle, -back_1 - normal_angle, weight_1);
                }
            }
            if OCCLUSION_THICKNESS_METRES > 0.0 {
                sum += projected_length * (1.0 - f32(countOneBits(sectors)) / 32.0);
                weight_sum += projected_length;
                continue;
            }
            projected_length = mix(projected_length, 1.0, 0.05);
            let horizon_0 = -fast_acos(horizon_cosine_1);
            let horizon_1 = fast_acos(horizon_cosine_0);
            let arc_0 = (normal_cosine + 2.0 * horizon_0 * sin(normal_angle) - cos(2.0 * horizon_0 - normal_angle)) / 4.0;
            let arc_1 = (normal_cosine + 2.0 * horizon_1 * sin(normal_angle) - cos(2.0 * horizon_1 - normal_angle)) / 4.0;
            sum += projected_length * (arc_0 + arc_1);
        }
        if OCCLUSION_THICKNESS_METRES > 0.0 {
            visibility = pow(sum / max(weight_sum, 1e-6), FINAL_VALUE_POWER);
        } else {
            visibility = max(0.03, pow(sum / f32(CONTACT_SLICES), FINAL_VALUE_POWER));
        }
        if NEAR_RAYS_TRACED && NEAR_RAYS_JOINED {
            visibility = joined_with_near_rays(visibility, pixel, centre, normal, view_depth, axes, size);
        }
    }
    textureStore(contact_raw_written, lattice_texel, vec4<u32>(bitcast<u32>(nearest.depth), pack_term(visibility, normal), 0u, 0u));
}

// The filter's centre: from the term a dispatch reads where it holds one at
// `pixel`, else from the targets.
struct FilterCentre {
    depth: f32,
    normal: vec3<f32>,
    position: vec3<f32>,
    tolerance: f32,
}

fn filter_centre(pixel: vec2<i32>, raw: vec2<u32>, held: bool, axes: ViewAxes, target_size: vec2<f32>) -> FilterCentre {
    var depth: f32;
    var normal: vec3<f32>;
    if held {
        depth = bitcast<f32>(raw.x);
        normal = unpack_term(raw.y).normal;
    } else {
        let nearest = nearest_sample(pixel);
        depth = nearest.depth;
        normal = interpolated_normal(pixel, nearest.sample);
    }
    let view_depth = view_depth_of(max(depth, FARTHEST_CONTACT_DEPTH));
    let position = view_position(axes, vec2<f32>(pixel) + 0.5, view_depth, target_size);
    return FilterCentre(depth, normal, position, FILTER_PLANE_TOLERANCE * view_depth);
}

// One tap's weighted visibility and weight, from the term `raw` found at
// `neighbour`, a pixel.
fn filter_tap(centre: FilterCentre, axes: ViewAxes, target_size: vec2<f32>, neighbour: vec2<i32>, raw: vec2<u32>) -> vec2<f32> {
    let neighbour_depth = bitcast<f32>(raw.x);
    if neighbour_depth <= FARTHEST_CONTACT_DEPTH {
        return vec2<f32>(0.0);
    }
    let term = unpack_term(raw.y);
    let position = view_position(axes, vec2<f32>(neighbour) + 0.5, view_depth_of(neighbour_depth), target_size);
    let plane_distance = abs(dot(centre.normal, position - centre.position));
    let weight = contact_tap_weight(plane_distance, centre.tolerance, dot(centre.normal, term.normal));
    return vec2<f32>(weight * term.visibility, weight);
}

// The raw term over the lattice texels along its row within
// CONTACT_FILTER_RADIUS of the pixel's own, or its left neighbour's and the
// one past it where the pixel is between two, so the taps sit symmetrically
// about it; at every pixel of the rows that hold one, a texel per pixel and
// lattice row.
@compute @workgroup_size(8, 8)
fn filter_across(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let texel = vec2<i32>(invocation.xy);
    let stride = i32(CONTACT_STRIDE);
    let pixel = vec2<i32>(texel.x, texel.y * stride);
    if any(pixel >= size) {
        return;
    }
    let target_size = vec2<f32>(size);
    let axes = view_axes();
    let held = pixel.x % stride == 0;
    let centre_raw = textureLoad(contact_raw, vec2<i32>(pixel.x / stride, texel.y), 0).rg;
    let centre = filter_centre(pixel, centre_raw, held, axes, target_size);
    // Unoccluded where no lattice texel shares the centre's surface.
    var sum = vec2<f32>(1e-4);
    if centre.depth > FARTHEST_CONTACT_DEPTH {
        let base = pixel.x / stride;
        let last = CONTACT_FILTER_RADIUS + select(1, 0, held);
        for (var column = -CONTACT_FILTER_RADIUS; column <= last; column++) {
            let neighbour = vec2<i32>((base + column) * stride, pixel.y);
            if neighbour.x < 0 || neighbour.x >= size.x {
                continue;
            }
            let raw = textureLoad(contact_raw, vec2<i32>(base + column, texel.y), 0).rg;
            sum += filter_tap(centre, axes, target_size, neighbour, raw);
        }
    }
    textureStore(contact_across_written, texel, vec4<u32>(bitcast<u32>(centre.depth), pack_term(sum.x / sum.y, centre.normal), 0u, 0u));
}

// The row-filtered term over the lattice rows down its column, as
// `filter_across` takes texels along a row, at every pixel.
@compute @workgroup_size(8, 8)
fn filter_down(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let pixel = vec2<i32>(invocation.xy);
    if any(pixel >= size) {
        return;
    }
    let target_size = vec2<f32>(size);
    let axes = view_axes();
    let stride = i32(CONTACT_STRIDE);
    let base = pixel.y / stride;
    let held = pixel.y % stride == 0;
    let centre = filter_centre(pixel, textureLoad(contact_across, vec2<i32>(pixel.x, base), 0).rg, held, axes, target_size);
    if centre.depth <= FARTHEST_CONTACT_DEPTH {
        textureStore(contact_written, pixel, vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }
    var sum = vec2<f32>(1e-4);
    let last = CONTACT_FILTER_RADIUS + select(1, 0, held);
    for (var row = -CONTACT_FILTER_RADIUS; row <= last; row++) {
        let neighbour = vec2<i32>(pixel.x, (base + row) * stride);
        if neighbour.y < 0 || neighbour.y >= size.y {
            continue;
        }
        let raw = textureLoad(contact_across, vec2<i32>(pixel.x, base + row), 0).rg;
        sum += filter_tap(centre, axes, target_size, neighbour, raw);
    }
    // GTAO's raw term overshoots 1 on open surfaces; a contact term only darkens.
    textureStore(contact_written, pixel, vec4<f32>(min(sum.x / sum.y, select(1.0, 2.0, NEAR_RAYS_TRACED)), 0.0, 0.0, 0.0));
}
