// The share of the largest coordinate of a hit, rebuilt from its triangle,
// of its ray's origin and of its triangle's corners about their Instance's
// pivot, and of 1 m at least, that its shadow rays leave it by, past the few
// 2^-24 of it that rebuilding and placing round by
// [ref:wachter-binder-2019-offset-error].
const HIT_OFFSET_SCALE: f32 = 1.52587890625e-5; // 2^-16

// The corner the index Arena holds at `index`, in mesh space, of a Mesh
// whose vertices start at `first_vertex`.
fn triangle_corner(first_vertex: u32, index: u32) -> vec3<f32> {
    let position = vertices[first_vertex + indices[index]].position;
    return vec3<f32>(position[0], position[1], position[2]);
}

// The Material a hit on BLAS triangle `triangle` of `mesh` reads: `override_material`,
// else that of the Primitive whose run holds the triangle, or NO_MATERIAL.
fn hit_material(override_material: u32, mesh: u32, triangle: u32) -> u32 {
    if override_material != NO_MATERIAL {
        return override_material;
    }
    let first_entry = meshes[mesh].first_primitive;
    for (var primitive = 0u; primitive < meshes[mesh].primitive_count; primitive++) {
        if triangle < indices[first_entry + 2u * primitive] {
            return indices[first_entry + 2u * primitive + 1u];
        }
    }
    return NO_MATERIAL;
}

// The light the Probes held, the frame before
// [ref:majercik-2019-ddgi-multiple-bounces], at a hit at `from_camera`
// facing `normal`, met along `direction`. Past the Cascades it
// is the sky's, and while no cage of the last one is filled none, so the
// first updates of a room no light reaches leave it none.
fn hit_indirect_illuminance(from_camera: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    let facing = lookup_normal(normal, direction);
    let last = CASCADE_COUNT - 1u;
    let none_filled = any(probe_cascades[last].filled_first + 1u >= probe_cascades[last].filled_end);
    let outside = select(light.ambient_illuminance.rgb, vec3<f32>(0.0), none_filled);
    hit_lookup_bias = probe_sample_bias(facing, -direction);
    return cascades_illuminance(from_camera, facing, -direction, outside);
}

// A hit reads each Cascade's filled Probes out to `LOOKUP_REACH_SPACINGS` from the camera itself, not from its lookup
// box.
fn read_box_first(cascade: u32) -> vec3<f32> {
    let filled_first = vec3<f32>(probe_cascades[cascade].filled_first);
    return max(camera_in_cascade(cascade) - hit_reach_spacings(cascade), filled_first);
}

fn read_box_last(cascade: u32) -> vec3<f32> {
    let filled_last = vec3<f32>(probe_cascades[cascade].filled_end) - 1.0;
    return min(camera_in_cascade(cascade) + hit_reach_spacings(cascade), filled_last);
}

fn hit_reach_spacings(cascade: u32) -> vec3<f32> {
    if WIDE_FINEST_CASCADE && cascade > 0u {
        return vec3<f32>(14.0, LOOKUP_REACH_SPACINGS.y, 14.0);
    }
    return LOOKUP_REACH_SPACINGS;
}

fn read_reach_spacings() -> vec3<f32> {
    return LOOKUP_REACH_SPACINGS;
}

// The camera in Probe indices of `cascade`.
fn camera_in_cascade(cascade: u32) -> vec3<f32> {
    return -probe_cascades[cascade].first_from_camera / probe_cascades[cascade].spacing_metres;
}

// The bias `cascades_illuminance` adds to the hit, in spacings; set before each lookup at a hit.
var<private> hit_lookup_bias: vec3<f32>;

// Whether a lookup carries each Probe's light by its gradient, which the lit pass's does not.
var<private> carries_light: bool = true;

// A Probe's light along `normal`, carried to the hit along `normal` from where the optimizer moved the Probe by its
// translational gradient [ref:ward-heckbert-1992-gradient-interpolation].
fn probe_irradiance_along(cascade: u32, cage: ProbeCage, corner: u32, normal: vec3<f32>, moved: vec3<f32>) -> vec4<f32> {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, normal, PROBE_IRRADIANCE_SIDE_TEXELS);
    let held = textureSampleLevel(probe_irradiance, probe_sampler, coordinates, cascade, 0.0);
    let gradient = textureSampleLevel(probe_irradiance_gradient, probe_sampler, coordinates, cascade, 0.0).rgb;
    let steps = probe_carry_steps(cage.from_first - moved, hit_lookup_bias, corner, normal);
    if !carries_light {
        return held;
    }
    return vec4<f32>(probe_light_carried(held.rgb, gradient, steps), held.a);
}

// The cell that holds a point at `from_camera`, of the finest Cascade that has one.
fn finest_light_grid_cell(from_camera: vec3<f32>) -> u32 {
    for (var cascade = 0u; cascade < CASCADE_COUNT; cascade++) {
        let from_first = from_camera - probe_cascades[cascade].first_from_camera;
        let cell = light_grid_cell(cascade, from_first, probe_cascades[cascade].spacing_metres);
        if cell != NO_LIGHT_GRID_CELL {
            return cell;
        }
    }
    return NO_LIGHT_GRID_CELL;
}

// What a Lambertian hit of `colour` at `position`, in the TLAS's frame,
// facing `normal`, met `ray_length` along `direction`, sends back: its
// emissive, and what it reflects of the Probes' light, of each directional
// light and of the first HIT_POINT_LIGHTS point lights that reach it and that
// it faces, whose shadow rays, leaving it by `offset`, meet nothing.
// The tile's light from the Probes, which `NEAR_RAY_HITS_LIT_AS_TILE` gives its hits too.
var<private> tile_illuminance: vec3<f32>;

fn near_hit_indirect_illuminance(from_camera: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    if NEAR_RAY_HITS_LIT_AS_TILE {
        return tile_illuminance;
    }
    return hit_indirect_illuminance(from_camera, normal, direction);
}

fn shade_hit(colour: BounceColour, position: vec3<f32>, normal: vec3<f32>, direction: vec3<f32>, ray_length: f32, offset: f32) -> vec3<f32> {
    let origin = position + normal * offset;
    let from_camera = camera_relative_position(camera.tlas_anchor, vec3<f32>(0.0), camera.anchor, camera.offset, position);
    var radiance = colour.emissive + colour.diffuse_colour / PI * near_hit_indirect_illuminance(from_camera, normal, direction);
    let cell = finest_light_grid_cell(from_camera);
    var entry_count = light.directional_light_count;
    if NEAR_RAY_HIT_LAMPS && cell != NO_LIGHT_GRID_CELL {
        entry_count += light_grid[cell].light_count;
    }
    var reaching = 0u;
    for (var entry = 0u; entry < entry_count; entry++) {
        var to_light: vec3<f32>;
        var illuminance: vec3<f32>;
        var ray_end = UNBOUNDED_RAY_DISTANCE;
        if entry < light.directional_light_count {
            to_light = normalize(-lights[entry].offset);
            illuminance = lights[entry].intensity;
        } else {
            let point = lights[light_grid[cell].lights[entry - light.directional_light_count]];
            let light_offset = point_light_position(point, camera.tlas_anchor, vec3<f32>(0.0)) - origin;
            let distance_squared = dot(light_offset, light_offset);
            if distance_squared >= point.range * point.range || dot(normal, light_offset) <= 0.0 {
                continue;
            }
            reaching++;
            if reaching > HIT_POINT_LIGHTS {
                continue;
            }
            let held_squared = max(distance_squared, MINIMUM_LIGHT_DISTANCE_SQUARED);
            ray_end = sqrt(held_squared);
            to_light = light_offset / ray_end;
            illuminance = point.intensity * hit_point_light_attenuation(held_squared, point.range, ray_length);
        }
        if dot(normal, to_light) > 0.0 {
            let blocker = first_intersection(RAY_FLAG_TERMINATE_ON_FIRST_HIT, 0xffu, origin, to_light, 0.0, ray_end);
            if blocker.kind == RAY_QUERY_INTERSECTION_NONE {
                radiance += lambertian_radiance(colour.diffuse_colour, normal, to_light, illuminance);
            }
        }
    }
    if reaching > HIT_POINT_LIGHTS {
        atomicAdd(&probe_update_counts.hit_lights_overflowed, reaching - HIT_POINT_LIGHTS);
    }
    return radiance;
}

// The light a ray along `direction` from `origin`, in the TLAS's frame, brings back from its hit, as
// `trace_probe_rays` finds it.
fn near_hit_radiance(hit: RayIntersection, origin: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    // A TLAS entry's custom data is its Instance's slot.
    let instance = instances[hit.instance_custom_data];
    if instance.mesh == NO_MESH {
        return vec3<f32>(0.0);
    }
    let first_vertex = meshes[instance.mesh].first_vertex;
    let first_index = meshes[instance.mesh].first_index + 3u * hit.primitive_index;
    let first = triangle_corner(first_vertex, first_index);
    let second = triangle_corner(first_vertex, first_index + 1u);
    let third = triangle_corner(first_vertex, first_index + 2u);
    let normal = hit_normal(instance.rotation_scale, second - first, third - first);
    let on_triangle = first + hit.barycentrics.x * (second - first) + hit.barycentrics.y * (third - first);
    let position = camera_relative_position(instance.anchor, instance.offset, camera.tlas_anchor, vec3<f32>(0.0), instance.rotation_scale * on_triangle);
    let corners = max(
        abs(instance.rotation_scale * first),
        max(abs(instance.rotation_scale * second), abs(instance.rotation_scale * third))
    );
    let extent = max(max(abs(origin), abs(position)), corners);
    let offset = HIT_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0));
    let material = hit_material(instance.material_id, instance.mesh, hit.primitive_index);
    var packed_colour = vec2<u32>(0u);
    if material != NO_MATERIAL {
        packed_colour = materials[material].extra.yz;
    }
    let back_face = dot(normal, direction) > 0.0;
    return shade_hit(unpack_bounce_colour(packed_colour), position, select(normal, -normal, back_face), direction, hit.t, offset);
}

const NEAR_RAY_BACKGROUND_DEPTH: f32 = 1e-18;
const NEAR_RAY_PLANE_TOLERANCE: f32 = 0.044;

// A ray that meets the back of a triangle this near leaves the mesh it stands on, whose BLAS holds another LOD.
const NEAR_RAY_OWN_MESH_METRES: f32 = 0.1;

fn near_direction(ray: u32, noise: vec2<f32>, normal: vec3<f32>) -> vec3<f32> {
    let share = (f32(ray) + noise.x) / f32(NEAR_RAYS);
    let angle = 2.0 * PI * fract(f32(ray) * 0.61803398875 + noise.y);
    let side = select(-1.0, 1.0, normal.z >= 0.0);
    let scale = -1.0 / (side + normal.z);
    let mixed = normal.x * normal.y * scale;
    let tangent = vec3<f32>(1.0 + side * normal.x * normal.x * scale, side * mixed, -side * normal.x);
    let bitangent = vec3<f32>(mixed, side + normal.y * normal.y * scale, -normal.y);
    let radius = sqrt(share);
    return normalize(radius * (cos(angle) * tangent + sin(angle) * bitangent) + sqrt(1.0 - share) * normal);
}

// The rays of one pixel of each tile: what they find of the light the Probes give that pixel, as a share of it.
@compute @workgroup_size(8, 8)
fn trace_near_rays(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let size = vec2<i32>(textureDimensions(depth_target));
    let tile = vec2<i32>(invocation.xy);
    if any(tile * i32(NEAR_RAY_TILE) >= size) {
        return;
    }
    let pixel = near_ray_pixel(tile, size);
    var depth = 0.0;
    var nearest = 0;
    for (var sample = 0; sample < 4; sample++) {
        let sample_depth = textureLoad(depth_target, pixel, sample);
        if sample_depth > depth {
            depth = sample_depth;
            nearest = sample;
        }
    }
    if depth <= NEAR_RAY_BACKGROUND_DEPTH {
        textureStore(near_rays_raw_written, tile, vec4<u32>(0u));
        return;
    }
    let normals = textureLoad(surface_normals, pixel, nearest) * 2.0 - 1.0;
    let triangle_normal = octahedral_decode(normals.xy);
    let normal = octahedral_decode(normals.zw);
    let point = vec2<f32>(pixel) + 0.5;
    let position = position_at(camera.view_proj, point, depth, vec2<f32>(size));
    let view_depth = camera.view_proj[3].z / depth;
    let view_direction = normalize(-position);
    carries_light = false;
    let held = cascades_illuminance(position, normal, view_direction, light.ambient_illuminance.rgb);
    carries_light = true;
    tile_illuminance = held;
    let held_luminance = dot(held, LUMINANCE_COEFFICIENTS);

    var reach = NEAR_RAY_REACH_METRES;
    if reach == 0.0 {
        reach = lighting_reach(position, NEAR_RAY_REACH_SPACINGS);
    }
    let tlas_position = camera_relative_position(camera.anchor, camera.offset, camera.tlas_anchor, vec3<f32>(0.0), position);
    let extent = max(abs(tlas_position), abs(position));
    let offset = max(HIT_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0)), view_depth * camera.pixel_size_per_metre);
    let origin = tlas_position + triangle_normal * offset;
    let place = vec2<f32>(tile);
    var noise = fract(vec2<f32>(
        dot(place, vec2<f32>(0.75487766624669276, 0.56984029099805327)),
        52.9829189 * fract(dot(place, vec2<f32>(0.06711056, 0.00583715)))
    ));
    if NEAR_RAY_FILTER_WINDOW > 0 {
        let window = u32(max(NEAR_RAY_FILTER_WINDOW, 1));
        let cell = vec2<u32>(tile) % window;
        // An odd stride walks the window's cells once each, in an order that keeps neighbours apart.
        let turn = 5u * (cell.x + window * cell.y) % (window * window);
        noise = vec2<f32>((f32(turn) + 0.5) / f32(window * window), fract(f32(turn) * 0.75487766624669276));
    }
    var found = 0.0;
    for (var ray = 0u; ray < NEAR_RAYS; ray++) {
        var direction = near_direction(ray, noise, normal);
        direction -= 2.0 * min(dot(direction, triangle_normal), 0.0) * triangle_normal;
        var hit = first_intersection(0u, 0xffu, origin, direction, 0.0, reach);
        if hit.kind != RAY_QUERY_INTERSECTION_NONE && !hit.front_face && hit.t < NEAR_RAY_OWN_MESH_METRES {
            hit = first_intersection(0u, 0xffu, origin, direction, hit.t + offset, reach);
        }
        if hit.kind != RAY_QUERY_INTERSECTION_NONE {
            if NEAR_RAY_HITS_LIT {
                found += PI * dot(near_hit_radiance(hit, origin, direction), LUMINANCE_COEFFICIENTS);
            }
        } else if NEAR_RAY_MISS_ALONG_RAY {
            hit_lookup_bias = probe_sample_bias(direction, -direction);
            let beyond = cascades_illuminance(position + direction * reach, direction, -direction, light.ambient_illuminance.rgb);
            found += dot(beyond, LUMINANCE_COEFFICIENTS);
        } else {
            found += held_luminance;
        }
    }
    let share = select(1.0, clamp(found / (f32(NEAR_RAYS) * held_luminance), 0.0, 2.0), held_luminance > 1e-6);
    textureStore(near_rays_raw_written, tile, vec4<u32>(bitcast<u32>(depth), pack_term(share, normal), 0u, 0u));
}

const FILTER_GROUP: i32 = 8;
// The farthest tile a window or a radius reaches to either side.
const FILTER_EDGE: i32 = 4;
const FILTER_SPAN: i32 = FILTER_GROUP + 2 * FILTER_EDGE;

struct FilterTile {
    position: vec3<f32>,
    share: f32,
    normal: vec3<f32>,
    depth: f32,
}

var<workgroup> filter_tiles: array<FilterTile, FILTER_SPAN * FILTER_SPAN>;

// The rays' result averaged over the tiles about each, by plane and normal.
@compute @workgroup_size(FILTER_GROUP, FILTER_GROUP)
fn filter_near_rays(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(local_invocation_index) local_index: u32
) {
    let tiles = vec2<i32>(textureDimensions(near_rays_raw));
    let size = vec2<i32>(textureDimensions(depth_target));
    let corner = vec2<i32>(group.xy) * FILTER_GROUP - FILTER_EDGE;
    for (var index = i32(local_index); index < FILTER_SPAN * FILTER_SPAN; index += FILTER_GROUP * FILTER_GROUP) {
        let tile = corner + vec2<i32>(index % FILTER_SPAN, index / FILTER_SPAN);
        var held = FilterTile(vec3<f32>(0.0), 0.0, vec3<f32>(0.0), 0.0);
        if all(tile >= vec2<i32>(0)) && all(tile < tiles) {
            let raw = textureLoad(near_rays_raw, tile, 0).rg;
            let depth = bitcast<f32>(raw.x);
            if depth > NEAR_RAY_BACKGROUND_DEPTH {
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
    let place = vec2<i32>(local.xy) + FILTER_EDGE;
    let centre = filter_tiles[place.y * FILTER_SPAN + place.x];
    if centre.depth == 0.0 {
        textureStore(near_rays_written, tile, vec4<u32>(0u));
        return;
    }
    let tolerance = NEAR_RAY_PLANE_TOLERANCE * camera.view_proj[3].z / centre.depth;
    var sum = 0.0;
    var weight_sum = 0.0;
    let first = select(-NEAR_RAY_FILTER_RADIUS, -NEAR_RAY_FILTER_WINDOW / 2, NEAR_RAY_FILTER_WINDOW > 0);
    let end = select(NEAR_RAY_FILTER_RADIUS + 1, first + NEAR_RAY_FILTER_WINDOW, NEAR_RAY_FILTER_WINDOW > 0);
    for (var row = first; row < end; row++) {
        for (var column = first; column < end; column++) {
            let index = (place.y + row) * FILTER_SPAN + place.x + column;
            let neighbour_depth = filter_tiles[index].depth;
            if neighbour_depth == 0.0 {
                continue;
            }
            let plane_distance = abs(dot(centre.normal, filter_tiles[index].position - centre.position));
            let weight = contact_tap_weight(plane_distance, tolerance, dot(centre.normal, filter_tiles[index].normal));
            sum += weight * filter_tiles[index].share;
            weight_sum += weight;
        }
    }
    let raw_depth = bitcast<u32>(centre.depth);
    textureStore(near_rays_written, tile, vec4<u32>(raw_depth, pack_term(sum / max(weight_sum, 1e-6), centre.normal), 0u, 0u));
}
