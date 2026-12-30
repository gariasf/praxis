// From one pixel of each tile, the share of the Probes' light there that its rays find past the surfaces near it or
// sent back by them; then that share averaged over the tiles about each.

// Farther, the squares a ray's origin comes from would overflow f32.
const FARTHEST_TRACED_DEPTH: f32 = 1e-18;

// A ray that meets a triangle's back nearer than this leaves the mesh it stands on, whose BLAS holds another LOD.
const OWN_MESH_METRES: f32 = 0.1;

const BRIGHTEST_SHARE: f32 = 2.0;

// How far the rays of a surface at `position`, from the camera, reach.
fn near_ray_reach(position: vec3<f32>) -> f32 {
    var shares: array<f32, CASCADE_COUNT>;
    var spacings_metres: array<f32, CASCADE_COUNT>;
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        spacings_metres[cascade] = probe_cascades[cascade].spacing_metres;
        let grid = (position - probe_cascades[cascade].first_from_camera) / spacings_metres[cascade];
        shares[cascade] = probe_cage(grid, probe_cascades[cascade].lookup_first, probe_cascades[cascade].lookup_last).share;
    }
    return NEAR_RAY_REACH_SPACINGS * blended_spacing(shares, spacings_metres);
}

// The luminance of the illuminance a surface has where all its hemisphere sends it what this ray finds: `missed` where
// it meets nothing within `reach`, or what a freed slot held.
fn near_ray_illuminance(origin: vec3<f32>, direction: vec3<f32>, reach: f32, offset: f32, missed: f32) -> f32 {
    var hit = first_intersection(0u, 0xffu, origin, direction, 0.0, reach);
    if hit.kind != RAY_QUERY_INTERSECTION_NONE && !hit.front_face && hit.t < OWN_MESH_METRES {
        hit = first_intersection(0u, 0xffu, origin, direction, min(hit.t + offset, reach), reach);
    }
    if hit.kind == RAY_QUERY_INTERSECTION_NONE {
        return missed;
    }
    let surface = hit_surface(hit, origin, direction);
    if !surface.has_mesh {
        return missed;
    }
    return PI * dot(shade_hit(surface, direction, hit.t, false), LUMINANCE_COEFFICIENTS);
}

@compute @workgroup_size(8, 8)
fn trace_near_rays(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let tile = vec2<i32>(invocation.xy);
    if any(tile >= vec2<i32>(textureDimensions(near_rays_raw_written))) {
        return;
    }
    let pixel = near_ray_pixel(tile, size);
    let nearest = nearest_sample(pixel);
    if nearest.depth <= FARTHEST_TRACED_DEPTH {
        textureStore(near_rays_raw_written, tile, vec4<u32>(0u));
        return;
    }
    let normals = textureLoad(surface_normals, pixel, nearest.sample) * 2.0 - 1.0;
    let triangle_normal = octahedral_decode(normals.xy);
    let normal = octahedral_decode(normals.zw);
    let position = position_at(camera.view_proj, vec2<f32>(pixel) + 0.5, nearest.depth, vec2<f32>(size));
    looks_up_a_hit = false;
    let held_illuminance = cascades_illuminance(position, normal, normalize(-position), light.ambient_illuminance.rgb);
    looks_up_a_hit = true;
    let held = dot(held_illuminance, LUMINANCE_COEFFICIENTS);

    let tlas_position = camera_relative_position(camera.anchor, camera.offset, camera.tlas_anchor, vec3<f32>(0.0), position);
    let extent = max(abs(tlas_position), abs(position));
    let pixel_metres = camera.pixel_size_per_metre * camera.view_proj[3].z / nearest.depth;
    let offset = max(HIT_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0)), pixel_metres);
    let origin = tlas_position + triangle_normal * offset;
    let reach = near_ray_reach(position);
    let noise = near_ray_noise(tile);
    var found = 0.0;
    for (var ray = 0u; ray < NEAR_RAYS; ray++) {
        var direction = near_ray_direction(ray, noise, normal);
        // Off the triangle's plane where the interpolated normal leans a ray under it.
        direction -= 2.0 * min(dot(direction, triangle_normal), 0.0) * triangle_normal;
        found += near_ray_illuminance(origin, direction, reach, offset, held);
    }
    let share = select(1.0, clamp(found / (f32(NEAR_RAYS) * held), 0.0, BRIGHTEST_SHARE), held > 1e-6);
    textureStore(near_rays_raw_written, tile, vec4<u32>(bitcast<u32>(nearest.depth), pack_term(share, normal), 0u, 0u));
}

const FILTER_GROUP: i32 = 8;
// The tiles a window reaches before its centre; it reaches one fewer past it.
const FILTER_REACH: i32 = i32(NEAR_RAY_WINDOW) / 2;
const FILTER_SPAN: i32 = FILTER_GROUP + 2 * FILTER_REACH;

struct FilterTile {
    position: vec3<f32>,
    share: f32,
    normal: vec3<f32>,
    // 0 for a tile past the target or whose pixel shows the background.
    depth: f32,
}

var<workgroup> filter_tiles: array<FilterTile, FILTER_SPAN * FILTER_SPAN>;

@compute @workgroup_size(FILTER_GROUP, FILTER_GROUP)
fn filter_near_rays(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32
) {
    let tiles = vec2<i32>(textureDimensions(near_rays_raw));
    let size = vec2<i32>(textureDimensions(depth_target));
    let corner = vec2<i32>(group.xy) * FILTER_GROUP - FILTER_REACH;
    for (var index = i32(local_index); index < FILTER_SPAN * FILTER_SPAN; index += FILTER_GROUP * FILTER_GROUP) {
        let tile = corner + vec2<i32>(index % FILTER_SPAN, index / FILTER_SPAN);
        var held = FilterTile();
        if all(tile >= vec2<i32>(0)) && all(tile < tiles) {
            let raw = textureLoad(near_rays_raw, tile, 0).rg;
            let depth = bitcast<f32>(raw.x);
            if depth > FARTHEST_TRACED_DEPTH {
                let term = unpack_term(raw.y);
                let point = vec2<f32>(near_ray_pixel(tile, size)) + 0.5;
                held = FilterTile(position_at(camera.view_proj, point, depth, vec2<f32>(size)), term.visibility, term.normal, depth);
            }
        }
        filter_tiles[index] = held;
    }
    workgroupBarrier();
    let tile = vec2<i32>(group.xy) * FILTER_GROUP + vec2<i32>(local.xy);
    if any(tile >= tiles) {
        return;
    }
    let place = vec2<i32>(local.xy) + FILTER_REACH;
    let centre = filter_tiles[place.y * FILTER_SPAN + place.x];
    if centre.depth == 0.0 {
        textureStore(near_rays_written, tile, vec4<u32>(0u));
        return;
    }
    let view_depth = camera.view_proj[3].z / centre.depth;
    var sum = 0.0;
    var weight_sum = 0.0;
    for (var row = -FILTER_REACH; row < FILTER_REACH; row++) {
        for (var column = -FILTER_REACH; column < FILTER_REACH; column++) {
            let tap = filter_tiles[(place.y + row) * FILTER_SPAN + place.x + column];
            if tap.depth > 0.0 {
                let weight = near_ray_tap_weight(tap.position - centre.position, centre.normal, tap.normal, view_depth);
                sum += weight * tap.share;
                weight_sum += weight;
            }
        }
    }
    textureStore(near_rays_written, tile, vec4<u32>(bitcast<u32>(centre.depth), pack_term(sum / weight_sum, centre.normal), 0u, 0u));
}
