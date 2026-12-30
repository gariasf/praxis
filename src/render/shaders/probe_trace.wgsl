@compute @workgroup_size(PROBE_TRACE_WORKGROUP_SIZE)
fn trace_probe_rays(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let ray = invocation.x;
    let slot = invocation.y;
    let index = probe_slots[slot / 4u][slot % 4u];
    let cascade = index / PROBE_COUNT;
    let spacing_metres = probe_cascades[cascade].spacing_metres;
    let probe = probe_stored_at(probe_at(index), probe_cascades[cascade].scroll);
    let filled_first = probe_cascades[cascade].filled_first;
    let word = probe_word_if_filled(probe_states[index], probe, filled_first, probe_cascades[cascade].filled_end);
    let moved = probe_moved_by(word);
    let origin = camera_relative_position(
        probe_cascades[cascade].anchor,
        probe_cascades[cascade].offset,
        camera.tlas_anchor,
        vec3<f32>(0.0),
        (probe_offset(probe) + moved) * spacing_metres
    );
    let direction = probe_ray_directions[ray].xyz;
    let scene_hit = scene_intersection(0u, 0xffu, origin, direction, 0.0, UNBOUNDED_RAY_DISTANCE);
    let hit = scene_hit.intersection;
    let result_index = slot * PROBE_RAYS + ray;
    if hit.kind == RAY_QUERY_INTERSECTION_NONE {
        let sky_radiance = select(light.ambient_illuminance.rgb / PI, sky_view_luminance(direction), light.has_sky != 0u);
        probe_rays[result_index] = vec4<f32>(sky_radiance, PROBE_MISS);
        return;
    }
    let surface = hit_surface(hit, origin, direction);
    if !surface.has_mesh {
        probe_rays[result_index] = vec4<f32>(0.0, 0.0, 0.0, NO_SAMPLE);
        return;
    }
    if distance(surface.position, origin + direction * hit.t) > surface.offset {
        atomicAdd(&probe_update_counts.hits_off_their_triangle, 1u);
    }
    let radiance = shade_hit(surface, direction, hit.t, true);
    let signed_distance = select(hit.t, -hit.t, surface.back_face) / spacing_metres;
    let marked = (bitcast<u32>(signed_distance) & ~1u) | u32(scene_hit.dynamic);
    probe_rays[result_index] = vec4<f32>(radiance, bitcast<f32>(marked));
}
