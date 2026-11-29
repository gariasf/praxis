// The Probes' light in place of the constant ambient, which a point outside the filled Probes keeps.
fn indirect_illuminance(position: vec3<f32>, normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    let cascade_centre = camera_relative_position(
        probe_update.cascade_anchor,
        probe_update.cascade_offset,
        camera.anchor,
        camera.offset,
        vec3<f32>(0.0)
    );
    let cage = probe_cage(
        position + probe_sample_bias(normal, view_direction) - cascade_centre,
        probe_update.filled_first,
        probe_update.filled_end
    );
    if !cage.filled {
        return light.ambient_illuminance.rgb;
    }
    let moments = array<vec2<f32>, 8>(
        probe_moments_toward(cage, 0u),
        probe_moments_toward(cage, 1u),
        probe_moments_toward(cage, 2u),
        probe_moments_toward(cage, 3u),
        probe_moments_toward(cage, 4u),
        probe_moments_toward(cage, 5u),
        probe_moments_toward(cage, 6u),
        probe_moments_toward(cage, 7u)
    );
    let irradiance = array<vec3<f32>, 8>(
        probe_irradiance_along(cage, 0u, normal),
        probe_irradiance_along(cage, 1u, normal),
        probe_irradiance_along(cage, 2u, normal),
        probe_irradiance_along(cage, 3u, normal),
        probe_irradiance_along(cage, 4u, normal),
        probe_irradiance_along(cage, 5u, normal),
        probe_irradiance_along(cage, 6u, normal),
        probe_irradiance_along(cage, 7u, normal)
    );
    return probe_blend(cage.from_first, normal, moments, irradiance) / PROBE_LIGHT_SCALE;
}

// At the Probe itself the point lies within any depth, so any texel serves.
fn probe_moments_toward(cage: ProbeCage, corner: u32) -> vec2<f32> {
    let from_probe = cage.from_first - vec3<f32>(probe_cage_corner(corner));
    let length_squared = dot(from_probe, from_probe);
    let direction = select(vec3<f32>(0.0, 0.0, 1.0), from_probe * inverseSqrt(length_squared), length_squared > 0.0);
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_update.cascade_scroll);
    let coordinates = probe_map_coordinates(stored, direction, PROBE_DEPTH_MOMENTS_SIDE_TEXELS);
    return textureSampleLevel(probe_depth_moments, probe_sampler, coordinates, 0.0).rg;
}

fn probe_irradiance_along(cage: ProbeCage, corner: u32, normal: vec3<f32>) -> vec3<f32> {
    let stored = stored_probe(cage.first + probe_cage_corner(corner), probe_update.cascade_scroll);
    let coordinates = probe_map_coordinates(stored, normal, PROBE_IRRADIANCE_SIDE_TEXELS);
    return textureSampleLevel(probe_irradiance, probe_sampler, coordinates, 0.0).rgb;
}
