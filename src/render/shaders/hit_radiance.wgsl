// A ray's hit on the scene a module binds: its surface, and the light it sends back from the Probes and the lights
// there. The terms that read no binding are hit_shading.wgsl's.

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

// The surface a ray met: its position in the TLAS's frame, and its normal on the side the ray met.
struct HitSurface {
    // False, and every other field zero, for a hit on an Instance without a Mesh.
    has_mesh: bool,
    back_face: bool,
    position: vec3<f32>,
    normal: vec3<f32>,
    // How far along `normal` the hit's shadow rays start.
    offset: f32,
    colour: BounceColour,
}

// The surface at `hit`, which a ray from `origin`, in the TLAS's frame, met along `direction`.
fn hit_surface(hit: RayIntersection, origin: vec3<f32>, direction: vec3<f32>) -> HitSurface {
    // A TLAS entry's custom data is its Instance's slot.
    let instance = instances[hit.instance_custom_data];
    if instance.mesh == NO_MESH {
        return HitSurface();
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
    return HitSurface(true, back_face, position, select(normal, -normal, back_face), offset, unpack_bounce_colour(packed_colour));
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

// Whether lookups are at a ray's hit, and not at a drawn surface, which reads the Probes as the lit pass does.
var<private> looks_up_a_hit: bool = true;

// A hit reads each Cascade's filled Probes out to `LOOKUP_REACH_SPACINGS` from the camera itself, not from its lookup
// box.
fn read_box_first(cascade: u32) -> vec3<f32> {
    if !looks_up_a_hit {
        return probe_cascades[cascade].lookup_first;
    }
    let filled_first = vec3<f32>(probe_cascades[cascade].filled_first);
    return max(camera_in_cascade(cascade) - LOOKUP_REACH_SPACINGS, filled_first);
}

fn read_box_last(cascade: u32) -> vec3<f32> {
    if !looks_up_a_hit {
        return probe_cascades[cascade].lookup_last;
    }
    let filled_last = vec3<f32>(probe_cascades[cascade].filled_end) - 1.0;
    return min(camera_in_cascade(cascade) + LOOKUP_REACH_SPACINGS, filled_last);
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

// A Probe's light along `normal`, at a hit carried there along `normal` from where the optimizer moved the Probe by its
// translational gradient [ref:ward-heckbert-1992-gradient-interpolation].
fn probe_irradiance_along(cascade: u32, cage: ProbeCage, corner: u32, normal: vec3<f32>, moved: vec3<f32>) -> vec4<f32> {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_cascades[cascade].scroll);
    let coordinates = probe_map_coordinates(stored, normal, PROBE_IRRADIANCE_SIDE_TEXELS);
    let held = textureSampleLevel(probe_irradiance, probe_sampler, coordinates, cascade, 0.0);
    if !looks_up_a_hit {
        return held;
    }
    let gradient = textureSampleLevel(probe_irradiance_gradient, probe_sampler, coordinates, cascade, 0.0).rgb;
    let steps = probe_carry_steps(cage.from_first - moved, hit_lookup_bias, corner, normal);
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

// What a Lambertian `surface`, met `ray_length` along `direction`, sends
// back: its emissive, and what it reflects of the Probes' light, of each
// directional light and, with `point_lit`, of the first HIT_POINT_LIGHTS point
// lights that reach it and that it faces, whose shadow rays meet nothing.
fn shade_hit(surface: HitSurface, direction: vec3<f32>, ray_length: f32, point_lit: bool) -> vec3<f32> {
    let normal = surface.normal;
    let origin = surface.position + normal * surface.offset;
    let from_camera = camera_relative_position(camera.tlas_anchor, vec3<f32>(0.0), camera.anchor, camera.offset, surface.position);
    var radiance = surface.colour.emissive + surface.colour.diffuse_colour / PI * hit_indirect_illuminance(from_camera, normal, direction);
    var cell = NO_LIGHT_GRID_CELL;
    if point_lit {
        cell = finest_light_grid_cell(from_camera);
    }
    var entry_count = light.directional_light_count;
    if cell != NO_LIGHT_GRID_CELL {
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
                radiance += lambertian_radiance(surface.colour.diffuse_colour, normal, to_light, illuminance);
            }
        }
    }
    if reaching > HIT_POINT_LIGHTS {
        atomicAdd(&probe_update_counts.hit_lights_overflowed, reaching - HIT_POINT_LIGHTS);
    }
    return radiance;
}
