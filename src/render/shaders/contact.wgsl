// The contact term's prototype (src/render/contact_pass.rs): a visibility
// per pixel of its nearest surface, which the lit pass multiplies indirect
// light by, complete each frame. Form A, `trace_contact`, traces
// CONTACT_RAYS short rays of CONTACT_REACH through both TLASes; form B,
// `prefilter_depths` then `horizon_contact`, is XeGTAO's spatial form on a
// depth chain of its own [ref:xegtao-a5b1686-spatial-only]. Both write a raw
// term, which `filter_contact` filters over depth and normals. Form B, the
// depth filter and the noise are ported from XeGTAO at a5b1686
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

override CONTACT_RAYS: u32;
override CONTACT_REACH: f32;
override CONTACT_FILTER_RADIUS: i32;
override CONTACT_SLICES: u32;
override CONTACT_STEPS: u32;
override CONTACT_STRIDE: i32;
override CONTACT_ANY_HIT: bool;

const CONTACT_DEPTH_LEVELS: u32 = 4u;
const FARTHEST_CONTACT_DEPTH: f32 = 1e-18;
const BACKGROUND_VIEW_DEPTH: f32 = 1e6;
const CONTACT_RAY_OFFSET_SCALE: f32 = 1.52587890625e-5;
const CONTACT_RAY_PIXEL_OFFSET: f32 = 0.03125;
const CONTACT_LOD_ERROR_MARGIN: f32 = 3.0;

// XeGTAO's default constants (XeGTAO.h).
const RADIUS_MULTIPLIER: f32 = 1.457;
const FALLOFF_RANGE: f32 = 0.615;
const SAMPLE_DISTRIBUTION_POWER: f32 = 2.0;
const FINAL_VALUE_POWER: f32 = 2.2;
const DEPTH_MIP_SAMPLING_OFFSET: f32 = 3.30;
const PIXEL_TOO_CLOSE_THRESHOLD: f32 = 1.3;

// The filter's plane tolerance, a share of the centre's view depth: the
// constant of XeGTAO's edge weight (`XeGTAO_CalculateEdges`), not its form.
const FILTER_PLANE_TOLERANCE: f32 = 0.011;
const FILTER_NORMAL_POWER: f32 = 8.0;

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

fn contact_sample_offset(sample: u32) -> vec2<f32> {
    return select(
        select(SAMPLE_OFFSETS[3], SAMPLE_OFFSETS[2], sample == 2u),
        select(SAMPLE_OFFSETS[1], SAMPLE_OFFSETS[0], sample == 0u),
        sample < 2u
    );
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

// A visibility in [0, 2] in the low 16 bits, the normal's octahedral
// coordinates in a byte each above.
fn pack_term(visibility: f32, normal: vec3<f32>) -> u32 {
    let coordinates = octahedral_encode(normal) * 0.5 + 0.5;
    return u32(round(saturate(visibility * 0.5) * 65535.0))
        | (u32(round(saturate(coordinates.x) * 255.0)) << 16u)
        | (u32(round(saturate(coordinates.y) * 255.0)) << 24u);
}

struct Term {
    visibility: f32,
    normal: vec3<f32>,
}

fn unpack_term(packed: u32) -> Term {
    let coordinates = vec2<f32>(f32((packed >> 16u) & 0xffu), f32(packed >> 24u)) / 255.0 * 2.0 - 1.0;
    return Term(f32(packed & 0xffffu) / 65535.0 * 2.0, octahedral_decode(coordinates));
}

// Whether either TLAS holds geometry within CONTACT_REACH of the surface at
// `position` along `direction`: the shadow mask's ray (`shadowed`,
// shadow_mask.wgsl) from a surface that faces it, passing a back face
// within its LOD tolerance.
fn contact_occluded(position: vec3<f32>, pixel_width: f32, triangle_normal: vec3<f32>, direction: vec3<f32>) -> bool {
    let tlas_position = camera_relative_position(
        camera.anchor,
        camera.offset,
        camera.tlas_anchor,
        vec3<f32>(0.0),
        position
    );
    let extent = max(abs(tlas_position), abs(position));
    let offset = max(
        CONTACT_RAY_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0)),
        CONTACT_RAY_PIXEL_OFFSET * pixel_width
    );
    let origin = tlas_position + triangle_normal * offset;
    let facing = dot(triangle_normal, direction);
    let mask = shadow_ray_mask(pixel_width);
    var flags = select(0u, RAY_FLAG_TERMINATE_ON_FIRST_HIT, CONTACT_ANY_HIT);
    var start_distance = 0.0;
    var hidden = false;
    loop {
        let hit = first_intersection(flags, mask, origin, direction, start_distance, CONTACT_REACH);
        let found = hit.kind != RAY_QUERY_INTERSECTION_NONE;
        let any_hit = (flags & RAY_FLAG_TERMINATE_ON_FIRST_HIT) != 0u;
        let height = offset + hit.t * facing;
        let drawn_lod_error = bitcast<f32>(instance_offsets[hit.instance_custom_data].w);
        let occludes = any_hit || hit.front_face || height > CONTACT_LOD_ERROR_MARGIN * drawn_lod_error;
        if !found || occludes || hit.t + offset >= CONTACT_REACH {
            hidden = found && occludes;
            break;
        }
        flags |= RAY_FLAG_TERMINATE_ON_FIRST_HIT;
        start_distance = hit.t + offset;
    }
    return hidden;
}

// Form A: the share of CONTACT_RAYS cosine-weighted rays about the nearest
// sample's interpolated normal that meet nothing within CONTACT_REACH, from
// a set fixed per pixel: an R2 sequence rotated by the pixel's noise.
@compute @workgroup_size(8, 8)
fn trace_contact(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let pixel = vec2<i32>(invocation.xy) * CONTACT_STRIDE;
    if any(pixel >= size) {
        return;
    }
    let nearest = nearest_sample(pixel);
    var visibility = 1.0;
    var normal = vec3<f32>(0.0, 0.0, 1.0);
    if nearest.depth > FARTHEST_CONTACT_DEPTH {
        let target_size = vec2<f32>(size);
        let position = position_at(camera.view_proj, vec2<f32>(pixel) + contact_sample_offset(nearest.sample), nearest.depth, target_size);
        let normals = textureLoad(surface_normals, pixel, nearest.sample) * 2.0 - 1.0;
        let triangle_normal = octahedral_decode(normals.xy);
        normal = octahedral_decode(normals.zw);
        let pixel_width = camera.pixel_size_per_metre * view_depth_of(nearest.depth);
        // Duff et al.'s orthonormal basis about the normal.
        let handedness = select(-1.0, 1.0, normal.z >= 0.0);
        let inverse = -1.0 / (handedness + normal.z);
        let cross_term = normal.x * normal.y * inverse;
        let tangent = vec3<f32>(1.0 + handedness * normal.x * normal.x * inverse, handedness * cross_term, -handedness * normal.x);
        let bitangent = vec3<f32>(cross_term, handedness + normal.y * normal.y * inverse, -normal.y);
        let noise = pixel_noise(vec2<i32>(invocation.xy));
        var unoccluded = 0u;
        for (var ray = 0u; ray < CONTACT_RAYS; ray++) {
            let point = fract(noise + f32(ray) * R2_STEP);
            let radius = sqrt(point.x);
            let angle = 2.0 * PI * point.y;
            var direction = tangent * (radius * cos(angle)) + bitangent * (radius * sin(angle))
                + normal * sqrt(max(1.0 - point.x, 0.0));
            // A direction under the triangle's plane would meet the surface itself.
            let under = dot(direction, triangle_normal);
            if under < 0.0 {
                direction -= 2.0 * under * triangle_normal;
            }
            if !contact_occluded(position, pixel_width, triangle_normal, direction) {
                unoccluded++;
            }
        }
        visibility = f32(unoccluded) / f32(CONTACT_RAYS);
    }
    textureStore(contact_raw_written, pixel, vec4<u32>(bitcast<u32>(nearest.depth), pack_term(visibility, normal), 0u, 0u));
}

// XeGTAO's weighted average depth filter (`XeGTAO_DepthMIPFilter`).
fn depth_mip_filter(depths: vec4<f32>) -> f32 {
    let farthest = max(max(depths.x, depths.y), max(depths.z, depths.w));
    let effect_radius = 0.75 * CONTACT_REACH * RADIUS_MULTIPLIER;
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

// Form B's depth chain: each invocation's 2 x 2 pixels' view depths at
// their nearest samples, then three levels each a weighted average of four
// below (`XeGTAO_PrefilterDepths16x16`, one level fewer, as a stage writes
// four storage textures at most under the Capability floor).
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

// Form B: XeGTAO's main pass (`XeGTAO_MainPass`) in camera-relative world
// space, CONTACT_SLICES slices of CONTACT_STEPS steps each side, the
// effect radius CONTACT_REACH, at the nearest sample's interpolated normal.
@compute @workgroup_size(8, 8)
fn horizon_contact(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let pixel = vec2<i32>(invocation.xy) * CONTACT_STRIDE;
    if any(pixel >= size) {
        return;
    }
    let nearest = nearest_sample(pixel);
    var visibility = 1.0;
    var normal = vec3<f32>(0.0, 0.0, 1.0);
    if nearest.depth > FARTHEST_CONTACT_DEPTH {
        let target_size = vec2<f32>(size);
        let normals = textureLoad(surface_normals, pixel, nearest.sample) * 2.0 - 1.0;
        normal = octahedral_decode(normals.zw);
        let axes = view_axes();
        let centre_point = vec2<f32>(pixel) + 0.5;
        let view_depth = textureLoad(contact_depths, pixel, 0).r * 0.99999;
        let centre = view_position(axes, centre_point, view_depth, target_size);
        let view_direction = normalize(-centre);
        let effect_radius = CONTACT_REACH * RADIUS_MULTIPLIER;
        let falloff_range = FALLOFF_RANGE * effect_radius;
        let falloff_from = effect_radius * (1.0 - FALLOFF_RANGE);
        let falloff_multiplier = -1.0 / falloff_range;
        let falloff_addend = falloff_from / falloff_range + 1.0;
        let screen_radius = effect_radius / (view_depth * camera.pixel_size_per_metre);
        var sum = saturate((10.0 - screen_radius) / 100.0) * 0.5;
        let minimum_step = PIXEL_TOO_CLOSE_THRESHOLD / screen_radius;
        let noise = pixel_noise(vec2<i32>(invocation.xy));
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
    textureStore(contact_raw_written, pixel, vec4<u32>(bitcast<u32>(nearest.depth), pack_term(visibility, normal), 0u, 0u));
}

// Both forms' filter: the raw term over (2 CONTACT_FILTER_RADIUS + 1)^2
// pixels, each weighted by its distance from the centre's plane and its
// normal's agreement with the centre's.
@compute @workgroup_size(8, 8)
fn filter_contact(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(contact_raw));
    let pixel = vec2<i32>(invocation.xy);
    if any(pixel >= size) {
        return;
    }
    var depth: f32;
    var centre: Term;
    var sum: f32;
    var weight_sum: f32;
    if CONTACT_STRIDE == 1 {
        let raw = textureLoad(contact_raw, pixel, 0).rg;
        depth = bitcast<f32>(raw.x);
        centre = unpack_term(raw.y);
        sum = centre.visibility;
        weight_sum = 1.0;
    } else {
        let nearest = nearest_sample(pixel);
        depth = nearest.depth;
        centre = Term(1.0, octahedral_decode((textureLoad(surface_normals, pixel, nearest.sample) * 2.0 - 1.0).zw));
        // Unoccluded where no lattice point shares the centre's surface.
        sum = 1e-4;
        weight_sum = 1e-4;
    }
    if depth <= FARTHEST_CONTACT_DEPTH {
        textureStore(contact_written, pixel, vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }
    let target_size = vec2<f32>(size);
    let axes = view_axes();
    let centre_view_depth = view_depth_of(depth);
    let centre_position = view_position(axes, vec2<f32>(pixel) + 0.5, centre_view_depth, target_size);
    let tolerance = FILTER_PLANE_TOLERANCE * centre_view_depth;
    let lattice_base = pixel - pixel % CONTACT_STRIDE;
    for (var row = -CONTACT_FILTER_RADIUS; row <= CONTACT_FILTER_RADIUS; row++) {
        for (var column = -CONTACT_FILTER_RADIUS; column <= CONTACT_FILTER_RADIUS; column++) {
            let neighbour = lattice_base + vec2<i32>(column, row) * CONTACT_STRIDE;
            if (CONTACT_STRIDE == 1 && row == 0 && column == 0) || any(neighbour < vec2<i32>(0)) || any(neighbour >= size) {
                continue;
            }
            let neighbour_raw = textureLoad(contact_raw, neighbour, 0).rg;
            let neighbour_depth = bitcast<f32>(neighbour_raw.x);
            if neighbour_depth <= FARTHEST_CONTACT_DEPTH {
                continue;
            }
            let term = unpack_term(neighbour_raw.y);
            let position = view_position(axes, vec2<f32>(neighbour) + 0.5, view_depth_of(neighbour_depth), target_size);
            let plane_distance = abs(dot(centre.normal, position - centre_position));
            let weight = saturate(1.0 - plane_distance / tolerance)
                * pow(saturate(dot(centre.normal, term.normal)), FILTER_NORMAL_POWER);
            sum += weight * term.visibility;
            weight_sum += weight;
        }
    }
    // GTAO's raw term overshoots 1 on open surfaces; a contact term only darkens.
    textureStore(contact_written, pixel, vec4<f32>(min(sum / weight_sum, 1.0), 0.0, 0.0, 0.0));
}

// The separable filter's centre: from the term the dispatch reads where it
// holds one at `pixel`, else from the targets.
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
        normal = octahedral_decode((textureLoad(surface_normals, pixel, nearest.sample) * 2.0 - 1.0).zw);
    }
    let view_depth = view_depth_of(max(depth, FARTHEST_CONTACT_DEPTH));
    let position = view_position(axes, vec2<f32>(pixel) + 0.5, view_depth, target_size);
    return FilterCentre(depth, normal, position, FILTER_PLANE_TOLERANCE * view_depth);
}

// One tap's weighted visibility and weight: `filter_contact`'s weight, its
// normal power of 8 as three products.
fn filter_tap(centre: FilterCentre, axes: ViewAxes, target_size: vec2<f32>, neighbour: vec2<i32>, raw: vec2<u32>) -> vec2<f32> {
    let neighbour_depth = bitcast<f32>(raw.x);
    if neighbour_depth <= FARTHEST_CONTACT_DEPTH {
        return vec2<f32>(0.0);
    }
    let term = unpack_term(raw.y);
    let position = view_position(axes, vec2<f32>(neighbour) + 0.5, view_depth_of(neighbour_depth), target_size);
    let plane_distance = abs(dot(centre.normal, position - centre.position));
    let agreement = saturate(dot(centre.normal, term.normal));
    let agreement_squared = agreement * agreement;
    let agreement_fourth = agreement_squared * agreement_squared;
    let weight = saturate(1.0 - plane_distance / centre.tolerance) * agreement_fourth * agreement_fourth;
    return vec2<f32>(weight * term.visibility, weight);
}

// The separable filter's first dispatch: the raw term over 2
// CONTACT_FILTER_RADIUS + 1 lattice points along each lattice row.
@compute @workgroup_size(8, 8)
fn filter_across(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(contact_raw));
    let pixel = vec2<i32>(i32(invocation.x), i32(invocation.y) * CONTACT_STRIDE);
    if any(pixel >= size) {
        return;
    }
    let target_size = vec2<f32>(size);
    let axes = view_axes();
    let centre = filter_centre(pixel, textureLoad(contact_raw, pixel, 0).rg, pixel.x % CONTACT_STRIDE == 0, axes, target_size);
    // Unoccluded where no lattice point shares the centre's surface.
    var sum = vec2<f32>(1e-4);
    if centre.depth > FARTHEST_CONTACT_DEPTH {
        let base = pixel.x - pixel.x % CONTACT_STRIDE;
        for (var column = -CONTACT_FILTER_RADIUS; column <= CONTACT_FILTER_RADIUS; column++) {
            let neighbour = vec2<i32>(base + column * CONTACT_STRIDE, pixel.y);
            if neighbour.x < 0 || neighbour.x >= size.x {
                continue;
            }
            sum += filter_tap(centre, axes, target_size, neighbour, textureLoad(contact_raw, neighbour, 0).rg);
        }
    }
    textureStore(contact_across_written, pixel, vec4<u32>(bitcast<u32>(centre.depth), pack_term(sum.x / sum.y, centre.normal), 0u, 0u));
}

// The separable filter's second dispatch: the first's term over 2
// CONTACT_FILTER_RADIUS + 1 lattice rows down each column.
@compute @workgroup_size(8, 8)
fn filter_down(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(contact_across));
    let pixel = vec2<i32>(invocation.xy);
    if any(pixel >= size) {
        return;
    }
    let target_size = vec2<f32>(size);
    let axes = view_axes();
    let centre = filter_centre(pixel, textureLoad(contact_across, pixel, 0).rg, pixel.y % CONTACT_STRIDE == 0, axes, target_size);
    if centre.depth <= FARTHEST_CONTACT_DEPTH {
        textureStore(contact_written, pixel, vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }
    var sum = vec2<f32>(1e-4);
    let base = pixel.y - pixel.y % CONTACT_STRIDE;
    for (var row = -CONTACT_FILTER_RADIUS; row <= CONTACT_FILTER_RADIUS; row++) {
        let neighbour = vec2<i32>(pixel.x, base + row * CONTACT_STRIDE);
        if neighbour.y < 0 || neighbour.y >= size.y {
            continue;
        }
        sum += filter_tap(centre, axes, target_size, neighbour, textureLoad(contact_across, neighbour, 0).rg);
    }
    textureStore(contact_written, pixel, vec4<f32>(min(sum.x / sum.y, 1.0), 0.0, 0.0, 0.0));
}
